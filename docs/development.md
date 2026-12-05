# Developing omatodo

How to build, test and ship a change, and how the project's documents are kept current.

## Rules (never break these)

- **Keyboard only.** No mouse capture, ever.
- **Theme palettes exactly as designed.** Never lighten, darken or substitute an Omarchy theme
  color; use bold when something must stand out without color.
- **Nothing shipped by default** (no bundled data); network only when the user asks.
- **Show, don't make people remember**; elegant over crowded; light, quick, robust.
- **omatodo stands on its own.** Code, comments, documents and commit messages describe omatodo in
  its own terms and name no other to-do app.

## Build and check

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

Both must be clean before every commit. Before merging anything that touches sync, run the
convergence simulation thoroughly (about seven minutes):

```bash
OMATODO_SIM_SEEDS=200 cargo test random_histories
OMATODO_SIM_SEEDS=60 cargo test converges_with_trimming
```

A failure prints its seed (`OMATODO_SIM_SEED=<n>` reruns it, `OMATODO_SIM_DEBUG=1` explains the first
item that differs). Run the trimming one on Omarchy too: the VM meets histories the Mac doesn't.

Two more random tests run a few seeds with every `cargo test`; before a release, run many in a
release build (a few minutes each):

```bash
OMATODO_MONKEY_SEEDS=300 cargo test --release monkey   # the window under random keys, at random sizes
OMATODO_FUZZ_SEEDS=300 cargo test --release fuzz::     # random typed lines, sync files and changes, imports, config
```

The monkey's failures name a seed (`OMATODO_MONKEY_SEED=<n>` reruns one; `OMATODO_MONKEY_DEBUG=1` checks
the database after every step and prints the last keys); `OMATODO_FUZZ_DEBUG=1` checks after every batch
of sync changes. Both also check the database with `Store::integrity_check` (SQLite's own check and
every reference between rows).
Rust 2024 edition; dependencies are in `Cargo.toml`; add one only when it earns its weight (the
project stays light).

## How a change is made

1. **Test first.** Each behavior starts as a failing test (watch it fail for the right reason), then
   the smallest code that passes, then the whole suite and clippy.
2. **Verify on Omarchy** (below), then merge to `main` and push.

Work happens on a branch (`feat/…`, `fix/…`, `polish/…`), merged into `main` when green.

## Testing on Omarchy (the VM)

The real target is Omarchy, tested in a "Try Omarchy" virtual machine reachable over SSH:

```bash
ssh -p 2222 bttglc@127.0.0.1
```

The repository is shared into the VM (below as `~/omatodo`; use your share's folder). In the VM:

```bash
cd ~/omatodo
source tools/e2e/env.sh                      # the graphical session's environment
eval "$(mise env -s bash)"                   # cargo (installed with mise)
export CARGO_TARGET_DIR=$HOME/.cache/omatodo-target
cargo test && ./install.sh                   # tests, then install (binary, bindings, bar, menu)
```

Always set `CARGO_TARGET_DIR` there: the shared folder's `target/` holds the Mac's build.

**Driving the real binary** (`tools/e2e/`):

- `drive.py STEPS [ENV] [ARGS]` types keys into omatodo in a pseudo-terminal and checks the screen
  after each step (see the script's header). Use a throwaway database and config:
  `'{"XDG_CONFIG_HOME": "/tmp/e2e-cfg"}' '["--db", "/tmp/e2e.db"]'`. A fresh config opens on the
  holiday question: send `n` first.
- `redraws.py [ARGS]` measures what omatodo writes per key and while idle; idle must be 0 bytes.

Screenshots don't work in the VM: check visual changes by eye on its screen. Review screens at
121×34 (a usual window), quick entry (98×5) and 80×24.

**Omarchy notes:** the bar widget and quick entry are the Omarchy shell plugin `omatodo`; the shell
keeps a plugin's compiled QML until the next login, so a changed plugin shows only after logging in
again. Open quick entry with `omatodo quick --open` and read what it shows with
`omarchy-shell shell call omatodo cardJson ""`. Keys sent with Hyprland's
`hyprctl dispatch 'hl.dsp.send_key_state({mods="", key="b", state="down"})'` (then `"up"`) reach it, but
check first that the screen isn't locked: keys then go to the lock screen. Shell log:
`journalctl --user -t omarchy-shell`. The Omarchy menu reads
`~/.config/omarchy/extensions/omarchy-menu.jsonc`, where only whole-line `//` comments are allowed.

## The phone app (Android)

The tools, once (`tools/android/env.sh` sets them up for each command; your shell profile is not
touched): a JDK 21 (Homebrew `openjdk@21`), Android's command-line tools (Homebrew
`android-commandlinetools`), Gradle, rustup with Rust 1.99 and the `aarch64-linux-android` target,
and `cargo install cargo-ndk`. Accept the Android SDK licenses yourself, then install the SDK pieces:

```bash
JAVA_HOME=/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home sdkmanager --sdk_root="$HOME/Library/Android/sdk" --licenses
tools/android/setup.sh
```

- **Build:** `cd android && ./gradlew assembleDebug`. Gradle first builds the core for arm64 with
  `tools/android/build-rust.sh` (into `target/android`) and writes its Kotlin bindings.
- **Release (Obtainium):** pushing a `v*` tag (e.g. `git tag v0.1.0 && git push origin v0.1.0`) runs
  `.github/workflows/android-release.yml`, which builds and signs `omatodo-<tag>-arm64-v8a.apk` using
  the `ANDROID_KEYSTORE_*` repository secrets and publishes a GitHub Release.
- **Font:** the app carries Omarchy's font, JetBrains Mono Nerd Font Mono (Regular and Bold), cut
  down to Latin, punctuation, box drawing and the glyphs omatodo draws. `tools/android/font.sh` makes
  it again from the Nerd Fonts release (needs `uv`); add a glyph's codepoint there when the app
  starts drawing a new one. Its license is `android/fonts/OFL.txt`.
- **Emulator:** `tools/android/emulator.sh` (add `--window` to see it) starts Android 16 without
  Google services, as on GrapheneOS.
- **Tests:** `cargo test -p omatodo-ffi` checks the phone's API without a phone; `cd android &&
  ./gradlew testDebugUnitTest` checks the app's code without a phone (every text size comes from
  `Look.kt`); `./gradlew connectedDebugAndroidTest` runs the app's tests on the emulator (the folder
  tests drive the system folder picker; the run uninstalls the app at the end).
- **Sizes:** look at a change at the phone's largest font (`adb shell settings put system
  font_scale 2.0`), on a small phone (`adb shell wm density 480`, about 360dp wide) and on its side;
  set them back with `font_scale 1.0` and `wm density reset`.
- **Phone and computer together:** `tools/e2e/phone_sync.py` plays the sync tool between the
  terminal omatodo on this Mac and the phone in the emulator (late, out of order, the phone stopped
  during a round) and checks both end with the same list, that a reminder set on the computer
  rings on the phone, and that the computer's palettes reach it exactly.
- **Reminders:** `RemindersTest` waits for a real alarm (about a minute); the notification
  permission is granted to the tests, so the system's own prompt is checked by hand on a fresh
  install.
- **Robustness:** on a fresh app, keep three to-dos through a rotation, let the monkey loose, then
  check they are still there:

  ```bash
  adb shell pm clear io.github.bttglc.omatodo
  ./gradlew connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.bttglc.omatodo.RobustnessTest#rotationAndRecreationKeepEverything
  adb shell monkey -p io.github.bttglc.omatodo --throttle 50 -v 5000
  adb shell am instrument -w -e monkey 1 -e class io.github.bttglc.omatodo.RobustnessTest#stillThereAfterMonkey io.github.bttglc.omatodo.test/androidx.test.runner.AndroidJUnitRunner
  ```

## The demo video

`tools/demo/make.sh` remakes `docs/media/demo.mp4` and the README's `demo.gif`. It records the real
window through scripted sessions (`src/demo.rs`, an ignored test: the same `App` and drawing as the
terminal, every frame's cells and colors), then `tools/demo/render.py` draws those frames in
Omarchy's font and exact theme colors (`tools/demo/themes/`, copied from Omarchy) and adds the
captions, keycaps and the quick-entry, bar and sync scenes. Change the story in `src/demo.rs` (what is
typed) and `render.py` (`build`: the shots, their timing and captions). Needs Pillow and ffmpeg.

## Keeping documents current

Documentation is part of the change, in the same commit or branch:

| Document | Update when |
|---|---|
| `README.md` | anything a user sees on the computer: keys, commands, settings, install, sync |
| `docs/phone.md` | anything a user sees on the phone |
| `docs/cheatsheet.md` | any key or typed syntax changes |
| `docs/architecture.md` | a module, process, boundary or invariant changes |
| `docs/list-rules.md` | which list shows what, or the order, changes |
| `docs/sync-format.md` | anything in the sync folder's files changes |
| `docs/development.md` | the workflow, tools or VM setup change |
| module `//!` comments | what a file is for changes |

Writing style for all of them: plain words, short sentences, say what the person gets.
