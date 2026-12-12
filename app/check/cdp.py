import base64
import json
import os
import socket
import struct
import sys
import threading
import time

page = sys.argv[3] if len(sys.argv) > 3 else ""
if sys.argv[1] == "--socket":
    address, _, path = sys.argv[2].removeprefix("ws://").partition("/")
    path = "/" + path
    port = int(address.rpartition(":")[2])
    connection = socket.create_connection(("127.0.0.1", port))
    from_socket = connection.makefile("rb")
    connection.sendall(("GET %s HTTP/1.1\r\nHost: 127.0.0.1:%d\r\nUpgrade: websocket\r\n"
                        "Connection: Upgrade\r\nSec-WebSocket-Key: %s\r\n"
                        "Sec-WebSocket-Version: 13\r\n\r\n"
                        % (path, port, base64.b64encode(os.urandom(16)).decode())).encode())
    status = from_socket.readline()
    if b" 101 " not in status:
        raise SystemExit("cdp: DevTools refused the WebSocket: %r" % status)
    while from_socket.readline() not in (b"\r\n", b""):
        pass

    def send(raw):
        size = len(raw)
        header = b"\x81" + (bytes([0x80 | size]) if size < 126
                             else b"\xfe" + struct.pack(">H", size) if size < 65536
                             else b"\xff" + struct.pack(">Q", size))
        mask = os.urandom(4)
        connection.sendall(header + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(raw)))

    def receive():
        message = b""
        while True:
            head = from_socket.read(2)
            if len(head) < 2:
                return
            size = head[1] & 0x7F
            if size == 126:
                size = struct.unpack(">H", from_socket.read(2))[0]
            elif size == 127:
                size = struct.unpack(">Q", from_socket.read(8))[0]
            payload = from_socket.read(size)
            opcode = head[0] & 0x0F
            if opcode == 8:
                return
            if opcode in (0, 1, 2):
                message += payload
                if head[0] & 0x80:
                    yield message
                    message = b""
else:
    to_browser = open(sys.argv[1], "wb")
    from_browser = open(sys.argv[2], "rb")

    def send(raw):
        to_browser.write(raw + b"\0")
        to_browser.flush()

    def receive():
        buffer = b""
        while True:
            chunk = from_browser.read1(65536)
            if not chunk:
                return
            buffer += chunk
            while b"\0" in buffer:
                raw, buffer = buffer.split(b"\0", 1)
                yield raw

lock = threading.Lock()
titles = False
logged = {}
sending = threading.Lock()
replies = {}
answered = threading.Condition(lock)
events = []
sent = 0
recording = None
passkeys = {}


def log(line):
    print("cdp: " + line, flush=True)


def log_title(info):
    if info["type"] == "page" and logged.get(info["targetId"]) != info["title"]:
        logged[info["targetId"]] = info["title"]
        log("title %s %s" % (info["targetId"], info["title"]))


def call(method, params=None, session=None, quiet=False):
    global sent
    with lock:
        sent += 1
        number = sent
    message = {"id": number, "method": method, "params": params or {}}
    if session:
        message["sessionId"] = session
    with sending:
        send(json.dumps(message).encode())
    with answered:
        answered.wait_for(lambda: number in replies)
        reply = replies.pop(number)
    if "error" in reply:
        if quiet:
            return None
        raise SystemExit("cdp: %s failed: %s" % (method, reply["error"]))
    return reply["result"]


def calls(method, many, session):
    global sent
    numbers = []
    for params in many:
        with lock:
            sent += 1
            numbers.append(sent)
        message = {"id": numbers[-1], "method": method, "params": params}
        if session:
            message["sessionId"] = session
        with sending:
            send(json.dumps(message).encode())
    results = []
    with answered:
        for number in numbers:
            answered.wait_for(lambda: number in replies)
            results.append(replies.pop(number).get("result"))
    return results


def post(method, params, session):
    global sent
    with lock:
        sent += 1
        number = sent
    with sending:
        send(json.dumps({"id": number, "method": method, "params": params,
                         "sessionId": session}).encode())


def top_document(params):
    return params.get("type") == "Document" and params.get("frameId") == attached


def record(message):
    method, params = message.get("method"), message.get("params", {})
    if method == "Target.attachedToTarget":
        child = params["sessionId"]
        post("Network.enable", {}, child)
        post("Target.setAutoAttach", {"autoAttach": True, "waitForDebuggerOnStart": False,
                                      "flatten": True}, child)
        return True
    if method == "Network.requestWillBeSent":
        line = {"event": "sent", "id": params["requestId"], "url": params["request"]["url"],
                "at": int(params["wallTime"] * 1000)}
        if "redirectResponse" in params:
            line["redirect"] = True
        if top_document(params):
            line["document"] = True
    elif method == "Network.loadingFailed":
        line = {"event": "failed", "id": params["requestId"], "error": params["errorText"]}
    elif method == "Network.responseReceived":
        response = params["response"]
        if top_document(params):
            recording.write(json.dumps({"event": "document", "id": params["requestId"],
                                        "status": response["status"], "url": response["url"]})
                            + "\n")
        kept = ("fromDiskCache", "fromServiceWorker", "fromPrefetchCache", "fromEarlyHints")
        if response.get("remoteIPAddress") or any(response.get(key) for key in kept):
            return True
        line = {"event": "answered", "id": params["requestId"]}
    else:
        return False
    recording.write(json.dumps(line) + "\n")
    return True


def read():
    for raw in receive():
        message = json.loads(raw)
        if recording and record(message):
            continue
        with answered:
            if "id" in message:
                replies[message["id"]] = message
            else:
                events.append(message)
                if message["method"] in ("WebAuthn.credentialAdded",
                                         "WebAuthn.credentialAsserted"):
                    credential = message["params"]["credential"]
                    passkeys[credential["credentialId"]] = credential
                if titles and message["method"] in ("Target.targetCreated",
                                                    "Target.targetInfoChanged"):
                    log_title(message["params"]["targetInfo"])
                if message["method"] == "WebAuthn.credentialAdded":
                    log("credential added")
                elif message["method"] == "WebAuthn.credentialAsserted":
                    log("credential asserted")
            answered.notify_all()
    with answered:
        events.append(None)
        answered.notify_all()


threading.Thread(target=read, daemon=True).start()
call("Target.setDiscoverTargets", {"discover": True})


def page_target(wanted):
    pages = {}
    for event in events:
        if event is None:
            raise SystemExit("cdp: the browser closed the pipe")
        if event["method"] in ("Target.targetCreated", "Target.targetInfoChanged"):
            info = event["params"]["targetInfo"]
            if info["type"] in ("page", "other"):
                pages[info["targetId"]] = info["url"]
        elif event["method"] == "Target.targetDestroyed":
            pages.pop(event["params"]["targetId"], None)
    found = [target for target, url in pages.items() if wanted(url)]
    return found[-1] if found else None


def attach(wanted):
    global attached, session, authenticator
    with answered:
        answered.wait_for(lambda: page_target(wanted))
        attached = page_target(wanted)
    session = call("Target.attachToTarget", {"targetId": attached, "flatten": True})["sessionId"]
    authenticator = None
    log("attached")


def poll_titles():
    while True:
        if titles:
            infos = call("Target.getTargets")["targetInfos"]
            with answered:
                if titles:
                    for info in infos:
                        log_title(info)
        time.sleep(0.05)


attached = session = authenticator = None
if page:
    attach(lambda url: url.endswith(page))
sessions = {}
poller = None


def trace_end(path):
    with answered:
        before = len(events)
    call("Tracing.end")

    def complete():
        for event in events[before:]:
            if event is None:
                raise SystemExit("cdp: the browser closed the pipe")
            if event["method"] == "Tracing.tracingComplete":
                return event["params"]
        return None

    with answered:
        answered.wait_for(complete)
        done = complete()
    with open(path, "wb") as trace:
        while True:
            chunk = call("IO.read", {"handle": done["stream"], "size": 1 << 20})
            data = chunk.get("data", "")
            trace.write(base64.b64decode(data) if chunk.get("base64Encoded") else data.encode())
            if chunk.get("eof"):
                break
    call("IO.close", {"handle": done["stream"]})
    return " lossy" if done.get("dataLossOccurred") else ""


def attributes(node):
    values = node.get("attributes", [])
    return dict(zip(values[::2], values[1::2]))


def find(node, wanted):
    if wanted(node):
        return node
    inner = node.get("shadowRoots", []) + node.get("children", [])
    if "contentDocument" in node:
        inner.append(node["contentDocument"])
    for child in inner:
        found = find(child, wanted)
        if found:
            return found
    return None


def reveal(field_id):
    root = call("DOM.getDocument", {"depth": -1, "pierce": True}, session)["root"]
    field = find(root, lambda node: node.get("nodeName") == "INPUT"
                 and attributes(node).get("id") == field_id)
    eye = field and find(field, lambda node: attributes(node).get("id") == "password-reveal")
    if not eye:
        return "none"
    return "hidden" if "display: none" in attributes(eye).get("style", "") else "shown"


def page_session(prefix):
    with answered:
        target = page_target(lambda url: url.startswith(prefix))
    if not target:
        return None
    if target == attached:
        sessions[target] = session
    if target not in sessions:
        sessions[target] = call("Target.attachToTarget",
                                {"targetId": target, "flatten": True})["sessionId"]
    return sessions[target]


def shows(prefix, text):
    on = page_session(prefix)
    if not on:
        return "none"
    root = call("DOM.getDocument", {"depth": -1, "pierce": True}, on)["root"]
    found = find(root, lambda node: text in node.get("nodeValue", "")
                 or any(text in value for value in attributes(node).values()))
    return "yes" if found else "no"


FOCUSED = """(() => {
  let focused = document.activeElement;
  while (focused && focused.shadowRoot && focused.shadowRoot.activeElement) {
    focused = focused.shadowRoot.activeElement;
  }
  if (!focused || focused === document.body) {
    const open = (root) => [...root.querySelectorAll("*")].reduce(
      (n, e) => n + (e.matches("dialog[open]") ? 1 : 0) + (e.shadowRoot ? open(e.shadowRoot) : 0), 0);
    return "nothing, " + document.visibilityState + ", " +
      (document.hasFocus() ? "focused" : "unfocused") + ", dialogs open " + open(document);
  }
  const name = focused.getAttribute("aria-label") || focused.textContent || focused.id || "";
  return name.trim().replace(/\\s+/g, " ").slice(0, 60);
})()"""


def focus(prefix):
    on = page_session(prefix)
    value = on and call("Runtime.evaluate", {"expression": FOCUSED, "returnByValue": True},
                        on).get("result", {}).get("value")
    return value or "none"


FOCUSED_WITHIN = """((selector) => {
  let focused = document.activeElement;
  while (focused && focused.shadowRoot && focused.shadowRoot.activeElement) {
    focused = focused.shadowRoot.activeElement;
  }
  for (let node = focused; node; node = node.parentNode || node.host) {
    if (node.nodeType === Node.ELEMENT_NODE && node.matches(selector)) return "yes";
  }
  return "no";
})"""

HAS = """((selector) => {
  const roots = [document];
  while (roots.length) {
    const root = roots.pop();
    if (root.querySelector(selector)) return "yes";
    for (const element of root.querySelectorAll("*")) {
      if (element.shadowRoot) roots.push(element.shadowRoot);
    }
  }
  return "no";
})"""


def ask(prefix, script, selector):
    on = page_session(prefix)
    value = on and call("Runtime.evaluate", {
        "expression": "%s(%s)" % (script, json.dumps(selector)),
        "returnByValue": True}, on).get("result", {}).get("value")
    return value or "none"


VIDEO = """(() => {
  const video = document.querySelector("video");
  if (!video) return "";
  const player = video.closest(".html5-video-player");
  const ad = player && (player.classList.contains("ad-showing") ||
                        player.classList.contains("ad-interrupting"));
  const refused = player && player.classList.contains("playing-mode") &&
    player.classList.contains("unstarted-mode") && video.paused &&
    video.readyState === HTMLMediaElement.HAVE_ENOUGH_DATA;
  const state = player && typeof player.getPlayerState === "function" ?
    String(player.getPlayerState()) : "-";
  const cued = state === "5" && video.paused;
  const has = (name) => Boolean(player && player.classList.contains(name));
  const why = " " + (has("playing-mode") ? "asked" : "unasked") +
    " " + (has("unstarted-mode") ? "unstarted" : "started") + " data " + video.readyState +
    " " + document.visibilityState + " " + (document.hasFocus() ? "focused" : "unfocused");
  return video.currentTime.toFixed(1) + (video.paused ? " paused" : " playing") +
         (ad ? " ad" : " no-ad") + (refused ? " refused" : cued ? " cued" : " " + state + why);
})()"""


def video(prefix):
    on = page_session(prefix)
    value = on and call("Runtime.evaluate", {"expression": VIDEO, "returnByValue": True},
                        on).get("result", {}).get("value")
    return value or "none"


CONTENT = """(() => {
  if (!document.body) return "";
  const shown = (e) => {
    const box = e.getBoundingClientRect();
    return box.width >= 50 && box.height >= 50 && getComputedStyle(e).visibility !== "hidden";
  };
  const images = [...document.querySelectorAll("img, picture, video, canvas, svg")]
    .filter((e) => (e.tagName !== "IMG" || e.naturalWidth > 0) && shown(e)).length;
  let cover = 0;
  for (let e = document.elementFromPoint(innerWidth / 2, innerHeight / 2); e; e = e.parentElement) {
    if (getComputedStyle(e).position !== "fixed") continue;
    const box = e.getBoundingClientRect();
    const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0);
    const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0);
    cover = Math.max(cover, Math.round(100 * Math.max(width, 0) * Math.max(height, 0) /
                                       (innerWidth * innerHeight)));
  }
  return document.body.innerText.length + " " + images + " " + cover;
})()"""


def content():
    value = session and call("Runtime.evaluate", {"expression": CONTENT, "returnByValue": True},
                             session).get("result", {}).get("value")
    return value or "none"


HIDDEN_NOW = """(() => {
  const kept = new Set(["SCRIPT", "STYLE", "TEMPLATE", "HEAD", "META", "LINK", "TITLE",
                        "NOSCRIPT", "BR", "PARAM", "SOURCE", "TRACK"]);
  const found = new Set();
  for (const element of document.querySelectorAll("body *")) {
    if (kept.has(element.tagName) || element.hidden || element.style.display === "none") continue;
    if (!element.id && !element.classList.length) continue;
    if (getComputedStyle(element).display !== "none") continue;
    const parent = element.parentElement;
    if (parent && getComputedStyle(parent).display === "none") continue;
    found.add(element.localName + (element.id ? "#" + CSS.escape(element.id) : "") +
              [...element.classList].map((name) => "." + CSS.escape(name)).join(""));
    if (found.size === 2000) break;
  }
  return [...found];
})()"""
COUNT = """((selectors) => {
  const counted = {};
  for (const selector of selectors) {
    let found;
    try { found = document.querySelectorAll(selector); } catch (e) { continue; }
    let shown = 0;
    for (const element of found) {
      const box = element.getBoundingClientRect();
      if (box.width > 0 && box.height > 0 && getComputedStyle(element).visibility !== "hidden") shown++;
    }
    counted[selector] = [found.length, shown];
  }
  return JSON.stringify(counted);
})"""


FRAME = """new Promise((done) => requestAnimationFrame(() =>
  requestAnimationFrame(() => done(document.visibilityState))))"""


def frame(prefix):
    on = page_session(prefix)
    value = on and call("Runtime.evaluate", {"expression": FRAME, "awaitPromise": True,
                                             "returnByValue": True}, on).get("result", {}).get("value")
    return value or "none"


def evaluate(expression):
    return call("Runtime.evaluate", {"expression": expression, "returnByValue": True},
                session).get("result", {}).get("value")


def count(selectors):
    return json.loads(evaluate("%s(%s)" % (COUNT, json.dumps(selectors))) or "{}")


MARK = """((selectors) => {
  selectors.forEach((selector, i) => {
    let found;
    try { found = document.querySelectorAll(selector); } catch (e) { return; }
    let marked = 0;
    for (const element of found) {
      if (getComputedStyle(element).display !== "none") continue;
      element.setAttribute("data-parity-hidden", i);
      if (++marked === 6) break;
    }
  });
  return [...document.querySelectorAll("[data-parity-hidden]")].map((e) => +e.dataset.parityHidden);
})"""
MATCHES = """((lists) => [...document.querySelectorAll("[data-parity-hidden]")].map((element) =>
  lists.some((list) => { try { return element.matches(list); } catch (e) { return false; } })))"""
UNMARK = """(() => {
  for (const element of document.querySelectorAll("[data-parity-hidden]")) {
    element.removeAttribute("data-parity-hidden");
  }
})()"""


def hides_none(rule, important=False):
    return any(p["name"] == "display" and p["value"].replace("!important", "").strip() == "none"
               and not p.get("disabled") and p.get("parsedOk", True)
               and (not important or p.get("important") or "!important" in p["value"])
               for p in rule["style"].get("cssProperties", []))


BLINKS = {"audio:not([controls])", 'input[type="hidden" i]'}
BLINKS_READ = {156, 157, 158, 159}


def blockers(rules):
    return [r["selectorList"]["text"] for r in rules
            if r.get("origin") in ("injected", "user-agent") and hides_none(r, important=True)
            and r["selectorList"]["text"] not in BLINKS and "-internal-" not in r["selectorList"]["text"]]


WAVE = 8


def whose(selectors, budget=40):
    began = time.monotonic()
    owners = evaluate("%s(%s)" % (MARK, json.dumps(selectors))) or []
    call("DOM.enable", {}, session)
    call("CSS.enable", {}, session)
    root = call("DOM.getDocument", {"depth": 0}, session)["root"]["nodeId"]
    nodes = (call("DOM.querySelectorAll", {"nodeId": root, "selector": "[data-parity-hidden]"},
                  session, quiet=True) or {}).get("nodeIds", [])
    said = [None] * len(nodes)
    lists = []
    if len(nodes) == len(owners):
        nth, seen = [], {}
        for owner in owners:
            nth.append(seen.get(owner, 0))
            seen[owner] = nth[-1] + 1
        order = sorted(range(len(nodes)), key=lambda k: (nth[k], k))
        settled = set()
        while time.monotonic() - began <= budget:
            wave = [k for k in order if said[k] is None and owners[k] not in settled][:WAVE]
            if not wave:
                break
            asked = set(wave)
            order = [k for k in order if k not in asked]
            found = False
            for k, styles in zip(wave, calls("CSS.getMatchedStylesForNode",
                                             [{"nodeId": nodes[k]} for k in wave], session)):
                if styles is None:
                    said[k] = "gone"
                    continue
                rules = [m["rule"] for m in styles.get("matchedCSSRules", []) if hides_none(m["rule"])]
                theirs = blockers(rules)
                said[k] = "blocker" if theirs else "page"
                new = [text for text in theirs if text not in lists]
                lists += new
                found = found or bool(new)
            if found:
                for i, hit in enumerate(evaluate("%s(%s)" % (MATCHES, json.dumps(lists))) or []):
                    if hit and i < len(said):
                        said[i] = "blocker"
            settled.update(owner for owner, verdict in zip(owners, said) if verdict == "blocker")
    evaluate(UNMARK)
    call("CSS.disable", {}, session)
    call("DOM.disable", {}, session)
    told = {}
    for owner, verdict in zip(owners, said):
        told.setdefault(selectors[owner], []).append(verdict)
    blocker = sorted(s for s, v in told.items() if "blocker" in v)
    page = sorted(s for s, v in told.items() if all(x == "page" for x in v))
    untold = [s for s, v in told.items() if (None in v or "gone" in v) and "blocker" not in v]
    gone = sum(told[s].count("gone") for s in untold)
    return blocker, page, [sum(told[s].count(None) for s in untold) + gone, len(untold), gone]


def hidden(path, base):
    began = time.monotonic()
    found = {"hidden": count(evaluate(HIDDEN_NOW) or [])}
    product = call("Browser.getVersion")["product"]
    major = product.partition("/")[2].partition(".")[0]
    if not major.isdigit() or int(major) not in BLINKS_READ:
        found["blinks_unread"] = product
    found["blocker"], found["page"], found["untold"] = whose([s for s, (_, shown) in found["hidden"].items()
                                             if not shown])
    before = json.load(open(base, encoding="utf-8")) if base else {"hidden": {}}
    page = set(before.get("page", []))
    found["missed"] = {selector: shown for selector, (_, shown) in count(list(before["hidden"])).items()
                       if shown and not before["hidden"][selector][1] and selector not in page}
    found["ms"] = int((time.monotonic() - began) * 1000)
    with open(path, "w", encoding="utf-8") as out:
        json.dump(found, out)
    return "%d %d %d blocker %d page %d missed %d %d untold %d %d gone %d in %d ms" % (
        len(found["hidden"]), sum(n for n, _ in found["hidden"].values()),
        sum(shown for _, shown in found["hidden"].values()), len(found["blocker"]),
        len(found["page"]), len(found["missed"]), sum(found["missed"].values()),
        found["untold"][0], found["untold"][1], found["untold"][2], found["ms"])


for line in sys.stdin:
    words = line.split()
    if words[:1] == ["attach"] and len(words) == 2:
        attach(lambda url: url.startswith(words[1]))
    elif (words[:1] == ["authenticator"] and words[1:] in ([], ["quiet"]) and session
          and not authenticator):
        with answered:
            carried = list(passkeys.values())
        call("WebAuthn.enable", {"enableUI": words[1:] != ["quiet"]}, session)
        authenticator = call("WebAuthn.addVirtualAuthenticator", {"options": {
            "protocol": "ctap2",
            "transport": "usb",
            "hasResidentKey": True,
            "hasUserVerification": True,
            "isUserVerified": True,
            "automaticPresenceSimulation": True,
        }}, session)["authenticatorId"]
        for credential in carried:
            call("WebAuthn.addCredential",
                 {"authenticatorId": authenticator, "credential": credential}, session)
        log("authenticator ready")
    elif words[:1] == ["presence"] and words[1:] in (["0"], ["1"]) and authenticator:
        call("WebAuthn.setAutomaticPresenceSimulation",
             {"authenticatorId": authenticator, "enabled": words[1] == "1"}, session)
        log("presence " + words[1])
    elif words[:1] == ["pressure"] and words[1:] in (["moderate"], ["critical"]) and session:
        call("Memory.simulatePressureNotification", {"level": words[1]}, session)
        log("pressure " + words[1])
    elif words[:1] == ["reveal"] and len(words) == 2:
        log("reveal " + reveal(words[1]))
    elif words[:1] == ["focus"] and len(words) == 2:
        log("focus " + focus(words[1]))
    elif words[:1] == ["focus-within"] and len(words) == 3:
        log("focus-within %s %s" % (words[2], ask(words[1], FOCUSED_WITHIN, words[2])))
    elif words[:1] == ["has"] and len(words) == 3:
        log("has %s %s" % (words[2], ask(words[1], HAS, words[2])))
    elif words == ["content"]:
        log("content " + content())
    elif words[:1] == ["frame"] and len(words) == 2:
        log("frame " + frame(words[1]))
    elif words[:1] == ["video"] and len(words) == 2:
        log("video " + video(words[1]))
    elif words[:1] == ["hidden"] and len(words) in (2, 3) and session:
        log("hidden " + hidden(words[1], words[2] if len(words) == 3 else None))
    elif words[:1] == ["requests"] and len(words) == 2 and session and not recording:
        recording = open(words[1], "w", encoding="utf-8", buffering=1)
        call("Network.enable", {}, session)
        call("Target.setAutoAttach", {"autoAttach": True, "waitForDebuggerOnStart": False,
                                      "flatten": True}, session)
        log("recording requests")
    elif words[:1] == ["shows"] and len(words) == 3:
        log("shows " + shows(words[1], words[2]))
    elif words == ["titles"]:
        with answered:
            titles = True
            if not poller:
                now = {}
                for event in events:
                    if event and event["method"] in ("Target.targetCreated",
                                                     "Target.targetInfoChanged"):
                        info = event["params"]["targetInfo"]
                        now[info["targetId"]] = info
                for info in now.values():
                    log_title(info)
                poller = threading.Thread(target=poll_titles, daemon=True)
                poller.start()
    elif words == ["titles", "off"]:
        with answered:
            titles = False
        log("titles off")
    elif words[:1] == ["open"] and len(words) == 2:
        log("opening at %d" % (time.time() * 1000))
        log("opened " + call("Target.createTarget", {"url": words[1]})["targetId"])
    elif words[:1] == ["activate"] and len(words) == 2:
        log("activating %s at %d" % (words[1], time.time() * 1000))
        call("Target.activateTarget", {"targetId": words[1]})
    elif words[:2] == ["trace", "start"] and len(words) == 3:
        call("Tracing.start", {"traceConfig": {"recordMode": "recordContinuously",
                                               "traceBufferSizeInKb": 512 * 1024,
                                               "includedCategories": words[2].split(",")},
                               "transferMode": "ReturnAsStream", "streamFormat": "json"})
        log("tracing")
    elif words[:2] == ["trace", "end"] and len(words) == 3:
        log("traced %s%s" % (words[2], trace_end(words[2])))
    elif words == ["window"]:
        with answered:
            answered.wait_for(lambda: page_target(lambda url: True))
            target = page_target(lambda url: True)
        window = call("Browser.getWindowForTarget", {"targetId": target})["bounds"]
        log("window %d %d %d %d %s" % (window["left"], window["top"], window["width"],
                                       window["height"], window["windowState"]))
    elif words[:1] == ["histogram"] and len(words) == 2:
        try:
            histogram = call("Browser.getHistogram", {"name": words[1]})["histogram"]
            log("histogram %s %d %d" % (words[1], histogram["sum"], histogram["count"]))
        except SystemExit:
            log("histogram %s none" % words[1])
