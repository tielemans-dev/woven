#!/usr/bin/env python3
# Writes the made-up Zen profile's zen-sessions.jsonlz4 from sessions.json, framed as Firefox's
# IOUtils writes it: "mozLz40\0", the JSON's length as a little-endian u32, then one LZ4 block.
# Run with python3 -I from anywhere; zen_tests.rs checks the frame still reads as sessions.json.

import json
import pathlib

HERE = pathlib.Path(__file__).resolve().parent
PROFILE = HERE / "Library/Application Support/zen/Profiles/made-up.Default (release)"


def length(out, n):
    if n >= 15:
        n -= 15
        while n >= 255:
            out.append(255)
            n -= 255
        out.append(n)


def sequence(out, literals, offset=None, size=None):
    extra = None if size is None else size - 4
    out.append(min(len(literals), 15) << 4 | (0 if extra is None else min(extra, 15)))
    length(out, len(literals))
    out += literals
    if extra is not None:
        out += offset.to_bytes(2, "little")
        length(out, extra)


def block(data):
    out, last, anchor, at = bytearray(), {}, 0, 0
    while at < len(data) - 12:
        key = data[at:at + 4]
        before, last[key] = last.get(key), at
        if before is None or at - before > 65535:
            at += 1
            continue
        size = 4
        while at + size < len(data) - 5 and data[before + size] == data[at + size]:
            size += 1
        sequence(out, data[anchor:at], at - before, size)
        at = anchor = at + size
    sequence(out, data[anchor:])
    return bytes(out)


data = json.dumps(json.loads((HERE / "sessions.json").read_text()), ensure_ascii=False,
                  separators=(",", ":")).encode()
(PROFILE / "zen-sessions.jsonlz4").write_bytes(
    b"mozLz40\0" + len(data).to_bytes(4, "little") + block(data))
