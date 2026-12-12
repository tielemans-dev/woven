#!/usr/bin/env python3
"""Reads each run's seconds on Linux off the nightly's check job logs, for runs-linux.tsv.

    gh api --allow-escape-sequences repos/<repo>/actions/jobs/<id>/logs > job.log
    python3 -I tools/linux-run-times.py job.log... > .github/scripts/runs-linux.tsv

A job's Runs step prints one `| run | passed in N s |` line (or `failed (1): ...`, or `skip: ...`)
as each run ends, so a run's seconds are the time since the line before it, or since the step began,
which counts the app's launch and teardown as well as the "N s" the run says. Pass the logs of the
xvfb and wayland shards (the mutter and ime jobs aren't dealt). Each line of the output is
`session<TAB>run<TAB>seconds`: the median over the logs where the run passed or skipped, or, for a
run that failed in all of them, the median of its failures' times, which run short.
"""
import re
import statistics
import sys
from datetime import datetime

STAMP = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\.(\d+)Z ")
RESULT = re.compile(r"^\| ([a-z0-9-]+) \| (passed|failed|skip)")
SESSION = re.compile(r"^\s+SESSION: (\S+)$")


def seconds(line):
    m = STAMP.match(line)
    if not m:
        return None
    return datetime.fromisoformat(m.group(1)).timestamp() + float("0." + m.group(2))


def read(path):
    """The job's session and, for each run it ended, (seconds, passed)."""
    session = None
    began = None
    last = None
    times = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            at = seconds(line)
            body = STAMP.sub("", line.rstrip("\n"))
            m = SESSION.match(body)
            if m and session is None:
                session = m.group(1)
            if body.startswith("##[group]Run out=$RUNNER_TEMP/check") and began is None:
                began = last = at
            if began is None or at is None:
                continue
            m = RESULT.match(body)
            if m:
                times[m.group(1)] = (round(at - last), m.group(2) != "failed")
                last = at
    return session, times


def main(paths):
    seen = {}
    used = 0
    for path in paths:
        session, times = read(path)
        if session not in ("xvfb", "wayland"):
            print(f"{path}: not an xvfb or wayland shard's log, skipped", file=sys.stderr)
            continue
        used += 1
        for run, (secs, passed) in times.items():
            seen.setdefault((session, run), []).append((secs, passed))
    print("# Each run's seconds on a hosted Linux runner (nightly.yml), by which linux-legs.sh deals them across")
    print(f"# a session's jobs. Made by tools/linux-run-times.py from {used} job logs; a run not here counts as 60 s.")
    print("# session\trun\tseconds")
    for (session, run), got in sorted(seen.items()):
        passes = [s for s, ok in got if ok]
        print(f"{session}\t{run}\t{round(statistics.median(passes or [s for s, _ in got]))}")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main(sys.argv[1:])
