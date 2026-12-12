const assert = require("node:assert/strict");
const test = require("node:test");
const { decide } = require("./ci-changes.cjs");

function started(...paths) {
  return Object.entries(decide(paths))
    .filter(([, needed]) => needed)
    .map(([job]) => job)
    .sort();
}

test("the split and tab keys' tables run the core's jobs and the UI's tests on each OS", () => {
  for (const table of ["core/split_keys_layouts.txt", "core/tab_keys_layouts.txt"]) {
    assert.deepEqual(started(table), ["app_linux", "app_mac", "app_windows", "check_scripts", "core_linux"]);
  }
});

test("an internal core file runs the core's jobs alone", () => {
  assert.deepEqual(started("core/tab.cc"), ["check_scripts", "core_linux"]);
});

test("the core's C header runs the UI's tests and the Mac syntax check", () => {
  assert.deepEqual(started("core/public/browser_core.h"), [
    "app_linux",
    "app_mac",
    "check_scripts",
    "core_linux",
    "mac_syntax",
  ]);
});

test("a check script runs the script checks and the Linux UI tests, never a live-window check", () => {
  assert.deepEqual(started("app/check/tabs.sh"), ["app_linux", "check_scripts"]);
  assert.deepEqual(started("app/check/board.sh"), ["app_linux", "check_scripts"]);
});

test("the Mac platform code runs the Mac syntax check", () => {
  assert.ok(started("app/platform/mac/drive.mm").includes("mac_syntax"));
  assert.ok(started("tools/update-order.py").includes("mac_syntax"));
  assert.ok(!started("app/platform/windows/host.cc").includes("mac_syntax"));
});

test("an app change to a line that names Windows runs UI on Windows, and another app change does not", () => {
  const composer = "app/src/shell/empty/composer.rs";
  assert.equal(decide([composer], { windowsCode: true }).app_windows, true);
  assert.ok(!started(composer).includes("app_windows"));
});

test("a shared app crate runs the UI's tests on each OS", () => {
  assert.deepEqual(started("app/crates/woven-core/src/lib.rs"), ["app_linux", "app_mac", "app_windows"]);
  assert.deepEqual(started("app/crates/woven-ui/Cargo.toml"), ["app_linux", "app_mac", "app_windows"]);
});

test("the engine's series runs the core's jobs", () => {
  assert.deepEqual(started("engine/series"), ["core_linux"]);
});

test("the Linux pack's lookup runs the core's Linux job", () => {
  assert.deepEqual(started("tools/core-linux-pack.sh"), ["check_scripts", "core_linux"]);
});

test("the site and the iPhone app run only their own jobs", () => {
  assert.deepEqual(started("site/index.html"), ["site"]);
  assert.deepEqual(started("mobile/ios/App.swift"), ["mobile_ios"]);
  assert.ok(started("core/sync_guard.cc").includes("mobile_ios"));
  assert.deepEqual(started(".github/workflows/extras.yml"), ["check_scripts", "mobile_ios", "site"]);
});

test("a workflow runs the check scripts alone, but pr.yml still runs everything", () => {
  assert.deepEqual(started(".github/workflows/triage.yml"), ["check_scripts"]);
  assert.deepEqual(started(".github/workflows/nightly.yml"), ["check_scripts"]);
  assert.equal(started(".github/workflows/pr.yml").length, Object.keys(decide([])).length);
});

test("docs and the engine runners' own actions run nothing", () => {
  assert.deepEqual(started("docs/roadmap.md", "docs/x.txt"), []);
  assert.deepEqual(started(".github/actions/engine-windows-stage/action.yml"), []);
});

test("an app-only change never starts the core's jobs", () => {
  const jobs = started("app/src/main.rs", "app/platform/linux/x.cc", "app/Cargo.toml");
  for (const job of ["core_linux", "mac_syntax"]) assert.ok(!jobs.includes(job), job);
});
