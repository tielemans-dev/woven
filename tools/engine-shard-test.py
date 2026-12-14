"""Test shard selection and an actual two-worker build with a separate final tree."""
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
partition = runpy.run_path(str(TOOLS / "engine-shard.py"))["partition"]
DESKTOP = "obj/chrome/browser/ui/webui/util/impl/webui_util_desktop.o"


class Objects(unittest.TestCase):
    def test_exact_cover(self):
        objects = [f"obj/chrome/{i}.{ext}" for i in range(500) for ext in ("o", "obj")]
        inputs = objects * 2 + ["chrome", "obj/a.a", "../../source.o", "obj/../bad.o", "gen/a.h", "-j.o"]
        for count in (8, 10):
            shards = [partition(inputs, i, count) for i in range(count)]
            self.assertCountEqual(sum(shards, []), objects)
            for i, shard in enumerate(shards):
                self.assertTrue(shard)
                self.assertEqual(shard, partition(reversed(inputs), i, count))

    def test_code_cache_consumers_wait_for_final_build(self):
        deferred = [DESKTOP, "obj/ui/webui/resources/code_cache_resources/webui_code_cache_resources_map.o",
                    "obj/chrome/browser/resources/webui_toolbar/code_cache_resources/webui_toolbar_code_cache_resources_map.obj"]
        compile_now = ["obj/tools/code_cache_generator/code_cache_generator/code_cache_generator.o",
                       "obj/ui/webui/resources/resources/webui_resources_map.o",
                       "obj/chrome/browser/ui/webui/util/impl/webui_util_desktop.obj"]
        for count in (8, 10):
            shards = [partition(compile_now + deferred, i, count) for i in range(count)]
            self.assertCountEqual(sum(shards, []), compile_now)

    def test_bad_shard(self):
        for index, count in ((-1, 2), (1, 1), (0, 0), (0, 17)):
            with self.assertRaises(ValueError):
                partition(["obj/test.o"], index, count)

    def test_work_and_link(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        env = dict(os.environ, ENGINE_SISO="0", ENGINE_SHARD="")
        env.pop("GITHUB_STEP_SUMMARY", None)
        # An optional local smoke test can also prove real compiler cache reuse.
        cache = os.getenv("TEST_SHARD_CACHE") == "1"
        if cache:
            env = {k: v for k, v in env.items() if not k.startswith("SCCACHE_")}
            env.update(SCCACHE_DIR=str(root / "cache"), SCCACHE_SERVER_UDS=str(root / "server"))
            subprocess.run(["sccache", "--start-server"], env=env, check=True)
            self.addCleanup(subprocess.run, ["sccache", "--stop-server"], env=env,
                            check=True, stdout=subprocess.DEVNULL)
        sources = [f"f{i}" for i in range(8)]
        targets = [f"obj/{name}.o" for name in sources]
        targets[-2:] = [DESKTOP, "obj/code_cache_resources/f7.o"]
        template = root / "template"
        template.mkdir()
        for name in sources:
            (template / f"{name}.cc").write_text(f"int {name}() {{ return 1; }}\n")
        (template / "main.cc").write_text("".join(f"int {name}();\n" for name in sources)
                                         + "int main() { return " + "+".join(f"{n}()" for n in sources)
                                         + " == 9 ? 0 : 1; }\n")
        graph = ["rule cc", "  command = " + ("sccache " if cache else "") + "c++ -c $in -o $out",
                 "rule link", "  command = c++ $in -o $out",
                 "build obj/main.o: cc main.cc", "build unrelated: cc missing.cc"]
        graph += ["rule generate", "  command = touch $out", "build cache.h: generate"]
        graph += [f"build {target}: cc {name}.cc" + (" || cache.h" if target in targets[-2:] else "")
                  for name, target in zip(sources, targets)]
        graph += ["build chrome: link obj/main.o " + " ".join(targets)]
        (template / "build.ninja").write_text("\n".join(graph) + "\n")
        cmd = ["bash", "-ec", '. "$1"; engine_build "$2" 2 chrome', "_", TOOLS.parent / "engine/tree.sh"]
        for i in range(2):
            out = shutil.copytree(template, root / str(i))
            subprocess.run([*cmd, out], env=dict(env, ENGINE_SHARD=f"{i}/2"), check=True)
            self.assertFalse((out / "chrome").exists())
            self.assertFalse((out / "cache.h").exists())
            self.assertCountEqual([str(p.relative_to(out)) for p in out.glob("obj/**/*.o")],
                                  partition(targets + ["obj/main.o"], i, 2))
        final = shutil.copytree(template, root / "final")
        (final / "f0.cc").write_text("int f0() { return 2; }\n")
        if cache:
            subprocess.run(["sccache", "--zero-stats"], env=env, check=True, stdout=subprocess.DEVNULL)
        subprocess.run([*cmd, final], env=env, check=True)
        self.assertTrue((final / "cache.h").exists())
        subprocess.run([final / "chrome"], check=True)
        if cache:
            report = json.loads(subprocess.check_output(
                ["sccache", "--show-stats", "--stats-format=json"], env=env))
            # The changed source and both deferred objects need real compiles.
            self.assertEqual(sum(report["stats"]["cache_hits"]["counts"].values()), 6)


if __name__ == "__main__":
    unittest.main()
