#!/usr/bin/env python3
"""Measure how much omatodo writes to the terminal: after each key, and while idle.

    redraws.py [ARGS]

ARGS is a JSON list of arguments for omatodo (e.g. '["--db", "/tmp/e2e.db"]'). An idle window must
write 0 bytes: omatodo draws only when something changed. OMATODO_BIN picks the binary.
"""
import fcntl
import json
import os
import pty
import select
import struct
import sys
import termios
import time

args = json.loads(sys.argv[1] if len(sys.argv) > 1 else "[]")
pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.execv(os.environ.get("OMATODO_BIN", os.path.expanduser("~/.local/bin/omatodo")), ["omatodo"] + args)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 121, 0, 0))


def written(seconds):
    total, end = 0, time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], 0.05)
        if ready:
            total += len(os.read(fd, 65536))
    return total


print("start", written(1.5))
for keys, label in [(b"n", "holiday question: not now"), (b"F", "open F"), (b"b", "type b"), (b"\x1b", "esc"), (b"?", "open ?"), (b"\x1b", "esc")]:
    os.write(fd, keys)
    print(label, written(0.6))
idle = written(6)
print("idle 6s", idle)
os.write(fd, b"q")
time.sleep(0.5)
os.kill(pid, 9)
sys.exit(1 if idle else 0)
