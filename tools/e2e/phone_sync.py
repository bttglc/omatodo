#!/usr/bin/env python3
"""The phone and the computer syncing through one folder, end to end, on this Mac.

    phone_sync.py

This script plays the sync tool: it copies each device's own folder between a folder on the Mac
(used by the terminal omatodo, run with its own database) and the emulator's /sdcard/Sync/e2e, with
adb, late and out of order. The phone's side runs the real core over the real folder grant
(`ScriptedPhone` in the app's instrumented tests). Needs the emulator running
(`tools/android/emulator.sh`) and the app's debug and test APKs (built here).

Checks: the phone joins what the computer started; an add on each side reaches the other; a file
that arrives before the one it follows waits for it; a phone killed during a round loses nothing
and sends nothing twice; both end with the same list; a reminder set on the computer is the
phone's next alarm and rings then; the computer's palettes reach the phone, chosen exactly; a
project and a checklist made on the phone reach the computer.
"""
import datetime
import json
import os
import shlex
import shutil
import sqlite3
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ENV = os.path.join(ROOT, "tools", "android", "env.sh")
PHONE_DIR = "/sdcard/Sync/e2e"
PASS = "e2e-test-passphrase"
failed = []


def sh(command, check=True, quiet=False):
    """Runs `command` in bash with the Android tools on PATH; returns its output."""
    out = subprocess.run(["bash", "-c", f". {ENV} && {command}"], capture_output=True, text=True)
    if check and out.returncode != 0:
        print(out.stdout[-2000:], out.stderr[-2000:])
        raise SystemExit(f"failed: {command}")
    if not quiet and out.stdout.strip():
        print(out.stdout.strip()[-600:])
    return out.stdout


def check(label, condition):
    print(f"{'ok' if condition else 'FAILED'}: {label}", flush=True)
    if not condition:
        failed.append(label)


def phone(step, cls="ScriptedPhone", **extra):
    """Runs one scripted step (`ScriptedPhone` by default) on the emulator; True when it passed."""
    # The phone's own shell reads the command again: every value is quoted for it.
    args = " ".join(f"-e {k} {shlex.quote(v)}" for k, v in {"e2e": "1", **extra}.items())
    remote = (f"am instrument -w {args} -e class io.github.bttglc.omatodo.{cls}#{step} "
              "io.github.bttglc.omatodo.test/androidx.test.runner.AndroidJUnitRunner")
    out = sh(f"adb shell {shlex.quote(remote)}", check=False, quiet=True)
    ok = "OK (1 test)" in out
    if not ok:
        print(out[-1500:])
    return ok


tmp = tempfile.mkdtemp(prefix="omatodo-phone-sync-")
mac_folder = os.path.join(tmp, "folder")
mac_db = os.path.join(tmp, "mac.db")
os.makedirs(mac_folder)
config = os.path.join(tmp, "config")
binary = os.path.join(ROOT, "target", "release", "omatodo")
# One theme the computer has installed (its colors go to the folder for the phone).
themes = os.path.join(tmp, "omarchy")
os.makedirs(os.path.join(themes, "themes", "e2e-dusk"))
with open(os.path.join(themes, "themes", "e2e-dusk", "colors.toml"), "w") as f:
    f.write('background = "#1b1d2b"\nforeground = "#c8d3f5"\naccent = "#ff966c"\n')
mac_env = dict(os.environ, XDG_CONFIG_HOME=config, OMATODO_BIN=binary, OMARCHY_PATH=themes)


def mac(*words):
    out = subprocess.run([binary, "--db", mac_db, *words], env=mac_env, capture_output=True, text=True)
    return (out.stdout + out.stderr).strip()


def mac_device():
    with sqlite3.connect(mac_db) as db:
        return db.execute("SELECT value FROM sync_state WHERE key = 'device'").fetchone()[0]


def devices_dir():
    return os.path.join(mac_folder, "omatodo-sync", "devices")


def push_mac(only=None):
    """The Mac's own folder → the phone (`only`: just these file names, as a late delivery)."""
    mine = mac_device()
    local = os.path.join(devices_dir(), mine)
    remote = f"{PHONE_DIR}/omatodo-sync/devices/{mine}"
    if only is None:
        sh(f"adb shell rm -rf {remote} && adb shell mkdir -p {remote} && adb push {local}/. {remote}/ >/dev/null")
    else:
        for name in only:
            sh(f"adb push {local}/{name} {remote}/{name} >/dev/null")


def pull_phone():
    """Every other device's folder on the phone → the Mac (the phone writes only its own)."""
    mine = mac_device()
    listed = sh(f"adb shell ls {PHONE_DIR}/omatodo-sync/devices", quiet=True).split()
    for device in [d for d in listed if d != mine]:
        target = os.path.join(devices_dir(), device)
        shutil.rmtree(target, ignore_errors=True)
        sh(f"adb pull {PHONE_DIR}/omatodo-sync/devices/{device} {devices_dir()}/ >/dev/null")


def titles():
    return [line[6:] for line in mac("export", "--markdown").splitlines() if line.startswith("- [ ] ")]


print("== building the terminal omatodo and the app", flush=True)
subprocess.run(["cargo", "build", "--release", "-q"], cwd=ROOT, check=True)
sh(f"cd {ROOT}/android && ./gradlew --no-daemon -q installDebug installDebugAndroidTest")
# A fresh phone: no database, key or folder grant left from an earlier run.
sh("adb shell pm clear io.github.bttglc.omatodo >/dev/null")
sh(f"adb shell rm -rf {PHONE_DIR}")

print("== the computer starts sync and adds", flush=True)
to_sync = "j" * 11
steps = [["d", 1.5, "Inbox"], [",", 1, ""], [to_sync, 1, "Sync"], ["\r", 1, "Sync folder"], ["\r", 1, ""],
         ["\x15" + mac_folder + "\r", 1, ""], [PASS + "\r", 3, ""], [PASS + "\r", 4, ""], ["\x15Mac\r", 3, "Mac"],
         ["\x1b", 1, ""], ["\x1b", 1, ""]]
drive = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "e2e", "drive.py"), json.dumps(steps), json.dumps({"XDG_CONFIG_HOME": config}),
                        json.dumps(["--db", mac_db])], env=mac_env)
check("the computer started sync", drive.returncode == 0 and os.path.exists(os.path.join(mac_folder, "omatodo-sync", "key.age")))
mac("add", "From the Mac")

print("== the folder reaches the phone; it joins and adds", flush=True)
sh(f"adb shell mkdir -p {PHONE_DIR} && adb push {mac_folder}/omatodo-sync {PHONE_DIR}/ >/dev/null")
check("the phone joined", phone("join", passphrase=PASS))
check("the phone has the computer's to-do", phone("expect", titles="From the Mac"))
check("the phone added", phone("add", line="From the phone"))

print("== back to the computer", flush=True)
pull_phone()
print(mac("sync"))
check("the computer has the phone's to-do", "From the phone" in titles())

print("== a later file arrives first", flush=True)
mac("add", "Second")
mac("add", "Third")
mine = mac_device()
numbers = sorted(n for n in os.listdir(os.path.join(devices_dir(), mine)) if n.startswith("changes-"))
push_mac(only=[numbers[-1], "device.age"])
check("the phone waits for the missing file", phone("expect", titles="From the Mac") and not phone("expect", titles="Third"))
push_mac()
check("then takes both, in order", phone("expect", titles="Second|Third"))

print("== the phone is stopped during the round that sends 20 to-dos", flush=True)
check("the phone added 20", phone("add", line="Kept", count="20", sync="no"))
subprocess.Popen(["bash", "-c", f". {ENV} && sleep 0.15 && adb shell am force-stop io.github.bttglc.omatodo"])
phone("sync")
check("the next round goes on", phone("sync"))
pull_phone()
mac("sync")
kept = [t for t in titles() if t.startswith("Kept ")]
check(f"the computer has all 20, each once ({len(kept)})", sorted(kept) == sorted(f"Kept {n}" for n in range(20)))

print("== both end with the same list", flush=True)
push_mac()
everything = titles()
check(f"the phone has all {len(everything)}", phone("expect", titles="|".join(everything)))

print("== a project and a checklist made on the phone", flush=True)
check("the phone made them", phone("structure"))
pull_phone()
mac("sync")
exported = mac("export", "--markdown")
check("the computer has the project, its to-do and the ticked item",
      "### Phone project" in exported and "- [ ] Phone task" in exported and "  - [x] Phone item" in exported)

print("== a reminder set on the computer rings on the phone", flush=True)
soon = datetime.datetime.now() + datetime.timedelta(minutes=3)
if soon.date() == datetime.date.today():
    mac("add", f"Call back today {soon:%H:%M}")
    mac("sync")
    push_mac()
    check("the phone's next alarm is the reminder, and it rings", phone("reminds", cls="ScriptedFromComputer", title="Call back"))

print("== the computer's palettes on the phone", flush=True)
check("the phone chooses the computer's palette, colors exact",
      phone("choosesAPalette", cls="ScriptedFromComputer", name="e2e-dusk", background="#1b1d2b"))

shutil.rmtree(tmp, ignore_errors=True)
print("FAILED: " + ", ".join(failed) if failed else "ALL PASSED")
sys.exit(1 if failed else 0)
