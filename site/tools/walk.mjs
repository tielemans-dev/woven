import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PLATFORMS, downloadUrl } from "../src/downloads.ts";

const [chrome, origin, out = "walk"] = process.argv.slice(2);
if (!chrome || !origin) {
  console.error("usage: node tools/walk.mjs <chrome> <origin> [out dir]");
  process.exit(2);
}
if (process.platform === "darwin" && !process.env.WALK_ON_HOST) {
  let vm = "0";
  try {
    vm = execFileSync("sysctl", ["-n", "kern.hv_vmm_present"], { encoding: "utf8" }).trim();
  } catch {}
  if (vm !== "1") {
    console.error("walk: this Mac isn't a VM; run it on a check VM or the Linux runner.");
    process.exit(2);
  }
}
mkdirSync(out, { recursive: true });

const profile = mkdtempSync(join(tmpdir(), "woven-site-walk-"));
const proc = spawn(
  chrome,
  [
    "--headless=new",
    "--remote-debugging-pipe",
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--hide-scrollbars",
    "--autoplay-policy=no-user-gesture-required",
    "--disable-features=OmniboxEverywhere",
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] },
);
const [, , , toChrome, fromChrome] = proc.stdio;

let exited = false;
const waiting = new Map();
proc.on("exit", () => {
  exited = true;
  for (const done of waiting.values()) done({ error: { message: "Chrome exited" } });
  waiting.clear();
});
toChrome.on("error", () => {});
function reap() {
  if (!exited) {
    try {
      proc.kill("SIGKILL");
    } catch {}
  }
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {}
}
process.on("exit", reap);
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => process.exit(130));
for (const kind of ["uncaughtException", "unhandledRejection"]) {
  process.on(kind, (error) => {
    console.error("walk:", error);
    process.exit(1);
  });
}
const limit = Number(process.env.WALK_TIMEOUT ?? 600) * 1000;
setTimeout(() => {
  console.error(`walk: gave up after ${limit / 1000} s`);
  process.exit(1);
}, limit).unref();

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let id = 0;
let session;
let errors = [];
let failed = [];
let loaded = false;
const asked = new Map();
const call = (method, params = {}) =>
  new Promise((done) => {
    waiting.set(++id, done);
    toChrome.write(JSON.stringify({ id, method, params, sessionId: session }) + "\0");
  });
const send = async (method, params) => {
  const answer = await call(method, params);
  if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
  return answer.result;
};

let buffer = "";
fromChrome.setEncoding("utf8");
fromChrome.on("data", (chunk) => {
  buffer += chunk;
  for (let end = buffer.indexOf("\0"); end >= 0; end = buffer.indexOf("\0")) {
    const m = JSON.parse(buffer.slice(0, end));
    buffer = buffer.slice(end + 1);
    if (m.id && waiting.has(m.id)) {
      waiting.get(m.id)(m);
      waiting.delete(m.id);
    }
    const p = m.params;
    if (m.method === "Page.loadEventFired") loaded = true;
    if (m.method === "Runtime.exceptionThrown")
      errors.push(p.exceptionDetails.exception?.description ?? p.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && p.type === "error")
      errors.push(p.args.map((a) => a.value ?? a.description).join(" "));
    if (m.method === "Network.requestWillBeSent") asked.set(p.requestId, p.request.url);
    if (m.method === "Network.responseReceived" && p.response.status >= 400)
      failed.push(`${p.response.status} ${p.response.url.replace(origin, "")}`);
    if (m.method === "Network.loadingFailed" && !p.canceled)
      failed.push(`${p.errorText} ${(asked.get(p.requestId) ?? "").replace(origin, "")}`);
  }
});

const problems = [];
const report = { pages: {} };
try {
  await walk();
} finally {
  session = undefined;
  if (!exited) await Promise.race([call("Browser.close"), sleep(2000)]);
  toChrome.end();
  for (let i = 0; i < 30 && !exited; i++) await sleep(100);
  reap();
}
writeFileSync(join(out, "report.json"), JSON.stringify(report, null, 1));
console.log(JSON.stringify(report));
if (problems.length) {
  console.error(`walk: ${problems.length} problems\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log(`walk: every page is in order; its pictures are in ${out}`);

async function walk() {
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  session = (await send("Target.attachToTarget", { targetId, flatten: true })).sessionId;
  await send("Page.enable");
  await send("Runtime.enable");
  await send("Network.enable");

  const js = async (expression, pressed = false) => {
    const r = await send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
      userGesture: pressed,
    });
    if (r.exceptionDetails)
      throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const shot = async (name) => {
    const r = await send("Page.captureScreenshot", { format: "jpeg", quality: 70 });
    writeFileSync(join(out, `${name}.jpg`), Buffer.from(r.data, "base64"));
  };
  const AGENTS = {
    mac: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36",
    windows:
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36",
    linux:
      "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36",
    phone:
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Mobile/15E148 Safari/604.1",
  };
  const PLATFORM = { mac: "MacIntel", windows: "Win32", linux: "Linux x86_64", phone: "iPhone" };
  const visitor = async (who, width, height) => {
    const phone = who === "phone";
    await send("Emulation.setDeviceMetricsOverride", {
      width: width ?? (phone ? 390 : 1440),
      height: height ?? (phone ? 844 : 900),
      deviceScaleFactor: 1,
      mobile: phone,
    });
    await send("Emulation.setTouchEmulationEnabled", { enabled: phone });
    await send("Emulation.setUserAgentOverride", {
      userAgent: AGENTS[who],
      platform: PLATFORM[who],
    });
  };
  const visit = async (path) => {
    errors = [];
    failed = [];
    loaded = false;
    await send("Page.navigate", { url: origin + path });
    for (let i = 0; i < 150 && !loaded; i++) await sleep(100);
    if (!loaded) problems.push(`${path}: never finished loading`);
    await js(`document.documentElement.style.scrollBehavior = "auto"`);
    await js(`document.fonts.ready.then(() => new Promise((done) => setTimeout(done, 500)))`);
  };
  const box = `(el) => { const r = el.getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map(Math.round); }`;
  const SHARED = `(() => {
    const box = ${box};
    return {
      title: document.title,
      wide: [innerWidth, document.documentElement.scrollWidth],
      tall: document.documentElement.scrollHeight,
      bar: box(document.querySelector(".nav")),
      links: [...document.querySelectorAll(".nav-links a")].filter((a) => a.offsetParent).map((a) => a.textContent.trim() + (a.getAttribute("aria-current") ? "*" : "")),
      get: [...document.querySelectorAll("a[data-get]")].map((a) => a.textContent + " -> " + a.getAttribute("href").split("/").pop().slice(0, 40)),
      foot: document.querySelectorAll(".foot nav a").length,
      nowhere: [...document.querySelectorAll('a[href^="#"]')].map((a) => a.getAttribute("href")).filter((h) => h.length > 1 && !document.getElementById(decodeURIComponent(h.slice(1)))),
      inner: [...new Set([...document.querySelectorAll('a[href^="/"]')].map((a) => a.getAttribute("href")))],
      small: [...document.querySelectorAll("main p, main li, main dd, main td, main figcaption, .foot a, .foot p")].filter((el) => el.offsetParent && parseFloat(getComputedStyle(el).fontSize) < 13).length,
      first: (() => {
        const lines = [...document.querySelectorAll("main h1, main h1 ~ p, .hero .note")].map((el) => { const all = document.createRange(); all.selectNodeContents(el); return all.getBoundingClientRect(); });
        return [Math.min(...lines.map((b) => b.top)) - document.querySelector(".nav").getBoundingClientRect().bottom, Math.min(...lines.map((b) => Math.min(b.left, innerWidth - b.right)))].map(Math.round);
      })(),
    };
  })()`;
  const FITS = `(() => {
    const brand = document.querySelector(".brand").getBoundingClientRect();
    const button = document.querySelector(".nav .button").getBoundingClientRect();
    return [Math.round(button.left - brand.right), Math.round(innerWidth - button.right)];
  })()`;
  const PAGES = [
    ["home", "/"],
    ["changelog", "/changelog"],
    ["help", "/help"],
    ["privacy", "/privacy"],
    ["mac", "/mac"],
    ["windows", "/windows"],
    ["linux", "/linux"],
    ["terms", "/terms"],
    ["404", "/404.html"],
  ];
  const inner = new Set();

  for (const who of ["mac", "phone"]) {
    await visitor(who);
    const width = who === "phone" ? 390 : 1440;
    for (const [name, path] of PAGES) {
      const at = `${name} at ${width}`;
      await visit(path);
      const page = await js(SHARED);
      for (const link of page.inner) inner.add(link);
      delete page.inner;
      await shot(`${name}-${width}-top`);
      await js(
        `scrollTo(0, Math.min(innerHeight * 0.9, document.documentElement.scrollHeight - innerHeight))`,
      );
      await sleep(900);
      if (who === "phone") page.fits = await js(FITS);
      await shot(`${name}-${width}-mid`);
      await js(`scrollTo(0, document.documentElement.scrollHeight)`);
      await sleep(900);
      await shot(`${name}-${width}-foot`);
      page.errors = errors;
      page.failed = failed.filter(
        (one) => one !== "404 /github.json" && (name !== "404" || !one.startsWith("404 /404")),
      );
      report.pages[at] = page;

      for (const error of page.errors) problems.push(`${at}: ${error}`);
      for (const one of page.failed) problems.push(`${at}: didn't load: ${one}`);
      if (page.wide[0] !== width || page.wide[1] > width)
        problems.push(`${at}: the page is ${Math.max(...page.wide)} wide`);
      if (page.foot !== 12) problems.push(`${at}: the foot has ${page.foot} links`);
      if (page.nowhere.length)
        problems.push(`${at}: links to no part of the page: ${page.nowhere}`);
      if (page.small) problems.push(`${at}: ${page.small} lines of text under 13 px`);
      if (
        who === "mac" &&
        page.links.map((one) => one.replace(/\d+$/, "")).join() !== expectLinks(path)
      )
        problems.push(`${at}: the bar reads ${page.links.join(" · ")}`);
      if (page.fits && (page.fits[0] < 12 || page.fits[1] < 16))
        problems.push(
          `${at}: the bar's button is ${page.fits[0]} px from the mark, ${page.fits[1]} from the side`,
        );
      if (page.first[0] < 0) problems.push(`${at}: the bar lies over the page's first words`);
      if (page.first[1] < 16)
        problems.push(
          `${at}: its first words come within ${page.first[1]} px of the screen's side`,
        );
    }
  }

  const LABELS = [
    "Send to my computer",
    "Download for Mac",
    "Download for Windows",
    "Download for Linux",
  ];
  const FALLBACK = `font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", "Helvetica Neue", Arial, sans-serif`;
  report.fits = {};
  for (const width of [320, 360, 390, 440]) {
    await visitor("phone", width, 800);
    await visit("/");
    await shot(`home-${width}-bar`);
    for (const label of LABELS) {
      for (const [face, style] of [
        ["in its face", ""],
        ["in its fallback face", FALLBACK],
      ]) {
        const fits = await js(
          `(() => { const a = document.querySelector(".nav .button"); a.textContent = ${JSON.stringify(label)}; for (const el of [a, document.querySelector(".brand")]) el.style.cssText = ${JSON.stringify(style)}; return new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))); })().then(() => ${FITS})`,
        );
        const at = `home at ${width}, "${label}" ${face}`;
        report.fits[at] = fits;
        if (fits[0] < 12 || fits[1] < 16)
          problems.push(
            `${at}: the bar's button is ${fits[0]} px from the mark, ${fits[1]} from the side`,
          );
      }
    }
  }

  for (const [width, height] of [
    [440, 760],
    [852, 340],
    [844, 390],
    [667, 375],
  ]) {
    const at = `home at ${width} by ${height}`;
    await visitor("phone", width, height);
    await visit("/");
    const page = await js(SHARED);
    await shot(`home-${width}-rest`);
    report.pages[at] = { wide: page.wide, first: page.first };
    if (page.wide[1] > width) problems.push(`${at}: the page is ${page.wide[1]} wide`);
    if (page.first[0] < 0) problems.push(`${at}: the bar lies over the page's first words`);
    if (page.first[1] < 16)
      problems.push(`${at}: its first words come within ${page.first[1]} px of the screen's side`);
  }

  report.inner = {};
  for (const link of inner) {
    const status = await js(
      `fetch(${JSON.stringify(link.split("#")[0])}).then((answer) => answer.status)`,
    );
    report.inner[link] = status;
    if (status !== 200) problems.push(`a link to ${link} gets ${status}`);
  }

  report.downloads = {};
  for (const who of ["windows", "linux"]) {
    await visitor(who);
    for (const path of ["/", "/mac", "/help"]) {
      await visit(path);
      const gets = await js(
        `[...document.querySelectorAll("a[data-get]")].map((a) => [a.dataset.get, a.getAttribute("href")])`,
      );
      report.downloads[`${who} ${path}`] = gets;
      for (const [own, href] of gets) {
        const id = own === "mac" ? "mac" : who;
        const want = downloadUrl(PLATFORMS.find((platform) => platform.id === id));
        if (href !== want)
          problems.push(`${path} on ${who}: a download goes to ${href}, not ${want}`);
      }
    }
  }

  await visitor("mac");
  await visit("/");
  report.fonts = await js(
    `[...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family + " " + f.weight)`,
  );
  if (!report.fonts.some((one) => one.startsWith("Outfit")))
    problems.push(`home: its fonts are ${report.fonts}`);
  for (const part of ["any", "yours", "asked", "changes", "end"]) {
    await js(
      `document.querySelector("section.${part}").scrollIntoView({ block: "start" }); scrollBy(0, -90)`,
    );
    await sleep(1200);
    await shot(`home-1440-${part}`);
  }
  for (const error of errors) problems.push(`home: ${error}`);

  await visit("/changelog");
  const log = (report.changelog = {});
  log.releases = await js(`document.querySelectorAll(".release").length`);
  log.folded = await js(`document.querySelectorAll(".release details:not([open])").length`);
  const third = `document.querySelectorAll(".release")[2]`;
  await js(`${third}.scrollIntoView({ block: "start" })`);
  await sleep(600);
  log.read = await js(`[document.querySelector(".side a.here")?.hash, "#" + ${third}.id]`);
  if (log.read[0] !== log.read[1])
    problems.push(`changelog: the index marks ${log.read[0]}, reading ${log.read[1]}`);
  if (await js(`!!document.querySelector(".clips .enlarge")`)) {
    await js(`document.querySelector(".clips .enlarge").scrollIntoView({ block: "center" })`);
    await js(`document.querySelector(".clips .enlarge").click()`);
    // Software-decoded video can start late: wait for it to play, up to a deadline, not a fixed sleep.
    await js(
      `new Promise((done) => { const end = Date.now() + 10000; const tick = () => { const d = document.querySelector(".view"), v = d && d.querySelector("video"); if ((d && d.open && v && !v.paused && v.currentTime > 0) || Date.now() > end) done(); else setTimeout(tick, 50); }; tick(); })`,
    );
    log.view = await js(
      `(() => { const d = document.querySelector(".view"), v = d.querySelector("video"); return { open: d.open, size: v && (${box})(v).slice(2), playing: v && !v.paused, screen: [innerWidth, innerHeight] }; })()`,
    );
    await shot("changelog-1440-clip");
    if (!log.view.open || !log.view.playing)
      problems.push("changelog: a clip didn't stand up and play");
    await js(`document.querySelector(".view .shut").click()`);
    await sleep(500);
    if (await js(`document.querySelector(".view").open || !!document.querySelector(".view video")`))
      problems.push("changelog: the clip's view didn't close and clear");
  }
  if (log.folded) {
    await js(
      `document.querySelector(".release details:not([open]) summary").scrollIntoView({ block: "center" })`,
    );
    await js(`document.querySelector(".release details:not([open]) summary").click()`);
    await sleep(300);
    await shot("changelog-1440-opened");
    if (
      (await js(`document.querySelectorAll(".release details:not([open])").length`)) !==
      log.folded - 1
    )
      problems.push("changelog: a folded kind didn't open");
  }
  await js(`document.querySelector('.filter button[data-os="linux"]').click(); scrollTo(0, 560)`);
  await sleep(400);
  log.linux = await js(
    `[document.querySelectorAll(".kind li:not([hidden])").length, document.querySelectorAll(".kind li").length]`,
  );
  await shot("changelog-1440-linux");
  if (!log.linux[0] || log.linux[0] >= log.linux[1])
    problems.push(`changelog: Linux's changes are ${log.linux[0]} of ${log.linux[1]}`);
  for (const error of errors) problems.push(`changelog: ${error}`);

  await visitor("phone");
  await visit("/changelog");
  if (await js(`!!document.querySelector(".clips .enlarge")`)) {
    await js(`document.querySelector(".clips .enlarge").scrollIntoView({ block: "center" })`);
    await js(`document.querySelector(".clips .enlarge").click()`, true);
    await sleep(900);
    log.phone = await js(
      `({ whole: document.fullscreenElement?.tagName, controls: document.fullscreenElement?.controls })`,
    );
    if (log.phone.whole !== "VIDEO" || !log.phone.controls)
      problems.push("changelog on a phone: a clip didn't open in the player with its controls");
    await js(`document.fullscreenElement && document.exitFullscreen()`);
    await sleep(500);
  }

  await visitor("mac");
  for (const path of ["/help", "/privacy"]) {
    await visit(path);
    const part = `document.querySelectorAll(".text > section")[2]`;
    await js(`${part}.scrollIntoView({ block: "start" })`);
    await sleep(500);
    const read = await js(`[document.querySelector(".side a.here")?.hash, "#" + ${part}.id]`);
    await shot(`${path.slice(1)}-1440-read`);
    if (read[0] !== read[1])
      problems.push(`${path}: the index marks ${read[0]}, reading ${read[1]}`);
  }

  await send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-reduced-motion", value: "reduce" }],
  });
  await visit("/");
  const moving = await js(
    `document.getAnimations().filter((a) => a.playState === "running" && a.timeline === document.timeline).map((a) => a.animationName)`,
  );
  if (moving.length) problems.push(`/: ${moving} move for a visitor who asked for no motion`);
  for (const path of ["/changelog"]) {
    await visit(path);
    await js(`document.querySelectorAll("video")[1]?.scrollIntoView({ block: "center" })`);
    await sleep(900);
    const clips = await js(
      `[...document.querySelectorAll("video")].slice(0, 4).map((v) => [v.controls, v.paused, v.poster.split("/").pop()])`,
    );
    report[`still ${path}`] = clips;
    if (clips.some(([, paused]) => !paused))
      problems.push(`${path}: a clip moves for a visitor who asked for no motion`);
  }
}

function expectLinks(path) {
  return [
    "Threads",
    "Open source",
    "Changelog" + (path === "/changelog" ? "*" : ""),
    "Download for Mac",
  ].join();
}
