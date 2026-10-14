#!/usr/bin/env python3
"""Drive the real omatodo binary in a pseudo-terminal and check what it shows.

    drive.py STEPS [ENV] [ARGS]

STEPS  JSON list of [keys, seconds, expected text]: the keys are typed, then the screen is read for up
       to that many seconds; with expected text, the step passes when the text is on screen.
ENV    JSON object added to the environment (e.g. {"XDG_CONFIG_HOME": "/tmp/cfg"}).
ARGS   JSON list of arguments for omatodo (e.g. ["--db", "/tmp/e2e.db"]).

Example (a fresh database opens on the holiday question, so answer it first):

    drive.py '[["n", 1.5, "Inbox"], ["2", 1, "Today"], ["?", 1, "KEYS"]]' \\
        '{"XDG_CONFIG_HOME": "/tmp/e2e-cfg"}' '["--db", "/tmp/e2e.db"]'

Notes:
- After each step the window is resized and back, which makes ratatui redraw everything, so the
  check sees the whole screen and not only the cells that changed.
- Send Esc as a step of its own: Esc and a key in one write read as Alt+key.
- Escape codes become spaces, so highlighted letters split a word ("b a nk"); expect plain runs.
- OMATODO_BIN picks the binary (default ~/.local/bin/omatodo); OMATODO_COLS / OMATODO_ROWS the size
  (default 110x32). A step that fails prints the screen.
"""
import fcntl
import json
import os
import pty
import re
import select
import struct
import sys
import termios
import time

steps = json.loads(sys.argv[1])
env = dict(os.environ, **json.loads(sys.argv[2] if len(sys.argv) > 2 else "{}"))
args = json.loads(sys.argv[3] if len(sys.argv) > 3 else "[]")
cols = int(os.environ.get("OMATODO_COLS", 110))
rows = int(os.environ.get("OMATODO_ROWS", 32))

pid, fd = pty.fork()
if pid == 0:
    env["TERM"] = "xterm-256color"
    os.execve(os.environ.get("OMATODO_BIN", os.path.expanduser("~/.local/bin/omatodo")), ["omatodo"] + args, env)


def resize(width):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, width, 0, 0))
    os.kill(pid, 28)  # SIGWINCH


buf = b""


def pump(seconds):
    global buf
    end = time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], 0.05)
        if ready:
            try:
                buf += os.read(fd, 65536)
            except OSError:
                return


def text():
    plain = re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07|\x1b[()][0-9A-Za-z]", b" ", buf)
    return re.sub(r"\s+", " ", plain.decode(errors="replace"))


fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
pump(1.5)
failed = 0
for keys, wait, expect in steps:
    buf = b""
    os.write(fd, keys.encode())
    deadline = time.time() + wait
    while time.time() < deadline:
        pump(0.3)
        if expect and expect in text():
            break
    resize(cols + 1)
    pump(0.4)
    buf = b""
    resize(cols)
    pump(0.6)
    found = (expect in text()) if expect else None
    print(f"{keys!r:42} expect {expect!r:34} -> {found}", flush=True)
    if found is False:
        failed += 1
        print("   SCREEN:", text()[:900], flush=True)
os.write(fd, b"q")
start = time.time()
while time.time() - start < 5:
    pump(0.2)
    done, _ = os.waitpid(pid, os.WNOHANG)
    if done:
        break
else:
    os.kill(pid, 9)
sys.exit(1 if failed else 0)
