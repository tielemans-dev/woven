import io
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import core_syntax


def write(path, text=""):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


class MacPack(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = os.path.realpath(scratch.name)
        self.home = os.path.join(self.scratch, "Users", "alice")
        self.checkout = os.path.join(self.home, "Projects", "woven")
        self.src = os.path.join(self.checkout, "engine", ".deps", "src")
        env = {"HOME": self.home, "USER": "alice", "LOGNAME": "alice"}
        patcher = mock.patch.dict(os.environ, env)
        patcher.start()
        self.addCleanup(patcher.stop)

        src = self.src
        write(os.path.join(self.checkout, "core", "browser_core.cc"), "int core;\n")
        write(os.path.join(src, "base", "base.h"), "#pragma once\n")
        os.symlink(os.path.join(self.checkout, "core"), os.path.join(src, "browser_core"))
        os.symlink(os.path.join(src, "base", "base.h"), os.path.join(src, "base", "linked.h"))
        climb = "../" * len(os.path.join(src, "base").strip("/").split("/"))
        os.symlink(climb + os.path.join(src, "base", "base.h").lstrip("/"), os.path.join(src, "base", "back.h"))
        write(os.path.join(self.home, "secret.h"), "secret\n")
        os.symlink(os.path.join(self.home, "secret.h"), os.path.join(src, "base", "escape.h"))
        write(os.path.join(src, core_syntax.FLAG_FILES[0]))
        write(os.path.join(src, core_syntax.CLANG, "bin", "clang"))

    def build(self, out):
        src, at = self.src, os.path.join(self.src, out)
        write(
            os.path.join(at, "obj", "browser_core", "browser_core.ninja"),
            f"cflags = -isysroot ../../../sdk -fdebug-prefix-map={src}=. -I{src}/out\n"
            "build obj/browser_core/browser_core.o: cxx ../../browser_core/browser_core.cc\n",
        )
        write(os.path.join(at, "args.gn"), f'pgo_data_path = "{src}/chrome/build/pgo.profdata"\n')
        write(os.path.join(at, "gen", "made.h"), f"// from {src}/browser_core/x.mojom\n")
        write(os.path.join(at, "gen", "plain.h"), "#pragma once\n")

    def pack(self, *out, **kw):
        archive = os.path.join(self.scratch, "core-syntax.tar.zst")
        with mock.patch("sys.stdout", io.StringIO()):
            core_syntax.pack(self.src, archive, *out, **kw)
        tar = subprocess.run(["zstd", "-dc", archive], capture_output=True, check=True).stdout
        with tarfile.open(fileobj=io.BytesIO(tar)) as t:
            for m in t.getmembers():
                self.assertEqual((m.uid, m.gid, m.uname, m.gname), (0, 0, "", ""), m.name)
            return {
                m.name: (m.linkname, t.extractfile(m).read() if m.isfile() else b"")
                for m in t.getmembers()
            }

    def assert_anonymous(self, packed):
        for name, (link, data) in packed.items():
            for machine in [self.home, "/Users/alice", "/alice/", self.checkout]:
                self.assertNotIn(machine, name + link)
                self.assertNotIn(machine.encode(), data, name)

    def test_names_no_mac_home_account_or_checkout(self):
        self.build("out/Release")
        packed = self.pack()
        self.assert_anonymous(packed)
        ninja = packed["src/out/Release/obj/browser_core/browser_core.ninja"][1]
        self.assertIn(b"-fdebug-prefix-map=../..=. -I../../out", ninja)
        self.assertEqual(packed["src/base/linked.h"], ("", b"#pragma once\n"))
        self.assertEqual(packed["src/base/back.h"], ("", b"#pragma once\n"))
        self.assertNotIn("src/base/escape.h", packed)
        self.assertIn("src/out/Release/core-files.txt", packed)

    def test_packs_the_build_out_dir_as_release(self):
        self.build("out/Other")
        packed = self.pack("out/Other")
        self.assert_anonymous(packed)
        self.assertIn("src/out/Release/obj/browser_core/browser_core.ninja", packed)
        self.assertIn("src/out/Release/gen/made.h", packed)
        self.assertFalse([n for n in packed if n.startswith("src/out/Other")])

    def test_stops_on_a_home_path_it_cannot_rewrite(self):
        self.build("out/Release")
        write(
            os.path.join(self.src, "out", "Release", "gen", "leak.h"),
            f"// {os.path.join(self.home, 'elsewhere')}\n",
        )
        with self.assertRaises(SystemExit) as stopped:
            self.pack()
        self.assertIn("name the build machine's home", str(stopped.exception))
        self.assertFalse(os.path.exists(os.path.join(self.scratch, "core-syntax.tar.zst")))


    def test_a_core_only_linux_pack_says_so(self):
        self.build("out/Default")
        marker = "src/out/Default/" + core_syntax.CORE_ONLY
        self.assertNotIn(marker, self.pack(linux=True))
        packed = self.pack(linux=True, core_only=True)
        self.assert_anonymous(packed)
        self.assertIn(marker, packed)
        self.assertIn("src/out/Default/gen/made.h", packed)


class SelectJobs(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.core = os.path.join(scratch.name, "core")
        write(os.path.join(self.core, "browser_core.cc"), '#include "tab.h"\n')
        write(os.path.join(self.core, "tab.h"), '#include "base.h"\n')
        write(os.path.join(self.core, "base.h"), "#pragma once\n")
        write(os.path.join(self.core, "tab.cc"), '#include "browser_core/tab.h"\n')
        write(os.path.join(self.core, "other.cc"), "int other;\n")
        self.jobs = [
            ("browser_core.cc", "cxx", {}, "browser_core"),
            ("tab.cc", "cxx", {}, "browser_core"),
            ("other.cc", "cxx", {}, "browser_core"),
        ]

    def test_single_cc_checks_only_that_file(self):
        selected, _ = core_syntax.select_jobs(self.jobs, self.core, ["core/other.cc"])
        self.assertEqual([j[0] for j in selected], ["other.cc"])

    def test_header_change_follows_transitive_includes(self):
        selected, _ = core_syntax.select_jobs(self.jobs, self.core, ["core/base.h"])
        self.assertEqual([j[0] for j in selected], ["browser_core.cc", "tab.cc"])

    def test_engine_or_public_header_checks_all(self):
        selected, _ = core_syntax.select_jobs(self.jobs, self.core, ["engine/series"])
        self.assertEqual(len(selected), len(self.jobs))
        selected, _ = core_syntax.select_jobs(self.jobs, self.core, ["core/public/browser_core.h"])
        self.assertEqual(len(selected), len(self.jobs))

    def test_non_core_change_runs_smoke_file(self):
        selected, _ = core_syntax.select_jobs(self.jobs, self.core, [".github/workflows/pr.yml"])
        self.assertEqual([j[0] for j in selected], ["browser_core.cc"])


class WindowsCheck(unittest.TestCase):
    """check --platform windows against a pack shaped as the cross build's, with a clang-cl that
    logs what it's asked and fails on broken.cc as clang-cl reports an error."""

    NINJA = (
        r'defines = -DWIN32 -DCR_CLANG_REVISION=\"llvmorg-24,win\" -DURL=\"https$://x/\"' "\n"
        "include_dirs = -I../.. -Igen\n"
        "cflags = -fprofile-use=../../chrome/build/x.profdata /W4 /clang$:-O2 "
        "-fcolor-diagnostics -fcrash-diagnostics-dir=../clang-crashreports\n"
        "cflags_cc = /std$:c++23preview /GR-\n"
        "build obj/browser_core/browser_core/a.obj: cxx ../../browser_core/browser_core.cc\n"
        "build obj/browser_core/browser_core/k.obj: cxx ../../browser_core/platform/win/keyboard.cc\n"
        "build obj/browser_core/browser_core/b.obj: cxx ../../browser_core/platform/win/broken.cc\n"
    )

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.pack = os.path.join(scratch.name, "pack")
        self.checkout = os.path.join(scratch.name, "checkout")
        out = os.path.join(self.pack, "src", "out", "Default")
        write(os.path.join(out, "obj", "browser_core", "browser_core.ninja"), self.NINJA)
        write(os.path.join(out, "obj", "browser_core", "browser_core_unittests.ninja"), "")
        write(
            os.path.join(out, core_syntax.CORE_FILES),
            "browser_core.cc\nplatform/win/keyboard.cc\nplatform/win/broken.cc\n",
        )
        for name in [
            "browser_core.cc",
            "platform/win/keyboard.cc",
            "platform/win/broken.cc",
            "platform/win/added.cc",
            "platform/mac/added.mm",
            "platform/linux/added.cc",
            "added_unittest.cc",
        ]:
            write(os.path.join(self.checkout, "core", name), "int x;\n")
        self.log = os.path.join(scratch.name, "clang.log")
        clang = os.path.join(self.pack, "src", core_syntax.CLANG, "bin", "clang-cl.exe")
        write(
            clang,
            "#!/bin/sh\n"
            f'printf "%s\\n" "$*" >> "{self.log}"\n'
            'case "$*" in *broken.cc*)\n'
            "  printf '%s\\n' '..\\..\\browser_core\\platform\\win\\broken.cc(3,7): error: expected \";\"' >&2\n"
            "  exit 1 ;;\n"
            "esac\n",
        )
        os.chmod(clang, 0o755)
        patcher = mock.patch.dict(os.environ, {"INCLUDE": "C:\\sdk\\include"})
        patcher.start()
        self.addCleanup(patcher.stop)
        os.environ.pop("GITHUB_STEP_SUMMARY", None)

    def check(self):
        with mock.patch("sys.stdout", io.StringIO()) as out:
            status = core_syntax.check(self.pack, self.checkout, windows=True)
        with open(self.log) as f:
            return status, out.getvalue(), f.read().splitlines()

    def test_checks_win_and_shared_files_with_clang_cl(self):
        status, out, calls = self.check()
        self.assertEqual(status, 1)
        compiled = sorted(c.split()[-1] for c in calls)
        self.assertEqual(
            compiled,
            [
                "../../browser_core/browser_core.cc",
                "../../browser_core/platform/win/added.cc",
                "../../browser_core/platform/win/broken.cc",
                "../../browser_core/platform/win/keyboard.cc",
            ],
        )
        self.assertIn("Checked 4 core files for Windows; 1 failed.", out)
        self.assertIn("Added in platform/, maybe another OS's, not checked: platform/linux/added.cc", out)
        self.assertNotIn("added.mm", " ".join(calls))
        self.assertTrue(os.path.isdir(os.path.join(self.pack, "src", "browser_core")))
        self.assertFalse(os.path.islink(os.path.join(self.pack, "src", "browser_core")))

    def test_rewrites_flags_for_clang_cl(self):
        _, _, calls = self.check()
        args = next(c for c in calls if c.endswith("keyboard.cc")).split()
        self.assertEqual(args[-2:], ["/Zs", "../../browser_core/platform/win/keyboard.cc"])
        self.assertIn("-fno-color-diagnostics", args)
        self.assertIn("/clang:-O2", args)
        self.assertIn("/std:c++23preview", args)
        self.assertIn('-DCR_CLANG_REVISION="llvmorg-24,win"', args)
        self.assertIn('-DURL="https://x/"', args)
        self.assertFalse([a for a in args if a.startswith(("-fprofile-use", "-fcrash-diag"))])

    def test_reports_clang_cl_errors_on_the_core_file(self):
        _, out, _ = self.check()
        self.assertIn(
            '::error file=core/platform/win/broken.cc,line=3,col=7::expected ";"', out
        )
        self.assertIn("Failed: core/platform/win/broken.cc.", out)

    def test_needs_the_developer_environment(self):
        del os.environ["INCLUDE"]
        with self.assertRaises(SystemExit) as stopped:
            core_syntax.check(self.pack, self.checkout, windows=True)
        self.assertIn("INCLUDE", str(stopped.exception))


class LinuxCheck(unittest.TestCase):
    """check --platform linux, with a clang++ that can't find a generated header for gen.cc."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.pack = os.path.join(scratch.name, "pack")
        self.checkout = os.path.join(scratch.name, "checkout")
        self.out = os.path.join(self.pack, "src", "out", "Default")
        write(
            os.path.join(self.out, "obj", "browser_core", "browser_core.ninja"),
            "include_dirs = -I../.. -Igen\n"
            "build obj/browser_core/browser_core/a.o: cxx ../../browser_core/browser_core.cc\n"
            "build obj/browser_core/browser_core/g.o: cxx ../../browser_core/gen.cc\n",
        )
        write(os.path.join(self.out, "obj", "browser_core", "browser_core_unittests.ninja"), "")
        write(os.path.join(self.out, core_syntax.CORE_FILES), "browser_core.cc\ngen.cc\n")
        for name in ["browser_core.cc", "gen.cc"]:
            write(os.path.join(self.checkout, "core", name), "int x;\n")
        clang = os.path.join(self.pack, "src", core_syntax.CLANG, "bin", "clang++")
        write(
            clang,
            "#!/bin/sh\n"
            'case "$*" in *gen.cc*)\n'
            "  echo \"../../browser_core/gen.cc:1:10: fatal error: 'components/x/x.mojom.h' file not found\" >&2\n"
            "  exit 1 ;;\n"
            "esac\n",
        )
        os.chmod(clang, 0o755)
        os.environ.pop("GITHUB_STEP_SUMMARY", None)

    def check(self):
        with mock.patch("sys.stdout", io.StringIO()) as out:
            status = core_syntax.check(self.pack, self.checkout, linux=True)
        return status, out.getvalue()

    def test_an_engine_pack_reports_a_missing_header(self):
        status, out = self.check()
        self.assertEqual(status, 1)
        self.assertIn("Failed: core/gen.cc.", out)

    def test_a_core_only_pack_falls_back_on_a_missing_header(self):
        write(os.path.join(self.out, core_syntax.CORE_ONLY), "core only\n")
        status, out = self.check()
        self.assertEqual(status, core_syntax.FALL_BACK)
        self.assertIn("core/gen.cc includes one it doesn't hold", out)


class Errors(unittest.TestCase):
    def test_reads_clang_and_clang_cl_diagnostics(self):
        err = (
            "../../browser_core/a.cc:3:7: error: expected ';'\n"
            "..\\..\\browser_core\\platform\\win\\b.cc(12,5): fatal error: 'x.h' file not found\n"
            "../../browser_core/c.cc(1,1): warning: unused\n"
            "C:\\Program Files (x86)\\Windows Kits\\um\\winbase.h(9413,11): error: unknown type\n"
        )
        self.assertEqual(
            core_syntax.errors(err),
            [
                ("../../browser_core/a.cc", "3", "7", "expected ';'"),
                ("../../browser_core/platform/win/b.cc", "12", "5", "'x.h' file not found"),
                ("C:/Program Files (x86)/Windows Kits/um/winbase.h", "9413", "11", "unknown type"),
            ],
        )

    def test_missing_headers_only_reads_clang_cl(self):
        self.assertTrue(
            core_syntax.missing_headers_only("x.cc(1,10): fatal error: 'gen/y.h' file not found\n")
        )
        self.assertFalse(core_syntax.missing_headers_only("x.cc(1,10): error: expected ';'\n"))


class PlainSources(unittest.TestCase):
    HEAD = "diff --git a/core/BUILD.gn b/core/BUILD.gn\nindex 1..2 100644\n--- a/core/BUILD.gn\n+++ b/core/BUILD.gn\n@@ -1 +1 @@\n"

    def plain(self, *lines):
        return core_syntax.plain_sources_only(self.HEAD + "\n".join(lines) + "\n")

    def test_added_and_removed_sources_are_plain(self):
        self.assertTrue(self.plain('+    "new_thing.cc",', '+    "new_thing.h",', '-    "old.cc",'))
        self.assertTrue(self.plain('+    "platform/linux/x_unittest.cc",', '+    "a/b-c.h"'))

    def test_anything_else_is_not(self):
        for line in [
            '+    "//base",',
            '+    ":dep",',
            '+    "-Wno-foo",',
            '+  defines = [ "X" ]',
            '+    # a comment',
            '+    "x.mojom",',
            '+    "x.cc", "y.cc",',
            '+    "x.cc" ]',
        ]:
            self.assertFalse(self.plain('+    "ok.cc",', line), line)

    def test_a_new_or_deleted_file_is_not_plain(self):
        self.assertFalse(core_syntax.plain_sources_only('new file mode 100644\n+    "x.cc",\n'))
        self.assertFalse(core_syntax.plain_sources_only(""))


if __name__ == "__main__":
    unittest.main()
