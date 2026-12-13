#!/usr/bin/env python3
"""Check actual GN compile flags before a hosted build and measure reusable work at timeout."""
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import time


def stats():
    return json.loads(subprocess.check_output(["sccache", "--show-stats", "--stats-format=json"]))


def counters(report):
    s = report["stats"]
    hits = sum(s["cache_hits"]["counts"].values())
    errors = s["cache_write_errors"] + s["cache_read_errors"] + s["cache_timeouts"]
    return hits, s["cache_writes"], errors


def probe(out, platform):
    os.chdir(out)
    if 'cc_wrapper="sccache"' not in Path("args.gn").read_text().splitlines():
        sys.exit("::error::The hosted build requested sccache but GN has no sccache wrapper.")
    win = platform == "windows"
    compiler = Path("../../third_party/llvm-build/Release+Asserts/bin") / ("clang-cl" if win else "clang++")
    # Keep the actual PGO, ThinLTO, module and allocator flags. Don't depend on generated headers.
    ninja = Path("obj/browser_core/browser_core.ninja").read_text()
    flags = []
    for key in ("cflags", "cflags_cc"):
        value = re.search(rf"^{key} = (.*)$", ninja, re.M)
        if not value:
            sys.exit(f"::error::No {key} for browser_core")
        flags.extend(shlex.split(re.sub(r"\$([$: ])", r"\1", value[1])))
    subprocess.run(["sccache", "--zero-stats"], check=True, stdout=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory(dir=".") as scratch:
        src = Path(scratch).resolve().relative_to(Path.cwd()) / "probe.cc"
        src.write_text("int woven_cache_probe(int x) { return x + 1; }\n")
        obj = src.with_suffix(".obj" if win else ".o")
        args = ["/c", str(src), "/Fo" + str(obj)] if win else ["-c", str(src), "-o", str(obj)]
        # A cache write can finish after the compiler returns.
        for delay in (0, 0.25, 1, 2):
            time.sleep(delay)
            subprocess.run(["sccache", compiler, *flags, *args], check=True)
            obj.unlink()
            if counters(stats())[0]:
                break
    report = stats()
    hits, writes, errors = counters(report)
    print(f"Compiler probe: {hits} cache hits, {writes} writes, {errors} errors.")
    if not hits or errors or (os.getenv("SCCACHE_BUCKET") and not report["cache_location"].lower().startswith("s3,")):
        sys.exit("::error::No working remote compiler cache. Check the GN flags and sccache backend.")
    # Exclude the probe calls from the build's progress.
    subprocess.run(["sccache", "--zero-stats"], check=True, stdout=subprocess.DEVNULL)


def check_shard(report, status):
    s = report["stats"]
    hits, writes, errors = counters(report)
    print(f"Shard cache: {hits} hits, {writes} writes, {errors} errors.")
    if status not in (0, 124) or s["compile_fails"]:
        sys.exit("::error::Object compilation failed.")
    if hits + writes == 0 or not report["cache_location"].lower().startswith("s3,"):
        sys.exit("::error::No reliable shared cache progress on this worker.")
    if errors:
        # A completed shard compiled through any read misses. The final build will
        # recreate missing objects. Keep timeouts and incomplete shards strict.
        if status != 0 or s["cache_timeouts"] or errors * 1000 > writes:
            sys.exit("::error::Unreliable shared cache on this worker.")
        print(f"::warning::Completed shard had {s['cache_read_errors']} cache read errors and "
              f"{s['cache_write_errors']} write errors. The final build recompiles missing objects.")


def continuation(report, sha, previous):
    hits, writes, errors = counters(report)
    print(f"Build cache: {hits} hits, {writes} writes, {errors} errors.")
    if not writes or errors or not report["cache_location"].lower().startswith("s3,"):
        return
    attempt = 1
    if previous:
        match = re.fullmatch(r"([0-9a-f]{40}):([12]):([0-9]+)", previous)
        if not match or match[1] != sha or match[2] == "2" or not hits or hits + writes <= int(match[3]):
            return
        attempt += 1
    return f"{sha}:{attempt}:{hits + writes}"


if __name__ == "__main__":
    if sys.argv[1] == "probe":
        probe(*sys.argv[2:])
    elif sys.argv[1] == "shard":
        check_shard(stats(), int(sys.argv[2]))
    elif sys.argv[1] == "progress":
        resume = continuation(stats(), os.environ["GITHUB_SHA"], os.getenv("RESUME"))
        if resume:
            with open(os.environ["GITHUB_OUTPUT"], "a") as out:
                print(f"resume={resume}", file=out)
    else:
        sys.exit("expected probe, shard or progress")
