# Developing omagtd

How to build, test and ship a change, and how the project's documents are kept current.

## Rules (never break these)

- **Keyboard only.** No mouse capture, ever.
- **Theme palettes exactly as designed.** Never lighten, darken or substitute an Omarchy theme
  color; use bold when something must stand out without color.
- **Nothing shipped by default** (no bundled data); network only when the user asks.
- **Show, don't make people remember**; elegant over crowded; light, quick, robust.
- **omagtd stands on its own.** Code, comments, documents and commit messages describe omagtd in
  its own terms and name no other to-do app.

## Build and check

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

Both must be clean before every commit. Before merging anything that touches sync, run the
convergence simulation thoroughly (about seven minutes):

```bash
OMAGTD_SIM_SEEDS=200 cargo test random_histories
OMAGTD_SIM_SEEDS=60 cargo test converges_with_trimming
```

A failure prints its seed (`OMAGTD_SIM_SEED=<n>` reruns it, `OMAGTD_SIM_DEBUG=1` explains the first
item that differs). Run the trimming one on Omarchy too: the VM meets histories the Mac doesn't.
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

The repository is shared into the VM at `~/omagtd`. In the VM:

```bash
cd ~/omagtd
source tools/e2e/env.sh                      # the graphical session's environment
eval "$(mise env -s bash)"                   # cargo (installed with mise)
export CARGO_TARGET_DIR=$HOME/.cache/omagtd-target
cargo test && ./install.sh                   # tests, then install (binary, bindings, bar, menu)
```

Always set `CARGO_TARGET_DIR` there: the shared folder's `target/` holds the Mac's build.

**Driving the real binary** (`tools/e2e/`):

- `drive.py STEPS [ENV] [ARGS]` types keys into omagtd in a pseudo-terminal and checks the screen
  after each step (see the script's header). Use a throwaway database and config:
  `'{"XDG_CONFIG_HOME": "/tmp/e2e-cfg"}' '["--db", "/tmp/e2e.db"]'`. A fresh config opens on the
  holiday question: send `n` first.
- `redraws.py [ARGS]` measures what omagtd writes per key and while idle; idle must be 0 bytes.

Screenshots don't work in the VM: check visual changes by eye on its screen. Review screens at
121×34 (a usual window), quick entry (98×5) and 80×24.

**Omarchy notes:** the bar widget is an Omarchy shell plugin; the shell keeps a plugin's compiled
QML until the next login, so a changed widget shows only after logging in again. Shell log:
`journalctl --user -t omarchy-shell`. The Omarchy menu reads
`~/.config/omarchy/extensions/omarchy-menu.jsonc`, where only whole-line `//` comments are allowed.

## Keeping documents current

Documentation is part of the change, in the same commit or branch:

| Document | Update when |
|---|---|
| `README.md` | anything a user sees: keys, commands, settings, install |
| `docs/cheatsheet.md` | any key or typed syntax changes |
| `docs/architecture.md` | a module, process, boundary or invariant changes |
| `docs/list-rules.md` | which list shows what, or the order, changes |
| `docs/sync-format.md` | anything in the sync folder's files changes |
| `docs/development.md` | the workflow, tools or VM setup change |
| module `//!` comments | what a file is for changes |

Writing style for all of them: plain words, short sentences, say what the person gets.
