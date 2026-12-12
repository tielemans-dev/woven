"""A timeout can only carry on when the remote cache made progress."""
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
        },
    }


def next_slice(previous="", **kwargs):
    return cache["continuation"](report(**kwargs), SHA, previous)


class Progress(unittest.TestCase):
    def test_shard_needs_remote_progress(self):
        cache["check_shard"](report())
        cache["check_shard"](report(hits=1, writes=0))
        for bad in (report(writes=0), report(errors=1), report(location="Local disk")):
            with self.assertRaises(SystemExit):
                cache["check_shard"](bad)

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
