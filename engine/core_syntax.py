"""The core's compile, checked in minutes on a hosted runner before an engine build: the Mac's
(#2668), Linux's in place of the half hour Core on Linux spends preparing a tree (#3917), and the
Windows engine's pack for its own check (#3105).

pack <src> <out.tar.zst> [<out dir>]: run in the Mac engine build's tree once it's built, in
  out/Release unless named. It packs what a compile of //browser_core reads besides the core and the
  macOS SDK. That's every header in the tree and the build's gen/, not only the ones the engine's
  core includes, so a branch's new include is there too. Then Chromium's libc++ and clang, and the
  core's compile variables from its .ninja files: about 200 MB, against the tree's 8 GB. The out dir
  is packed as out/Release, where a check looks. The pack is public, in the Mac engine's release, so
  its build files are rewritten as the Windows pack's are, and a symlink that names the machine's
  paths is packed as the file it leads to.
pack <src> <out.tar.zst> <out dir> <toolchain dir>: the same for the Windows engine's cross build,
  less clang, which a check takes as Chromium's Windows package at the build's revision. Nothing of
  Microsoft's goes in: no file from the toolchain dir, whose compiler and SDK Microsoft's licence
  keeps on the owner's machine (engine/README.md, Windows), nor the Microsoft sources
  ungoogled-chromium-windows downloads into the tree. The pack is public, and the build machine's
  paths in the core's build files are rewritten: the tree's as ../.., where a compile runs, and the
  toolchain's as a path that holds nothing. A packed file that still names the machine's home,
  account or engine directory stops it.
pack --platform linux <src> <out.tar.zst>: the same for the Linux engine's build, in out/Default,
  with the tests' target, which that build compiles too. The sysroot it compiles against is in the
  tree, so it's packed with the tree's headers. Its build files are rewritten as the Windows pack's.
pack --platform linux --core-only <src> <out.tar.zst>: the same from a tree engine/check-linux.sh
  compiled, not a built engine (engine-linux.yml, on main): its gen/ holds only the headers the
  core's targets needed, so the pack says so in core-only.txt.
plain-sources: reads a BUILD.gn's unified diff on stdin and exits 0 if it only adds or removes plain
  .cc/.h source entries, which a check follows, and 1 otherwise (Core on Linux's pack step).
check <pack dir> <checkout> [<engine dir>]: runs clang -fsyntax-only on each core file the engine
  compiled, as the branch has it, with the build's own flags, against the runner's SDK. The engine
  dir is the engine/ the packed engine was built from: its series and patches. Given it, the pack's
  headers are first brought to the branch's own patches, as engine/tree.sh brings a tree, so a core
  change that needs a new engine patch is checked with it (#2747). A branch whose patches change
  what the engine generates headers from exits 3, as needing a newer pack (#4347). A file whose
  target's packed flags find no header it includes is checked again with the core's flags, as the
  branch may have given its target a dependency the pack's build files don't have yet (#3868).
check --platform linux <pack dir> <checkout> <engine dir>: the same against a Linux pack, with
  each file its build compiled, tests included. Where the pack can't stand for the engine, as the
  branch needs an engine patch the packed headers don't take or changes what the engine generates
  headers from, it exits 3, and Core on Linux compiles the core in a tree of its own instead. So
  does a core-only pack where a file finds no header it includes: one generated for a target the
  core didn't need yet is missing from the pack, not from the engine.
check --platform windows <pack dir> <checkout> <engine dir>: the same against the Windows cross
  build's pack, with clang-cl /Zs on each file that build compiled, platform/win/ included. Run it
  in a Visual Studio developer environment: the pack holds nothing of Microsoft's, so MSVC's and the
  Windows SDK's headers come from the runner's INCLUDE (Core's Windows syntax puts the SDK the
  pack's build/vs_toolchain.py names in it), and clang-cl from Chromium's package at the
  pack's revision (its tools/clang/scripts/update.py), fetched into the pack once. Where the pack
  can't stand for the engine, it exits 3, and the Windows engine's own build is left to compile it.
"""
import concurrent.futures
import getpass
import io
import os
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import time

HEADER = re.compile(r"\.(h|hh|hpp|inc|def|ipp)$")
CLANG = "third_party/llvm-build/Release+Asserts"
OUT = "out/Release"
LINUX_OUT = "out/Default"
FALL_BACK = 3
WHOLE = [
    "third_party/libc++/src/include",
    "third_party/libc++abi/src/include",
    "buildtools/third_party/libc++",
    CLANG + "/lib/clang",
]
FLAG_FILES = ["build/config/warning_suppression.txt"]
SKIP = {"out", "third_party/llvm-build", "third_party/llvm", ".git"}
MICROSOFT = {
    "third_party/microsoft_dxheaders",
    "third_party/microsoft_webauthn",
    "third_party/microsoft_multimedia_redirection",
}
TOOLCHAIN_PARTS = ["windows kits", "vc/tools", "win_sdk", "vs_files", "dia sdk"]
WINDOWS_FILES = ["tools/clang/scripts/update.py", "build/vs_toolchain.py"]
CORE_FILES = "core-files.txt"
CORE_ONLY = "core-only.txt"
NO_TOOLCHAIN = "/windows-toolchain"
GENERATES = re.compile(r"\.(mojom|proto|pdl|idl|json5|gni?)$|(^|/)BUILD\.gn$")


def files_under(src, top, keep=lambda name: True, skip=()):
    for d, dirs, files in os.walk(os.path.join(src, top)):
        rel = os.path.relpath(d, src)
        dirs[:] = [x for x in dirs if os.path.normpath(os.path.join(rel, x)) not in skip]
        yield from (
            os.path.normpath(os.path.join(rel, f)).replace(os.sep, "/") for f in files if keep(f)
        )


def pack(src, archive, out=OUT, toolchain=None, linux=False, core_only=False):
    windows = toolchain is not None
    if linux:
        out = LINUX_OUT
    out = os.path.normpath(out)
    packed_out = out if windows or linux else OUT
    is_header = HEADER.search
    names = list(files_under(src, ".", is_header, (SKIP | MICROSOFT) if windows else SKIP))
    names += files_under(src, out + "/gen", is_header)
    for d in WHOLE:
        if not (windows and d.startswith(CLANG)):
            names += files_under(src, d)
    names += FLAG_FILES
    if linux:
        names += flag_files(src, out)
    if windows:
        names += WINDOWS_FILES
    else:
        clang_bin = os.path.join(CLANG, "bin")
        names += [
            os.path.join(clang_bin, f)
            for f in os.listdir(os.path.join(src, clang_bin))
            if re.fullmatch(r"clang(\+\+|-\d+)?", f)
        ]
    names += files_under(src, out + "/obj/browser_core", lambda f: f.endswith(".ninja"))
    names.append(out + "/args.gn")
    core_files = [os.path.relpath(p, "browser_core") for p in files_under(src, "browser_core")]
    if not core_files:
        sys.exit("No core files in the tree's browser_core.")
    written = {os.path.join(out, CORE_FILES): "".join(p + "\n" for p in core_files).encode()}
    if core_only:
        written[os.path.join(out, CORE_ONLY)] = (
            b"gen/ holds only the headers engine/check-linux.sh generated for the core's targets.\n"
        )
    names = in_tree(src, toolchain, names)
    if windows:
        not_microsoft(names)
    written.update(scrubbed(src, out, toolchain, names))
    names = sorted(set(names) - set(written))

    def arcname(name):
        if name == out or name.startswith(out + os.sep):
            name = packed_out + name[len(out):]
        return "src/" + name

    zstd = subprocess.Popen(["zstd", "-10", "-T0", "-q", "-f", "-o", archive], stdin=subprocess.PIPE)
    with tarfile.open(fileobj=zstd.stdin, mode="w|", dereference=windows) as t:
        for name in names:
            path = os.path.join(src, name)
            if os.path.islink(path) and leaves_tree(name, os.readlink(path)):
                path = os.path.realpath(path)
            t.add(path, arcname=arcname(name), recursive=False, filter=anonymous)
        for name, data in sorted(written.items()):
            info = tarfile.TarInfo(arcname(name))
            info.size, info.mtime, info.mode = len(data), int(time.time()), 0o644
            t.addfile(info, io.BytesIO(data))
    zstd.stdin.close()
    if zstd.wait():
        sys.exit("zstd failed")
    print(f"Packed {len(names) + len(written)} files in {os.path.getsize(archive) / 1e6:.0f} MB.")


def leaves_tree(name, target):
    return os.path.isabs(target) or os.path.normpath(os.path.join(os.path.dirname(name), target)).startswith("..")


def anonymous(info):
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def flag_files(src, out):
    found = set()
    for name in files_under(src, out + "/obj/browser_core", lambda f: f.endswith(".ninja")):
        for line in open(os.path.join(src, name)):
            if re.match(r"(defines|include_dirs|cflags\w*) = ", line):
                found.update(
                    p
                    for p in re.findall(r"\.\./\.\./([^\s=]+)", line)
                    if not p.startswith("browser_core/") and os.path.isfile(os.path.join(src, p))
                )
    return sorted(found)


def in_tree(src, toolchain, names):
    root = os.path.realpath(src)
    kept = os.path.realpath(toolchain) + os.sep if toolchain else None
    inside = [
        name
        for name in names
        for real in [os.path.realpath(os.path.join(src, name))]
        if real.startswith(root + os.sep) and not (kept and real.startswith(kept))
    ]
    if len(inside) < len(names):
        print(f"Left out {len(names) - len(inside)} files that lead out of the tree.")
    return inside


def not_microsoft(names):
    found = [
        name
        for name in names
        for path in ["/" + name.replace(os.sep, "/").lower() + "/"]
        if any("/" + part + "/" in path for part in TOOLCHAIN_PARTS)
        or re.search(r"/third_party/microsoft_[^/]*/", path)
    ]
    if found:
        sys.exit(
            f"{len(found)} packed files are in a copy of Microsoft's toolchain or SDK, or of its "
            f"sources, such as {found[0]}."
        )


def scrubbed(src, out, toolchain, names):
    root = os.path.realpath(src)
    paths = {os.path.abspath(src): "../..", root: "../.."}
    if toolchain:
        for path in [os.path.abspath(toolchain), os.path.realpath(toolchain)]:
            paths[path] = NO_TOOLCHAIN
    rewrites = sorted(paths.items(), key=lambda kv: -len(kv[0]))
    machine = [
        m.encode()
        for m in [
            os.path.expanduser("~"),
            os.path.dirname(os.path.dirname(root)),
            "/" + getpass.getuser() + "/",
        ]
        if m.strip("/")
    ]
    rewritten = [n for n in names if n == os.path.join(out, "args.gn") or n.endswith(".ninja")]
    rewritten += [n for n in names if n.startswith(out + "/gen/")]
    written, named = {}, []
    for name in rewritten:
        with open(os.path.join(src, name), "rb") as f:
            data = f.read()
        new = data
        for path, to in rewrites:
            new = new.replace(path.encode(), to.encode())
        if new != data or not name.startswith(out + "/gen/"):
            written[name] = new
        if new != data:
            print(f"Rewrote the build machine's paths in {name}.")
        if any(m in new for m in machine):
            named.append(name)
    if named:
        sys.exit(
            f"{len(named)} packed files name the build machine's home, account or engine "
            f"directory, such as {named[0]}."
        )
    return written


def compiles(out_dir, tests=False):
    found = []
    core = os.path.join(out_dir, "obj/browser_core")
    for name in sorted(os.listdir(core)):
        if not name.endswith(".ninja") or (name.endswith("_unittests.ninja") and not tests):
            continue
        variables, builds = {}, []
        for line in open(os.path.join(core, name)):
            m = re.match(r"^(\w+) = (.*)$", line)
            if m:
                variables[m.group(1)] = re.sub(r"\$([$: ])", r"\1", m.group(2))
            m = re.match(r"^build \S+: (cxx|objcxx) \.\./\.\./browser_core/(\S+)", line)
            if m:
                builds.append((m.group(2), m.group(1)))
        target = name[: -len(".ninja")]
        found += [(source, rule, variables, target) for source, rule in builds]
    return found


def command(clang, rule, variables, source, windows=False):
    keys = ["defines", "include_dirs", "framework_dirs", "cflags"]
    keys.append("cflags_cc" if rule == "cxx" else "cflags_objcc")
    args = [
        a
        for a in shlex.split(" ".join(variables.get(k, "") for k in keys))
        if not a.startswith(("-fprofile-use", "-fcrash-diagnostics-dir"))
    ]
    only = "/Zs" if windows else "-fsyntax-only"
    return [clang, *args, "-fno-color-diagnostics", only, "../../browser_core/" + source]


def clang_cl(src):
    clang = os.path.join(src, CLANG, "bin", "clang-cl.exe")
    if not os.path.exists(clang):
        print("Fetching Chromium's clang for Windows at the pack's revision.")
        subprocess.run(
            [sys.executable, os.path.join(src, "tools/clang/scripts/update.py")], check=True
        )
    return os.path.abspath(clang)


def xcrun(*args):
    return subprocess.run(
        ["xcrun", "--sdk", "macosx", *args], capture_output=True, text=True, check=True
    ).stdout.strip()


def series(engine, major, mac=True):
    names = []
    for line in open(os.path.join(engine, "series")):
        if line.startswith("#") or not line.split():
            continue
        name, when = (line.split() + [""])[:2]
        if name.startswith("mac/") and not mac:
            continue
        if when.startswith("<") and major >= int(when[1:]):
            continue
        if when.startswith(">=") and major < int(when[2:]):
            continue
        names.append(name)
    return names


def sections(text):
    found, path, lines = [], None, text.splitlines(keepends=True)
    for i, line in enumerate(lines):
        if line.startswith("--- ") and i + 1 < len(lines) and lines[i + 1].startswith("+++ "):
            old, new = line[4:].split()[0], lines[i + 1][4:].split()[0]
            path = re.sub(r"^[ab]/", "", new if new != "/dev/null" else old)
            found.append([path, ""])
        elif line.startswith("diff "):
            path = None
        if path:
            found[-1][1] += line
    return found


def engine_patches(src, checkout, built, mac=True):
    pins = open(os.path.join(checkout, "engine/pins.ini")).read()
    major = int(re.search(r"^\s*version\s*=\s*(\d+)\.", pins, re.M).group(1))

    def headers(engine):
        out = []
        for name in series(engine, major, mac):
            parts = sections(open(os.path.join(engine, "patches", name)).read())
            text = "".join(t for path, t in parts if HEADER.search(path))
            generates = [(path, t) for path, t in parts if GENERATES.search(path)]
            out.append((name, text, generates))
        return out

    had, wants = headers(built), headers(os.path.join(checkout, "engine"))
    generated = {name: g for name, _, g in had}
    wanted = {name: g for name, _, g in wants}

    def generators(patches):
        return sorted(hunk for _, _, g in patches for hunk in g)

    unpacked = [] if generators(had) == generators(wants) else [
        f"{name} ({', '.join(path for path, _ in wanted.get(name) or generated[name])})"
        for name in dict.fromkeys([*wanted, *generated])
        if wanted.get(name, []) != generated.get(name, [])
    ]
    had = [(name, text) for name, text, _ in had if text]
    wants = [(name, text) for name, text, _ in wants if text]
    first = 0
    while first < min(len(had), len(wants)) and had[first] == wants[first]:
        first += 1

    def patch(text, *args):
        return subprocess.run(
            ["patch", "-d", src, "-p1", "-F0", "-s", *args],
            input=text, capture_output=True, text=True,
        ).returncode == 0

    lines = []
    for name, text in reversed(had[first:]):
        if not (patch(text, "-R", "--dry-run") and patch(text, "-R")):
            return lines, (
                f"The packed engine's headers don't hold {name} as the commit it was built from "
                "has it, so this can't bring them to the branch's patches."
            ), unpacked
    for name, text in wants[first:]:
        if not (patch(text, "-N", "--dry-run") and patch(text, "-N")):
            files = ", ".join(path for path, _ in sections(text))
            return lines, (
                f"This branch's core needs an engine with patch {name}: its change to {files} "
                "doesn't apply to the packed engine's headers, so the core can't be checked here "
                f"until {'a Mac' if mac else 'an'} engine with it is built."
            ), unpacked
    out = [name for name, text in had[first:] if (name, text) not in wants]
    put = [name for name, text in wants[first:] if (name, text) not in had]
    if out:
        lines.append(
            "Taken out of the packed engine's headers, as this branch doesn't have them so: "
            + ", ".join(out) + "."
        )
    if put:
        lines.append(
            "Put into the packed engine's headers, as this branch has them: " + ", ".join(put) + "."
        )
    if unpacked:
        lines.append(
            "This branch changes what the engine generates headers from, which the pack holds only "
            "as the engine built them, so an error from those needs an engine with the patch: "
            + ", ".join(unpacked) + "."
        )
    return lines, None, unpacked


def resolve_includes(core_dir):
    all_files = sorted(files_under(core_dir, "."))
    file_set = set(all_files)
    by_basename = {}
    for rel in all_files:
        by_basename.setdefault(os.path.basename(rel), []).append(rel)
    include_re = re.compile(r'^\s*#\s*include\s*"([^"]+)"', re.M)
    deps = {}
    for rel in all_files:
        try:
            with open(os.path.join(core_dir, rel), errors="replace") as f:
                text = f.read()
        except OSError:
            continue
        parent = os.path.dirname(rel)
        found = set()
        for inc in include_re.findall(text):
            inc = inc.replace("\\", "/")
            candidates = []
            if inc.startswith("browser_core/"):
                candidates.append(os.path.normpath(inc[len("browser_core/"):]))
            candidates.append(os.path.normpath(os.path.join(parent, inc)))
            candidates.append(os.path.normpath(inc))
            matched = [c for c in candidates if c in file_set]
            if matched:
                found.update(matched)
            else:
                base = os.path.basename(inc)
                for c in by_basename.get(base, ()):
                    if c == inc or c.endswith("/" + inc):
                        found.add(c)
        deps[rel] = found
    return deps


PLAIN_SOURCE = re.compile(r'[+-]\s*"[\w./+-]+\.(cc|h)",?\s*')
DIFF_HEADERS = ("diff --git ", "index ", "--- ", "+++ ", "@@")


def plain_sources_only(diff):
    """Whether a BUILD.gn's unified diff only adds or removes plain .cc/.h source entries.

    The pack's flags are per target, and check() already compiles a file the pack lacks with the
    core's flags and notes a file the branch dropped, so such a diff leaves the pack as good as it
    was. Any other line (a dep, define, config, comment, new or deleted file) is not plain."""
    changes = 0
    for line in diff.splitlines():
        if line.startswith(DIFF_HEADERS):
            continue
        if not PLAIN_SOURCE.fullmatch(line):
            return False
        changes += 1
    return changes > 0


def select_jobs(jobs, core_dir, changed_paths, added=()):
    changed = [p.strip().replace("\\", "/") for p in changed_paths if p.strip()]
    for path in changed:
        if path.startswith("engine/"):
            return jobs, "all (engine changed)"
        if path == "core/public/browser_core.h":
            return jobs, "all (core/public/browser_core.h changed)"
        if path.startswith("core/") and GENERATES.search(path):
            return jobs, f"all ({path} changed)"

    core_changed = {
        p[len("core/"):]
        for p in changed
        if p.startswith("core/") and not p.endswith(".md")
    }
    if not core_changed:
        smoke = [j for j in jobs if j[0] == "browser_core.cc"] or jobs[:1]
        return smoke, "smoke (no core/engine files changed)"

    changed_headers = {p for p in core_changed if HEADER.search(p)}
    affected = set(core_changed) | set(added)
    if changed_headers:
        deps = resolve_includes(core_dir)
        rdeps = {}
        for src, incs in deps.items():
            for inc in incs:
                rdeps.setdefault(inc, set()).add(src)
        queue = list(changed_headers)
        seen = set(changed_headers)
        while queue:
            cur = queue.pop()
            for user in rdeps.get(cur, ()):
                if user not in seen:
                    seen.add(user)
                    affected.add(user)
                    if HEADER.search(user):
                        queue.append(user)

    selected = [j for j in jobs if j[0] in affected]
    if not selected:
        smoke = [j for j in jobs if j[0] == "browser_core.cc"] or jobs[:1]
        return smoke, "smoke (changed core files not built on this OS)"
    return selected, "changed-file subset"


def check(pack_dir, checkout, built=None, linux=False, changed_file=None, windows=False):
    src = os.path.join(pack_dir, "src")
    if windows and not os.environ.get("INCLUDE"):
        sys.exit(
            "No INCLUDE: run this in a Visual Studio developer environment (vcvars64), whose "
            "INCLUDE names MSVC's and the Windows SDK's headers, which the pack doesn't hold."
        )
    engine_lines, error, unpacked = (
        engine_patches(src, checkout, built, mac=not (linux or windows))
        if built
        else ([], None, [])
    )
    if (linux or windows) and (error or unpacked):
        instead = (
            "So the core isn't checked for Windows here, and the Windows engine's build compiles it."
            if windows
            else "So the core is compiled in a tree of this branch's own instead."
        )
        print(f"::notice::{error or engine_lines[-1]} {instead}")
        summary("\n\n".join([*engine_lines, *([error] if error else []), instead]))
        return FALL_BACK
    if error:
        print(f"::error::{error}")
        summary("\n\n".join([*engine_lines, error]))
        return 1
    if unpacked:
        gap = (
            f"{engine_lines[-1]} So this branch's core needs a newer pack from an engine with them."
        )
        print(f"::error::{gap}")
        summary("\n\n".join([*engine_lines[:-1], gap]))
        return FALL_BACK
    out_dir = os.path.join(src, LINUX_OUT if linux or windows else OUT)
    core = os.path.join(os.path.abspath(checkout), "core")
    if not os.path.lexists(os.path.join(src, "browser_core")):
        if windows:
            # A symlink needs a privilege a Windows account may not have.
            shutil.copytree(core, os.path.join(src, "browser_core"))
        else:
            os.symlink(core, os.path.join(src, "browser_core"))
    if not (linux or windows):
        ninja = open(os.path.join(out_dir, "obj/browser_core/browser_core.ninja")).read()
        sysroot = re.search(r"-isysroot (\S+)", ninja).group(1)
        built_with = re.search(r"MacOSX([\d.]+)\.sdk", sysroot).group(1)
        have = xcrun("--show-sdk-version")
        if have != built_with:
            print(
                f"::warning::The engine was built with macOS SDK {built_with}, and this has {have}."
            )
        os.makedirs(os.path.dirname(os.path.join(out_dir, sysroot)), exist_ok=True)
        if not os.path.lexists(os.path.join(out_dir, sysroot)):
            os.symlink(xcrun("--show-sdk-path"), os.path.join(out_dir, sysroot))

    built = compiles(out_dir, tests=linux)
    jobs = [job for job in built if os.path.exists(os.path.join(core, job[0]))]
    gone = [job[0] for job in built if not os.path.exists(os.path.join(core, job[0]))]
    before = set(open(os.path.join(out_dir, CORE_FILES)).read().splitlines())
    sources = (".cc",) if linux or windows else (".mm", ".cc")
    added = [
        f
        for f in sorted(files_under(core, ".", lambda f: f.endswith(sources)))
        if f not in before and not f.endswith("_unittest.cc")
    ]
    own = "platform/linux/" if linux else "platform/win/" if windows else None
    checked = [
        f
        for f in added
        if f.endswith(".mm") or not f.startswith("platform/") or (own and f.startswith(own))
    ]
    core_flags = next(v for _, _, v, target in built if target == "browser_core")
    jobs += [(f, "objcxx" if f.endswith(".mm") else "cxx", core_flags, "") for f in checked]
    total_jobs = len(jobs)
    scope = None
    if changed_file:
        with open(changed_file) as f:
            jobs, scope = select_jobs(jobs, core, f.read().splitlines(), added=checked)

    clang = clang_cl(src) if windows else os.path.abspath(os.path.join(src, CLANG, "bin/clang++"))

    def run(job):
        source, rule, variables, _ = job
        r = subprocess.run(
            command(clang, rule, variables, source, windows),
            cwd=out_dir,
            capture_output=True,
            text=True,
        )
        return source, r.returncode, r.stderr

    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        results = list(pool.map(run, jobs))
        again = [
            (source, rule, core_flags, "")
            for (source, code, err), (_, rule, _, target) in zip(results, jobs)
            if code and target not in ("", "browser_core") and missing_headers_only(err)
        ]
        retried = {source: (code, err) for source, code, err in pool.map(run, again)}

    failed, reflagged, unfound = [], [], []
    for source, code, err in results:
        if source in retried:
            first = err
            code, err = retried[source]
            if not code:
                reflagged.append("core/" + source)
                print(f"::group::core/{source}: its target's packed flags miss a header")
                print(first, end="")
                print("::endgroup::")
                print(
                    f"::warning file=core/{source}::Its target's flags in the pack find no header "
                    "it includes, and the core's flags do, so it's checked with those."
                )
        if err:
            print(f"::group::core/{source}{': failed' if code else ''}")
            print(err, end="")
            print("::endgroup::")
        if code:
            failed.append("core/" + source)
            if missing_headers_only(err):
                unfound.append("core/" + source)
            for path, line, col, message in errors(err):
                path = re.sub(r"^\.\./\.\./browser_core/", "core/", path)
                print(f"::error file={path},line={line},col={col}::{message}")

    if unfound and unfound == failed and linux and os.path.exists(os.path.join(out_dir, CORE_ONLY)):
        instead = (
            "The pack holds only the headers generated for the core's targets, and "
            + ", ".join(unfound)
            + " includes one it doesn't hold. So the core is compiled in a tree of this branch's own instead."
        )
        print(f"::notice::{instead}")
        summary("\n\n".join([*engine_lines, instead]))
        return FALL_BACK
    os_name = "Linux" if linux else "Windows" if windows else "the Mac"
    scope_note = f" of {total_jobs} ({scope})" if scope else ""
    lines = [*engine_lines, f"Checked {len(jobs)}{scope_note} core files for {os_name}; {len(failed)} failed."]
    if failed:
        lines.append("Failed: " + ", ".join(failed) + ".")
    if checked:
        lines.append("Added by this branch, checked with the core's flags: " + ", ".join(checked))
    if reflagged:
        lines.append(
            "Checked with the core's flags, as their targets' flags in the pack find no header they"
            " include, maybe for a dependency the branch adds (#3868): " + ", ".join(reflagged)
        )
    skipped = [f for f in added if f not in checked]
    if skipped:
        lines.append("Added in platform/, maybe another OS's, not checked: " + ", ".join(skipped))
    if gone:
        lines.append("In the engine's build, not in this branch: " + ", ".join(gone) + ".")
    summary("\n\n".join(lines))
    return 1 if failed else 0


# clang's path:line:col, or clang-cl's path(line,col).
ERROR = r"^(\S.*?)(?::(\d+):(\d+)|\((\d+),(\d+)\)): (?:fatal )?error: (.*)$"


def errors(err):
    return [
        (path.replace("\\", "/"), line or win_line, col or win_col, message)
        for path, line, col, win_line, win_col, message in re.findall(ERROR, err, re.M)
    ]


def missing_headers_only(err):
    found = [message for _, _, _, message in errors(err)]
    return bool(found) and all(re.fullmatch(r"'[^']+' file not found", e) for e in found)


def summary(text):
    print(text)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as s:
            s.write(text + "\n")


if __name__ == "__main__":
    args = sys.argv[1:]
    linux = windows = False
    changed_file = None
    core_only = False
    filtered = []
    i = 0
    while i < len(args):
        if args[i : i + 2] == ["--platform", "linux"]:
            linux = True
            i += 2
        elif args[i : i + 2] == ["--platform", "windows"]:
            windows = True
            i += 2
        elif args[i] == "--core-only":
            core_only = True
            i += 1
        elif args[i] == "--changed" and i + 1 < len(args):
            changed_file = args[i + 1]
            i += 2
        else:
            filtered.append(args[i])
            i += 1
    args = filtered
    if args == ["plain-sources"]:
        sys.exit(0 if plain_sources_only(sys.stdin.read()) else 1)
    if args[:1] == ["pack"] and not windows and (linux or not core_only) and len(args) in (
        (3,) if linux else (3, 4, 5)
    ):
        pack(*args[1:], linux=linux, core_only=core_only)
    elif args[:1] == ["check"] and len(args) in (3, 4):
        sys.exit(check(*args[1:], linux=linux, changed_file=changed_file, windows=windows))
    else:
        sys.exit(__doc__)
