#!/usr/bin/env python3

import pathlib
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
READERS = ["app/check.sh", "app/check", "tools", ".github/workflows"]
RUNS = ["app/check.sh", "app/check/*.sh"]

STRING = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
QUERIES = {"state", "layout", "screen", "order", "title", "pasteboard", "pip", "front", "stack",
           "menubar"}


def tracked(*paths):
    out = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
                          "--", *paths], cwd=ROOT, capture_output=True, text=True, check=True)
    return [p for p in out.stdout.split("\0") if p and (ROOT / p).is_file()]


def read(path):
    return (ROOT / path).read_text(errors="replace")


def run_lines(path):
    out, heredoc = [], None
    for line in read(path).split("\n"):
        if heredoc:
            out.append((line, ""))
            if line.strip() == heredoc:
                heredoc = None
            continue
        code = re.sub(r"'[^']*'|\"(?:[^\"\\]|\\.)*\"", "''", line)
        code = "" if code.lstrip().startswith("#") else re.split(r"\s#", code)[0]
        found = re.search(r"<<-?\s*'?(\w+)'?", code)
        if found:
            heredoc = found.group(1)
        out.append((line, code))
    return out


def bare_sleeps():
    found = []
    for path in tracked(*RUNS):
        lines, depth = run_lines(path), 0
        for n, (line, code) in enumerate(lines):
            for sleep in re.finditer(r"(^|[;&|(]|\bthen|\bdo|\belse)\s*sleep\s+[0-9$]", code):
                before = code[: sleep.start() + 1]
                looped = depth + len(re.findall(r"(?:^|[;\s])do(?=\s|$)", before)) - len(
                    re.findall(r"(?:^|[;\s])done\b", before))
                said = re.search(r"\s#", line) or (n and lines[n - 1][0].lstrip().startswith("#"))
                if looped <= 0 and not said:
                    found.append((path, n + 1, "a sleep with no word of what window it waits out: "
                                  "wait for the app's line, or say on its line or above it"))
            depth += len(re.findall(r"(?:^|[;\s])do(?=\s|$)", code))
            depth -= len(re.findall(r"(?:^|[;\s])done\b", code))
            depth = max(depth, 0)
    return found


def quiet_after_send():
    found = []
    for path in tracked(*RUNS):
        lines = run_lines(path)
        for n, (_, code) in enumerate(lines):
            if not re.search(r"(^|[;&|!(]|\bthen|\bif)\s*none_since\b", code):
                continue
            k = n - 1
            while k >= 0 and not lines[k][1].strip():
                k -= 1
            before = lines[k][1].split() if k >= 0 else []
            if before[:1] == ["send"] and before[1:2] and before[1] not in QUERIES:
                found.append((path, n + 1, "none_since straight after the input it's about: "
                              "expect a line that says the app handled it first"))
    return found


PLACE = re.compile(r"# check\.sh runs this at [0-9]+(, only when named)?\.")


def run_places():
    found = []
    others = {path: read(path) for path in tracked(*READERS)}
    for path in tracked(":(glob)app/check/*.sh"):
        lines = read(path).splitlines()
        said = [n for n, line in enumerate(lines) if line.startswith("# check.sh runs this")]
        if said:
            for n in said:
                if n != 0 or not PLACE.fullmatch(lines[n]):
                    found.append((path, n + 1, "a run's place is its first line, as \"# check.sh "
                                  "runs this at 120.\" or \"# check.sh runs this at 700, only when "
                                  "named.\", or check.sh never runs it"))
            continue
        name = "check/" + path.rsplit("/", 1)[1]
        if not any(name in text for other, text in others.items() if other != path):
            found.append((path, 1, "no first line \"# check.sh runs this at <n>.\", so check.sh "
                          "never runs it, and no other file names " + name + " to run it"))
    return found


DRIVE_EVENTS = "app/src/drive_events.rs"
EVENT_WAIT = re.compile(r"(?:^|[;&|!(]|\bthen|\bdo|\belse)\s*"
                        r"(?:event|event_now|no_event|event_within\s+\S+)\s+(\S+)\s+(\S+)")


FOR_PEOPLE = {"step.begin"}


def drive_event_names():
    text = read(DRIVE_EVENTS)
    names = set(re.findall(r'DriveEvent::\w+ => "([^"]+)"', text))
    layers = set(re.findall(r'Layer::\w+ => "([^"]+)"', text))
    found = []
    waited = set()
    for path in tracked(*RUNS):
        for n, (_, code) in enumerate(run_lines(path)):
            for wait in EVENT_WAIT.finditer(code):
                layer, name = wait.groups()
                if not re.fullmatch(r"[a-z]+", layer) or not re.fullmatch(r"[a-z][a-z.]*", name):
                    continue
                waited.add(name)
                if layer not in layers or name not in names:
                    found.append((path, n + 1, f"a wait on {layer} {name}, which isn't a Layer and "
                                  f"a DriveEvent in {DRIVE_EVENTS}: add it there, or wait on one "
                                  "that is"))
    for name in sorted(names - waited - FOR_PEOPLE):
        at = text.find(f'=> "{name}"')
        found.append((DRIVE_EVENTS, text[:at].count("\n") + 1, f"no run waits on {name}: wait on "
                      "it, or drop it from DriveEvent"))
    return found


OPENBOX = "app/check/openbox.xml"
DRIVE_KEY = re.compile(r"\b(?:key|keydown|keyonreturn)\s+([^\s\"'$;]+)((?:\s+(?:cmd|ctrl|alt|shift|again))+)")
KEYSYM = {"pageup": "prior", "pagedown": "next"}


def x11_chord(key, words):
    mods = set()
    for word in words:
        mods |= {"cmd": {"C"}, "ctrl": {"A"}, "alt": {"A"}, "shift": {"S"}}.get(word, set())
    if key == "tab" and "ctrl" in words and "cmd" not in words:
        mods = mods - {"A"} | {"C"} | ({"A"} if "alt" in words else set())
    return frozenset(mods), KEYSYM.get(key, key).lower()


def openbox_keys():
    binds = {}
    for name in re.findall(r'<keybind key="([^"]+)"', read(OPENBOX)):
        *mods, key = name.split("-")
        binds[(frozenset(mods), key.lower())] = name
    return binds


def windows_only(lines):
    inside, out = None, []
    for line, code in lines:
        indent = len(line) - len(line.lstrip())
        if inside is not None and indent == inside and re.match(r"\s*(else|elif|fi)\b", code):
            inside = None
        elif inside is None and re.fullmatch(r"\s*if windows; then\s*", code):
            out.append(True)
            inside = indent
            continue
        out.append(inside is not None)
    return out


def openbox_takes():
    found, binds = [], openbox_keys()
    for path in tracked(*RUNS):
        lines = run_lines(path)
        for n, ((line, code), windows) in enumerate(zip(lines, windows_only(lines))):
            if windows or not code.strip():
                continue
            for key in DRIVE_KEY.finditer(re.split(r"\s#", line)[0]):
                words = key.group(2).split()
                bind = binds.get(x11_chord(key.group(1), words))
                if bind:
                    found.append((path, n + 1, f"\"key {key.group(1)} {' '.join(words)}\" is X11's "
                                  f"{bind}, which {OPENBOX} binds, so under Xvfb Openbox takes it "
                                  "before the app: move the bind to Super there, as its others "
                                  "are. This reads openbox.xml alone; KWin's and sway's binds "
                                  "aren't checked"))
    return found



def dollar_before_choice():
    found = []
    for path in tracked(*RUNS):
        for n, (line, code) in enumerate(run_lines(path)):
            if code.strip() and re.search(r"\$\\\|", line):
                found.append((path, n + 1, "a \"$\" before \"\\|\": the Mac's grep, BSD's, reads it "
                              "as a dollar sign, so that half never matches there though GNU's "
                              "does on Linux. Keep the anchors outside the choice, as "
                              "\"^\\(A\\|B\\)$\""))
    return found


PRODUCT = ["app/src", "app/crates", "app/platform", "core"]
MAC_LAYER = ("app/platform/mac/", "core/platform/mac/")
MAC_FILE = re.compile(r"\.(swift|m|mm|metal)$")
OBJC_FROM_RUST = re.compile(r"msg_send!|\bobjc2?(?:_\w+)?::|\bcocoa::|\bclass!\(")
OBJC_IN_CPP = re.compile(r"^\s*(?:@interface|@implementation|@protocol|#import\s*<)")
MAC_CODE = {".rs": OBJC_FROM_RUST, ".cc": OBJC_IN_CPP, ".cpp": OBJC_IN_CPP, ".h": OBJC_IN_CPP}
MOVE_IT = ("CONTRIBUTING.md#portability keeps Swift, Objective-C and Metal in platform/mac/. "
           "Move this into "
           "app/platform/mac/ or core/platform/mac/, behind the host's interface that every OS "
           "implements")


def mac_outside_platform():
    found = []
    for path in tracked(*PRODUCT):
        if path.startswith(MAC_LAYER):
            continue
        if MAC_FILE.search(path):
            found.append((path, 1, f"a Swift, Objective-C or Metal file outside platform/mac/. "
                          f"{MOVE_IT}"))
            continue
        pattern = MAC_CODE.get(pathlib.PurePath(path).suffix)
        if not pattern:
            continue
        for n, line in enumerate(read(path).splitlines()):
            if not line.lstrip().startswith("//") and pattern.search(line):
                found.append((path, n + 1, f"Objective-C outside platform/mac/. {MOVE_IT}"))
    return found


ALWAYS = {
    "browser: [{}] {}",
    "browser: BROWSER_LOG names no area {}; the areas are {}",
    "browser: UI shown at {:.1} ms",
}
NOT_THE_APP = ("app/src/bridge.rs", "app/crates/woven-agents/src/bridge.rs", "app/src/ilo_command.rs",
               "app/src/preview.rs", "app/src/shell/swipe/model.rs")
RAW_WRITE = re.compile(r"\b(e?println|e?print)!\(|\bio::std(err|out)\(\)")
MACRO = re.compile(r"macro_rules!\s+log\s*\{(.*?)\n\}", re.S)


def is_test(path):
    return bool(re.search(r"(^|/)tests?(\.rs|/)|_tests\.rs$", path))


def quiet_log_lines():
    found = []
    lib = "app/crates/woven-core-ffi/src/lib.rs"
    bodies = MACRO.findall(read(lib))
    if not bodies or any("$crate::checked()" not in body or re.search(r"format|write", body)
                         for body in bodies):
        found.append((lib, 1, "log! writes or formats without testing checked() first, so every "
                      "launch writes lines that can name what the user browses (#3725). Write "
                      "through log_always! inside `if $crate::checked()`."))
    for path in tracked("app/src", "app/crates", "app/platform"):
        if (not path.endswith(".rs") or is_test(path) or path in NOT_THE_APP or path == lib
                or path.endswith("/build.rs")):
            continue
        text = read(path)
        for m in re.finditer(r"\blog_always!\(\s*\"((?:[^\"\\]|\\.)*)\"", text):
            if m.group(1) not in ALWAYS:
                n = text[:m.start()].count("\n") + 1
                found.append((path, n, f"log_always! writes {m.group(1)!r} in every launch, which "
                              "isn't one of ALWAYS in tools/check-lints.py. Use log!, which only the "
                              "checks' runs write, or add it to ALWAYS with why it holds nothing "
                              "of the user's."))
        for m in RAW_WRITE.finditer(text):
            line = text[:m.start()].count("\n")
            call = text[m.start():text.find(";", m.start())]
            if "{" in "".join(STRING.findall(call)) or "io::std" in m.group(0):
                found.append((path, line + 1, "a write to stderr or stdout that formats a value, "
                              "in every launch. Use log!, which only the checks' runs write (#3725)."))
    return found


FIXED = {
    ("app/platform/mac/host.mm", "overlay.name"),
    ("app/platform/mac/host.mm", "overlay->name"),
    ("app/platform/mac/host.mm", "each->name"),
    ("app/platform/windows/host.cc", "floating.name"),
    ("app/platform/windows/host.cc", "FloatingName(hwnd)"),
    ("app/platform/windows/host.cc", "kOverlayNames[index]"),
    ("app/platform/windows/host.cc", "kOverlayNames[overlay]"),
    ("app/platform/windows/host.cc",
     "browser: %s leaves the keyboard: its window is no longer in front", "name"),
    ("app/platform/windows/host.cc", "browser: %s takes the keyboard back from its window", "name"),
    ("app/platform/mac/menu_window.mm", "browser: menu window back on screen %s, taken off", "when"),
    ("app/platform/mac/host.mm", "ClassName(responder)"),
    ("app/platform/mac/host.mm", "ClassName(window)"),
    ("app/platform/mac/host.mm", "ClassName(window.firstResponder)"),
    ("app/platform/mac/host.mm", "ClassName(key.firstResponder)"),
    ("app/platform/mac/host.mm", "NSStringFromClass(to.class).UTF8String"),
    ("app/platform/mac/host.mm", "browser: exit on thread %llx %s, queue %s", "name"),
    ("app/platform/mac/host.mm", "dispatch_queue_get_label(DISPATCH_CURRENT_QUEUE_LABEL)"),
    ("app/platform/mac/host.mm", "browser: quit Apple Event from %d %s, reason %s", "why"),
    ("app/platform/mac/host.mm", "browser: little window %s", "how"),
    ("app/platform/windows/host.cc", "browser: %s window shown", "what"),
    ("app/platform/windows/host.cc", "browser: jump list refused at %s: 0x%08lx", "step"),
    ("app/platform/windows/updates.cc", "browser: no updates: %s", "off"),
    ("app/platform/windows/updates.cc", "browser: update %s: %s", "wrong"),
    ("app/platform/mac/host.mm", "g_settings.title.UTF8String"),
    ("app/platform/windows/host.cc", "Utf8(title).c_str()"),
    ("app/platform/mac/needs_you.mm", "NSApp.dockTile.badgeLabel.UTF8String"),
    ("app/platform/windows/host.cc", "std::to_string(count).c_str()"),
    ("app/platform/mac/needs_you.mm", "error.localizedDescription.UTF8String"),
    ("app/platform/windows/host.cc", "error.message().c_str()"),
    ("app/platform/mac/updates.mm", "error.domain"),
    ("app/platform/mac/updates.mm", "error.localizedDescription"),
    ('app/platform/mac/updates.mm', 'error.userInfo[@"SUNoUpdateFoundReason"]'),
    ('app/platform/mac/updates.mm', '[@" " stringByAppendingString:cause.description]'),
    ("app/platform/mac/updates.mm", "update %@ prewarmed in %.0f ms, %@", "outcome"),
    ("app/platform/mac/updates.mm", "update cycle ended: %@", "outcome"),
    ("app/platform/mac/updates.mm", "update %@ prewarmed in %.0f ms, %@", "version"),
    ("app/platform/mac/updates.mm", "update %@ signature checked in %.0f ms", "version"),
    ("app/platform/mac/updates.mm", "item.versionString"),
    ("app/platform/mac/updates.mm", "latest.versionString"),
    ("app/platform/mac/updates.mm", "update.versionString"),
    ("app/platform/mac/updates.mm", "update feed %@", "feed"),
    ("app/platform/mac/updates.mm", "update %@ notes %@", "first"),
    ("app/platform/mac/updates.mm", "the cookie key regranted to %@: %d", "signature"),
    ("app/platform/mac/updates.mm",
     '[NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleVersion"]'),
    ("app/platform/windows/updates.cc", "update.version.c_str()"),
    ("app/platform/windows/updates.cc", "browser: update: none newer than build %s", "APP_BUILD"),
    ("app/platform/windows/updates.cc", "browser: update feed %s", "url"),
    ("app/platform/windows/updates.cc", "url.c_str()"),
    ("app/platform/mac/updates.mm", "line.UTF8String"),
    ("app/platform/windows/host.cc", "browser: drive: can't write %s", "path"),
}
DRIVERS = ("app/platform/mac/drive.mm", "app/platform/windows/drive.cc")
HOST_PRINT = re.compile(r"\b(?:fprintf\s*\(\s*std(?:err|out)\s*,|printf\s*\(|NSLog\s*\(|"
                        r"Log\s*\(\s*\[NSString\s+stringWithFormat:|std::c(?:err|out)\b)")
SPECIFIER = re.compile(r"%(?:%|[-+ #0]*(\*|\d+)?(?:\.(\*|\d+))?(?:hh|h|ll|l|L|z|j|t|q)?"
                       r"([a-zA-Z@]))")
GATE = re.compile(r"(?<!!)(?<!! )\b(?:Checked\(\)|getenv\(\"BROWSER_(?:DRIVE|CHECK)\"\)|"
                  r"GetEnvironmentVariableW\(L\"BROWSER_(?:DRIVE|CHECK)\")")


def gated(condition):
    condition = re.sub(r"^(else\s+)?if\s*", "", condition.strip())
    depth, either = 0, False
    while condition.startswith("(") and split_top(condition, 1, len(condition), "") == [
            len(condition) - 1]:
        condition = condition[1:-1].strip()
    for i, c in enumerate(condition):
        depth += (c in "([") - (c in ")]")
        either |= depth == 0 and condition.startswith("||", i)
    return bool(GATE.search(condition)) and not either


def blank(text, strings=True):
    out, i, n = [], 0, len(text)
    while i < n:
        if text.startswith("//", i) or text.startswith("/*", i):
            j = text.find("\n" if text[i + 1] == "/" else "*/", i)
            j = n if j < 0 else j + (0 if text[i + 1] == "/" else 2)
        elif text[i] in "\"'":
            j = i + 1
            while j < n and text[j] not in (text[i], "\n"):
                j += 2 if text[j] == "\\" else 1
            if not strings:
                out.append(text[i:j + 1])
                i = j + 1
                continue
            out.append(text[i] + " " * (j - i - 1) + text[i:j + 1][-1:])
            i = j + 1
            continue
        else:
            out.append(text[i])
            i += 1
            continue
        out.append(re.sub(r"[^\n]", " ", text[i:j]))
        i = j
    return "".join(out)


def split_top(code, start, end, at):
    depth, out = 0, []
    for i in range(start, end):
        c = code[i]
        if c in ")]}" and depth == 0:
            return out + [i]
        depth += (c in "([{") - (c in ")]}")
        if depth == 0 and c in at and "::" not in code[i - 1:i + 2]:
            out.append(i)
    return out


def unfixed(path, form, text, code, start, end):
    while start < end and text[start].isspace():
        start += 1
    while end > start and text[end - 1].isspace():
        end -= 1
    expr = " ".join(text[start:end].split())
    key = (path, form, expr) if re.fullmatch(r"[A-Za-z_]\w*", expr) else (path, expr)
    if re.fullmatch(r'@?"(?:[^"\\]|\\.)*"(\s*@?"(?:[^"\\]|\\.)*")*', expr) or key in FIXED:
        return None
    asks = split_top(code, start, end, "?")
    colons = split_top(code, asks[0] + 1, end, ":") if asks else []
    if not colons:
        return expr
    q, colon = asks[0], colons[0]
    first = (start, q) if colon == q + 1 else (q + 1, colon)
    checked_only = colon != q + 1 and gated(text[start:q])
    return ((None if checked_only else unfixed(path, form, text, code, *first)) or
            unfixed(path, form, text, code, colon + 1, end))


def quiet_host_lines():
    found = []
    for path in tracked("app/platform"):
        if not path.endswith((".cc", ".mm", ".h", ".cpp", ".m", ".c")) or path in DRIVERS:
            continue
        text = read(path)
        code, gates = blank(text), blank(text, strings=False)
        opened = []
        prints = {m.start(): m for m in HOST_PRINT.finditer(code)}
        for i, c in enumerate(code):
            if c in "{}":
                if c == "}":
                    opened = opened[:-1]
                    continue
                k = max(code.rfind(";", 0, i), code.rfind("{", 0, i), code.rfind("}", 0, i))
                opened.append(" ".join(gates[k + 1:i].split()))
                continue
            m = prints.get(i)
            if not m:
                continue
            k = max(code.rfind(";", 0, i), code.rfind("{", 0, i), code.rfind("}", 0, i))
            around = opened + [" ".join(gates[k + 1:i].split())]
            if any(re.match(r"(else\s+)?if\b", s) and gated(s) for s in around):
                continue
            if m.group(0).startswith("std::c"):
                found.append((path, text.count("\n", 0, i) + 1, "a stream to stderr or stdout "
                              "in every launch, which this rule can't read (#3776). Write with "
                              "fprintf, under `if (Checked())` if it names a value of the user's."))
                continue
            *commas, end = split_top(code, m.end(), len(code), ",")
            args = list(zip([m.end()] + [c + 1 for c in commas], commas + [end]))
            form = "".join(re.findall(r'"((?:[^"\\]|\\.)*)"', text[slice(*args[0])]))
            form = form.removesuffix("\\n")
            strings, at = [], 1
            for s in SPECIFIER.finditer(form):
                if s.group(0) == "%%":
                    continue
                at += (s.group(1) == "*") + (s.group(2) == "*")
                if s.group(3) in "s@S" and at < len(args):
                    strings.append(args[at])
                at += 1
            for value in strings:
                expr = unfixed(path, form, text, code, *value)
                if expr:
                    line = text.count("\n", 0, i) + 1
                    found.append((path, line, f"a print that writes {expr} in every launch, which "
                                  "can name what the user browses or types (#3776). Put it under "
                                  "`if (Checked())`, or add it to FIXED in tools/check-lints.py "
                                  f"with why it names nothing of the user's, a bare name with its "
                                  f"format {form!r}."))
    return found


CPP_IN_C = re.compile(r"\b(?:class|namespace|template)\b|\bstd::")


def c_header_syntax():
    path = "core/public/browser_core.h"
    if not (ROOT / path).exists():
        return []
    found = []
    text = read(path)
    code = blank(text)
    cpp_depth = 0
    for n, line in enumerate(code.splitlines(), 1):
        stripped = line.strip()
        if re.match(r"#\s*if(?:def\s+__cplusplus|\s+.*__cplusplus)", stripped):
            cpp_depth += 1
            continue
        if cpp_depth > 0:
            if re.match(r"#\s*if", stripped):
                cpp_depth += 1
            elif re.match(r"#\s*endif\b", stripped):
                cpp_depth -= 1
            continue
        if CPP_IN_C.search(line):
            found.append((path, n, "C++ syntax outside `#ifdef __cplusplus`: core/public/browser_core.h "
                          "crosses two C++ standard libraries and must remain plain C"))
    cc = shutil.which("cc")
    if cc and not found:
        res = subprocess.run([cc, "-fsyntax-only", "-x", "c", "-std=c11", "-I",
                              str(ROOT / "core/public"), str(ROOT / path)],
                             capture_output=True, text=True)
        if res.returncode != 0:
            msg = (res.stderr or res.stdout).strip().splitlines()[0]
            found.append((path, 1, f"core/public/browser_core.h fails plain C11 syntax check: {msg}"))
    return found


SPIKE_REF = re.compile(r"(?<![A-Za-z0-9_-])spikes/")


def spikes_isolation():
    found = []
    for path in tracked("app", "core", "mobile", "site", "engine", "tools"):
        if path.endswith(".md") or path in ("tools/check-lints.py", "tools/check-lints-test.py"):
            continue
        text = read(path)
        for n, line in enumerate(text.splitlines(), 1):
            if SPIKE_REF.search(line):
                found.append((path, n, "code outside spikes/ references spikes/: rewrite proven "
                              "spike code into the real tree instead of depending on spikes/"))
    return found


GLASS_API = re.compile(r"\.glassEffect(?:Transition)?\s*\(")
GLASS_ID = re.compile(r"\.glassEffectID\s*\(")
GLASS_INTERACTIVE = re.compile(r"\.interactive\s*\(")


def mobile_glass_boundaries():
    found = []
    glass_home = "mobile/ios/App/Look/Glass.swift"
    for path in tracked("mobile/ios/App"):
        if not path.endswith(".swift"):
            continue
        code = blank(read(path))
        for m in GLASS_ID.finditer(code):
            line = code.count("\n", 0, m.start()) + 1
            found.append((path, line, "SwiftUI's glassEffectID redraws glass every frame: use "
                          "Morphed (App/Look/Morphed.swift) instead"))
        if path != glass_home:
            for m in GLASS_API.finditer(code):
                line = code.count("\n", 0, m.start()) + 1
                found.append((path, line, f"glassEffect outside {glass_home}: every Liquid Glass "
                              "surface belongs in Glass.swift"))
        else:
            for m in GLASS_INTERACTIVE.finditer(code):
                line = code.count("\n", 0, m.start()) + 1
                found.append((path, line, "SwiftUI glass must not be interactive in Glass.swift"))
    return found


DESKTOP_PATH_REF = re.compile(r"(?:\.\./)+((?:app|core|engine|tools)/[A-Za-z0-9_./-]+)|"
                              r'appending\(path:\s*"((?:app|core|engine|tools)/[^"]+)"\)')


def mobile_desktop_triggers():
    ci_changes = ROOT / ".github/scripts/ci-changes.cjs"
    if not ci_changes.exists():
        return []
    all_tracked = set(tracked("app", "core", "engine", "tools"))
    refs = []
    for path in tracked("mobile"):
        if path.endswith(".md"):
            continue
        text = read(path)
        for m in DESKTOP_PATH_REF.finditer(text):
            target = m.group(1) or m.group(2)
            if target in all_tracked:
                refs.append((path, text.count("\n", 0, m.start()) + 1, target))
    if not refs:
        return []
    node = shutil.which("node")
    if not node:
        return []
    targets = sorted({t for _, _, t in refs})
    script = (
        "const { decide } = require(process.argv[1]);"
        "for (const f of process.argv.slice(2)) {"
        "  if (!decide([f]).mobile_ios) console.log(f);"
        "}"
    )
    res = subprocess.run([node, "-e", script, str(ci_changes), *targets],
                         capture_output=True, text=True, check=True)
    uncovered = set(res.stdout.splitlines())
    return [
        (path, line, f"mobile/ reads desktop file {target} without a matching rule in "
         "JOBS.mobile_ios (.github/scripts/ci-changes.cjs)")
        for path, line, target in refs if target in uncovered
    ]


SITE_REACT_HOOK = re.compile(
    r"\b(?:useState|useEffect|useLayoutEffect|useReducer|useRef|useCallback|useMemo)\b"
)
SITE_JSX_HANDLER = re.compile(
    r"\bon(?:Click|Change|Submit|Input|KeyDown|KeyUp|MouseDown|MouseUp)\s*="
)
SITE_HASH_LINK = re.compile(r'href\s*=\s*"(/[^"#]+#[^"]+)"')
SITE_VIDEO_TAG = re.compile(r"<video\b[^>]*>", re.S)
SITE_EXT_SCRIPT = re.compile(r"""<script\b[^>]*\bsrc\s*=\s*["']https?://""", re.I)


def site_static_rules():
    found = []
    for path in tracked("site/src"):
        if not path.endswith((".ts", ".tsx")) or ".test." in path or path.endswith("routeTree.gen.ts"):
            continue
        text = read(path)
        code = blank(text)
        for m in SITE_REACT_HOOK.finditer(code):
            line = code.count("\n", 0, m.start()) + 1
            found.append((path, line, f"{m.group(0)} never runs on prerendered static pages: "
                          "put browser behavior in site/src/page.ts"))
        for m in SITE_JSX_HANDLER.finditer(code):
            line = code.count("\n", 0, m.start()) + 1
            found.append((path, line, f"JSX handler {m.group(0)} never runs without client React: "
                          "wire interactions in site/src/page.ts"))
        for m in SITE_HASH_LINK.finditer(text):
            line = text.count("\n", 0, m.start()) + 1
            found.append((path, line, f"internal hash link {m.group(1)!r} makes the prerender "
                          "crawler emit a bogus page: link to the page path without #"))
        for m in SITE_VIDEO_TAG.finditer(text):
            if not re.search(r"\bmuted\b", m.group(0)):
                line = text.count("\n", 0, m.start()) + 1
                found.append((path, line, "<video> on site/ must carry muted"))
        for m in SITE_EXT_SCRIPT.finditer(text):
            line = text.count("\n", 0, m.start()) + 1
            found.append((path, line, "external <script> URL forbidden on site/ (no third-party scripts)"))
        if path.startswith("site/src/routes/") and path.endswith(".tsx") and not path.endswith(
                ("__root.tsx", "$.tsx")):
            if "pageHead(" not in code and "platformHead(" not in code:
                found.append((path, 1, "site route does not set its head via pageHead or platformHead "
                              "(site/src/seo.ts)"))
    return found


OURS_PATCH_NAME = re.compile(r"^chromium-[a-z0-9]+-[a-z0-9.-]+\.patch$")
UPSTREAM_REF = re.compile(r"(?:https?://|\bcommit\b|[0-9a-f]{7,40}\b|upstream|chromium|helium|ardia)", re.I)


def engine_patch_rules():
    series_path = "engine/series"
    if not (ROOT / series_path).exists():
        return []
    found = []
    series = []
    for n, raw in enumerate(read(series_path).splitlines(), 1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        rel = stripped.split()[0]
        series.append(rel)
        if not (ROOT / "engine/patches" / rel).exists():
            found.append((series_path, n, f"engine/series lists missing patch engine/patches/{rel}"))
    series_set = set(series)
    for folder in ("engine/patches/ours", "engine/patches/mac", "engine/patches/helium",
                   "engine/patches/ardia", "engine/patches/upstream"):
        for path in tracked(folder):
            if not path.endswith(".patch"):
                continue
            rel = path.removeprefix("engine/patches/")
            if rel not in series_set:
                found.append((path, 1, f"{path} is not listed in engine/series"))
            if folder in ("engine/patches/ours", "engine/patches/mac"):
                name = pathlib.PurePath(path).name
                if not OURS_PATCH_NAME.fullmatch(name):
                    found.append((path, 1, f"{name} must match chromium-<area>-<what>.patch"))
            else:
                header = read(path).split("\n--- ")[0].split("\ndiff --git")[0]
                if not UPSTREAM_REF.search(header):
                    found.append((path, 1, "copied/upstream patch must name its source and commit "
                                  "in its header"))
    return found


STABLE_RELEASE_CMD = re.compile(r'gh release create\s+(?:"?v\$version"?|"\$TAG")')


def non_release_latest_false():
    found = []
    for path in tracked(".github/workflows", "tools", "engine"):
        if not path.endswith((".yml", ".yaml", ".sh")) or path.endswith("-test.sh"):
            continue
        lines = read(path).splitlines()
        i = 0
        while i < len(lines):
            if "gh release create " in lines[i] and not lines[i].lstrip().startswith("#"):
                start = i + 1
                cmd = lines[i]
                while cmd.rstrip().endswith("\\") and i + 1 < len(lines):
                    i += 1
                    cmd = cmd.rstrip()[:-1] + " " + lines[i].strip()
                if not STABLE_RELEASE_CMD.search(cmd) and "--latest=false" not in cmd:
                    found.append((path, start, "non-release `gh release create` must pass "
                                  "--latest=false so download links never point to it"))
            i += 1
    return found


def workflow_security_rules():
    found = []
    for path in tracked(".github/workflows"):
        if not path.endswith((".yml", ".yaml")):
            continue
        text = read(path)
        if re.search(r"runs-on:.*self-hosted", text) and re.search(
                r"^\s*pull_request(?:_target)?\s*:", text, re.M):
            found.append((path, 1, "workflow using self-hosted runner must not trigger on "
                          "pull_request / pull_request_target"))
        lines = text.splitlines()
        in_run, run_indent = False, 0
        for idx, line in enumerate(lines, 1):
            m = re.match(r"^(\s*)(?:-\s*)?run:\s*(.*)$", line)
            if m:
                if re.search(r"\$\{\{[^}]*\bsecrets\.", m.group(2)):
                    found.append((path, idx, "pass secrets through env:, never inline in run:"))
                if m.group(2).strip() in ("|", "|-", ">", ">-"):
                    in_run, run_indent = True, len(m.group(1))
                else:
                    in_run = False
                continue
            if in_run:
                if not line.strip():
                    continue
                if len(line) - len(line.lstrip()) <= run_indent:
                    in_run = False
                elif re.search(r"\$\{\{[^}]*\bsecrets\.", line):
                    found.append((path, idx, "pass secrets through env:, never inline in run:"))
    return found


LICENSE_HEADER = re.compile(r"\b(?:Copyright|Licensed under|Adapted from|License,|SPDX-License-Identifier)\b", re.I)


def no_prose_comments():
    found = []
    for path in tracked("app/src", "app/crates"):
        if not path.endswith(".rs"):
            continue
        lines = read(path).splitlines()
        in_header = bool(lines and lines[0].lstrip().startswith("//"))
        header_end = 0
        if in_header:
            while header_end < len(lines) and lines[header_end].lstrip().startswith("//"):
                header_end += 1
            if not LICENSE_HEADER.search("\n".join(lines[:header_end])):
                header_end = 0
        in_safety = False
        for n, line in enumerate(lines, 1):
            stripped = line.lstrip()
            if n <= header_end:
                continue
            if not stripped.startswith("//"):
                in_safety = False
                continue
            if stripped.startswith("// SAFETY:"):
                in_safety = True
                continue
            if in_safety and not stripped.startswith("///"):
                continue
            found.append((path, n, "prose comment in app/src/ or app/crates/: name things so "
                          "code explains itself and keep comments to // SAFETY: or license "
                          "headers"))
    return found


PRIMITIVE_FORBIDDEN_DEPS = re.compile(
    r"^\s*(?:woven-(?:ui|state|agents|core-ffi|text-input|adblock)|browser)\s*=",
    re.M,
)


def primitives_boundaries():
    found = []
    manifest = "app/crates/woven-primitives/Cargo.toml"
    if (ROOT / manifest).is_file():
        for n, line in enumerate(read(manifest).splitlines(), 1):
            if PRIMITIVE_FORBIDDEN_DEPS.match(line):
                found.append((
                    manifest,
                    n,
                    "woven-primitives must not depend on browser or domain crates "
                    "(keep it headless and domain-free)",
                ))
    catalog_path = "app/crates/woven-primitives/CATALOG.md"
    if (ROOT / catalog_path).is_file():
        catalog = read(catalog_path)
        for area in ("controls", "overlays", "collections", "navigation"):
            prefix = f"app/crates/woven-primitives/src/{area}/"
            for path in tracked(prefix):
                rel = path[len(prefix):]
                if "/" in rel or not rel.endswith(".rs"):
                    continue
                stem = rel[:-3]
                if stem in ("mod", "support"):
                    continue
                token = f"{area}::{stem}"
                if token not in catalog:
                    found.append((
                        path,
                        1,
                        f"primitive module `{token}` is missing from "
                        "app/crates/woven-primitives/CATALOG.md",
                    ))
    return found


CLI_BINS = ("app/src/bridge.rs", "app/src/ilo_command.rs")


def cli_bins_stay_off_core():
    found = []
    for path in CLI_BINS:
        for n, line in enumerate(read(path).splitlines()):
            if "browser::" in line:
                found.append((path, n + 1, "a standalone CLI reaches into the browser crate, whose "
                              "objects call browser_core's bc_* functions that only Browser links, "
                              "so link.exe fails on Windows. Use woven_agents or woven_core_ffi."))
    return found


CORE_HEADER = "core/public/browser_core.h"
CORE_WRAPPERS = ("app/src/bc_safe.rs", "app/src/bc_api.rs")
CORE_FUNCTION = re.compile(r"\bBC_EXPORT\b[^;(]*?\b(bc_\w+)\s*\(")
CORE_NAME = re.compile(r"\bbc::(bc_\w+)\b")


def core_through_bc_safe():
    found = []
    functions = set(CORE_FUNCTION.findall(read(CORE_HEADER)))
    for path in tracked("app/src"):
        if not path.endswith(".rs") or path in CORE_WRAPPERS:
            continue
        for n, line in enumerate(read(path).splitlines()):
            for name in CORE_NAME.findall(line):
                if name in functions:
                    found.append((path, n + 1, f"{name} called outside bc_safe.rs: add a safe "
                                  "wrapper there and call that"))
    return found


def main():
    found = (bare_sleeps() + quiet_after_send() + run_places() +
             openbox_takes() + dollar_before_choice() + drive_event_names() +
             mac_outside_platform() + quiet_log_lines() + quiet_host_lines() +
             c_header_syntax() + spikes_isolation() + mobile_glass_boundaries() +
             mobile_desktop_triggers() + site_static_rules() + engine_patch_rules() +
             non_release_latest_false() + workflow_security_rules() +
             no_prose_comments() + primitives_boundaries() + cli_bins_stay_off_core() +
             core_through_bc_safe())
    for path, line, message in found:
        print(f"::error file={path},line={line}::{message}")
    print(f"{len(found)} found")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
