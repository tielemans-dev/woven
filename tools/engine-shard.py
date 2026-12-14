"""Choose independent object targets from the transitive inputs of the requested binaries."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys


def partition(inputs, index, count):
    if not 0 <= index < count <= 16:
        raise ValueError("invalid engine shard")
    # Only GN object outputs. Inputs also include sources, SDK files, generators,
    # archives and host binaries. Let the builder follow all prerequisites itself.
    # WebUI code-cache maps and their desktop consumer both pull in the code
    # cache generator and most of Blink. Leave them to the final build. Windows
    # cross-builds (.obj) don't generate a WebUI cache for the desktop consumer.
    # Hash paths independently so a graph difference can't shift other assignments.
    objects = {p for p in inputs if re.fullmatch(r"obj/[\w./+-]+\.(?:o|obj)", p)
               and ".." not in p.split("/") and "/code_cache_resources/" not in p
               and p != "obj/chrome/browser/ui/webui/util/impl/webui_util_desktop.o"}
    return sorted(p for p in objects if int(hashlib.sha256(p.encode()).hexdigest(), 16) % count == index)


def build(out, shard, targets, builder):
    index, count = map(int, shard.split("/"))
    inputs = subprocess.check_output(["ninja", "-C", out, "-t", "inputs", *targets], text=True)
    objects = partition(inputs.splitlines(), index, count)
    if not objects:
        sys.exit("No object targets for this engine shard")
    message = f"Shard {index + 1} of {count}: {len(objects)} object targets for {' '.join(targets)}"
    print(message, flush=True)
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
            print(message, file=summary)
    # Stay below macOS's argument limit even with long Blink paths.
    for start in range(0, len(objects), 2000):
        subprocess.run([*builder, *objects[start:start + 2000]], check=True)


if __name__ == "__main__":
    separator = sys.argv.index("--")
    build(sys.argv[1], sys.argv[2], sys.argv[3:separator], sys.argv[separator + 1:])
