"""Remote cache progress checks for object workers and build continuations."""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
import unittest

cache = runpy.run_path(str(Path(__file__).with_name("engine-cache.py")))
SHA = "a" * 40


def report(hits=0, writes=100, errors=0, location="s3, name: test"):
    return {
        "cache_location": location,
        "stats": {
            "cache_hits": {"counts": {"C/C++": hits}},
            "cache_writes": writes,
            "cache_write_errors": errors,
            "cache_read_errors": 0,
            "cache_timeouts": 0,
            "compile_fails": 0,
        },
    }


def next_slice(previous="", **kwargs):
    return cache["continuation"](report(**kwargs), SHA, previous)


class Progress(unittest.TestCase):
    def test_shard_needs_remote_progress(self):
        for status in (0, 124):
            cache["check_shard"](report(), status)
            cache["check_shard"](report(hits=1, writes=0), status)
            for bad in (report(writes=0), report(errors=1), report(location="Local disk")):
                with self.assertRaises(SystemExit):
                    cache["check_shard"](bad, status)

    def test_completed_shard_warns_on_isolated_cache_errors(self):
        mac = report(hits=6055, writes=3995, errors=1)
        mixed = report(hits=14314, writes=2000, errors=1)
        mixed["stats"]["cache_read_errors"] = 1
        for sample in (mac, mixed):
            with redirect_stdout(StringIO()) as output:
                cache["check_shard"](sample, 0)
            self.assertIn("::warning::", output.getvalue())
            with self.assertRaises(SystemExit):
                cache["check_shard"](sample, 124)
            self.assertIsNone(cache["continuation"](sample, SHA, ""))

    def test_shard_rejects_failures_even_with_many_hits(self):
        for field in ("cache_timeouts", "compile_fails"):
            bad = report(hits=6000, writes=4000)
            bad["stats"][field] = 1
            with self.assertRaises(SystemExit):
                cache["check_shard"](bad, 0)
        for bad in (report(hits=6000, writes=1999, errors=2), report(hits=6000, writes=0, errors=1),
                    report(writes=4000, errors=1, location="Local disk")):
            with self.assertRaises(SystemExit):
                cache["check_shard"](bad, 0)
        with self.assertRaises(SystemExit):
            cache["check_shard"](report(writes=4000), 1)

    def test_bounded(self):
        first = next_slice()
        self.assertEqual(first, f"{SHA}:1:100")
        second = next_slice(first, hits=90, writes=50)
        self.assertEqual(second, f"{SHA}:2:140")
        self.assertIsNone(next_slice(second, hits=140))

    def test_stalled(self):
        first = next_slice()
        self.assertIsNone(next_slice(first, hits=50, writes=50))
        self.assertIsNone(next_slice(first, writes=101))
        self.assertIsNone(next_slice(writes=0, hits=100))

    def test_unavailable(self):
        self.assertIsNone(next_slice(errors=1))
        self.assertIsNone(next_slice(location="Local disk: /tmp/s3"))

    def test_invalid_or_moved(self):
        for previous in ("abc", "x:1:0", "b" * 40 + ":1:1", SHA + ":0:0"):
            self.assertIsNone(next_slice(previous, hits=100))


if __name__ == "__main__":
    unittest.main()
