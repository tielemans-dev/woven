const fs = require("node:fs");

const LAYOUT_TABLES = /^core\/(split|tab)_keys_layouts\.txt$/;

const JOBS = {
  app_windows: [
    /^app\/platform\/windows\//,
    /^app\/windows\//,
    /^app\/crates\//,
    /^app\/patches\/gpui-windows-embedded\.patch$/,
    /^app\/build\.rs$/,
    /^app\/Cargo\.toml$/,
    LAYOUT_TABLES,
  ],
  core_linux: [/^core\//, /^engine\//, /^tools\/core-linux-pack\.sh$/],
  app_linux: [
    /^app\//,
    /^core\/public\//,
    LAYOUT_TABLES,
    /^tools\/(headless|parity)\.sh$/,
    /^\.github\/actions\/apt-install\//,
    /^\.github\/scripts\/apt-mirrors\.sh$/,
  ],
  app_mac: [
    /^app\/(?!check\/)/,
    /^core\/public\//,
    LAYOUT_TABLES,
  ],
  mac_syntax: [
    /^app\/platform\/mac\//,
    /^app\/platform\/host\.h$/,
    /^core\/public\//,
    /^tools\/update-order(\.py|-test\.sh)$/,
    /^app\/setup\.sh$/,
  ],
  mobile_ios: [
    /^mobile\//,
    /^core\/sync/,
    /^core\/site_searches\.cc$/,
    /^app\/design\/tokens\.toml$/,
    /^app\/ublock\.ini$/,
    /^\.github\/workflows\/extras\.yml$/,
  ],
  site: [/^site\//, /^\.github\/workflows\/extras\.yml$/],
  check_scripts: [
    /^app\/check\.sh$/,
    /^app\/check\/([^/]+\/)?[^/]+\.sh$/,
    /^app\/check\/quarantine\./,
    /^app\/src\//,
    /^app\/platform\//,
    /^core\//,
    /^tools\//,
    /^\.github\/workflows\//,
    /^\.github\/sparkle-mac-proof\/[^/]+\.sh$/,
    /^\.github\/scripts\/(runs|main-check|main-check-test|main-check-seen-test)\.sh$/,
  ],
};

const RUNS_EVERYTHING = [
  /^\.github\/workflows\/pr\.yml$/,
  /^\.github\/scripts\/(tree-proven|core-reused|core-reused-test)\.sh$/,
  /^\.github\/actions\/tree-proof\//,
  /^\.github\/scripts\/ci-changes\.(cjs|sh)$/,
  /^\.github\/actions\/ci-changes\//,
  /^tools\/core-same\.sh$/,
];

const INERT = [
  /^docs\//,
  /^(LICENSE|NOTICE|\.gitignore)$/,
  /^spikes\//,
  /^tools\//,
  /^\.github\/(ISSUE_TEMPLATE|triage|actions\/engine-windows-stage)\//,
  /^\.github\/[^/]+\.td$/,
  /^\.github\/workflows\//,
];

function decide(files, { windowsCode = false } = {}) {
  const needed = Object.fromEntries(Object.keys(JOBS).map((job) => [job, files === null]));
  for (const file of files ?? []) {
    if (file.endsWith(".md")) continue;
    const owners = Object.keys(JOBS).filter((job) => JOBS[job].some((rule) => rule.test(file)));
    if (owners.length > 0 && !RUNS_EVERYTHING.some((rule) => rule.test(file))) {
      for (const job of owners) needed[job] = true;
    } else if (RUNS_EVERYTHING.some((rule) => rule.test(file)) || !INERT.some((rule) => rule.test(file))) {
      console.error(`Runs everything: ${file}`);
      for (const job of Object.keys(needed)) needed[job] = true;
    }
  }
  if (windowsCode) needed.app_windows = true;
  return needed;
}

function main() {
  const args = process.argv.slice(2);
  const pathsIndex = args.indexOf("--paths");
  const files =
    pathsIndex === -1
      ? null
      : fs.readFileSync(args[pathsIndex + 1], "utf8").split("\n").filter(Boolean);
  const windowsCode = args.includes("--windows-code");
  for (const [job, needed] of Object.entries(decide(files, { windowsCode }))) {
    console.log(`${job}=${needed}`);
  }
}

module.exports = { decide };

if (require.main === module) main();
