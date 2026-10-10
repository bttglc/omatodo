# omagtd

A keyboard-first (mouse-friendly) to-do list for the terminal that **wears your Omarchy theme**. Switch themes with `omarchy-theme-set` and omagtd recolors live.

## Install on Omarchy

```bash
sudo pacman -S --needed rust      # or: mise use -g rust
./install.sh
```

This builds omagtd, installs it to `~/.local/bin`, adds it to the app launcher, and sets up:

- **SUPER + SHIFT + T** — omagtd in a floating window
- **SUPER + ALT + T** — quick entry: one line, Enter saves, Esc closes
- a systemd user timer (`omagtd-notify`) that checks every minute and shows due reminders as desktop notifications

Hyprland changes are marked blocks in `~/.config/hypr/bindings.lua` and `hyprland.lua`.
`./install.sh --no-bind` skips the bindings; `./uninstall.sh` removes everything except your to-dos.

Anywhere else: `cargo install --path .` and run `omagtd` (ANSI colors when no Omarchy theme is found).

## How it works

Every list follows simple rules:

| List | Shows |
|---|---|
| **Inbox** | New, unsorted to-dos |
| **Today** | To-dos (and projects) for today or earlier; unfinished ones stay until done; items whose deadline has come |
| **This Evening** | The part of Today you set aside for later |
| **Upcoming** | Scheduled to-dos and projects by day, then month, then Later; deadlines; repeating to-dos. On their day they move to Today |
| **Anytime** | Everything you could do now, grouped by area and project (Today items starred) |
| **Someday** | Ideas you're not committing to; someday projects |
| **Logbook** | Completed and canceled items |
| **Trash** | Deleted items until you empty it |

**Areas** hold projects and loose to-dos; **projects** hold to-dos under optional **headings**. To-dos in a
Someday project stay inside it until you activate the project. Completed items stay checked in their list
until they're logged (at midnight by default).

## Keys

| | |
|---|---|
| `j` `k` / `↓` `↑`, `g` `G` | move, top / bottom |
| `h` `l` / `Tab` | sidebar / list |
| `1` … `7` | Inbox, Today, Upcoming, Anytime, Someday, Logbook, Trash |
| `Enter` / `Backspace` | open project/area (or edit a to-do) / go back |
| `n` `o` `Space` / `O` | new to-do below / above — a trailing date schedules it: `Pay rent tomorrow`, `Call mom fri 9am` |
| `i` / `N` | edit title / notes (`Ctrl-S` saves notes, `Esc` twice discards) |
| `x` / `X` | complete / cancel (again to reopen) |
| `t` `e` `a` `s` `I` | Today, This Evening, Anytime, Someday, Inbox |
| `w` | When: `tomorrow`, `fri`, `next week`, `+3d`, `oct 20`, `20-10-2026` (see `date_format`) — add a time for a reminder: `fri 9am` |
| `!` | deadline |
| `R` | repeat: `daily`, `every 2 weeks`, `every mon,thu`, `weekdays`, `after 3 days`, `none` |
| `T` / `#` | tags (comma-separated) / filter by tag |
| `c` | checklist (`n` add, `x` check, `i` edit, `d` delete, `J`/`K` move) |
| `m` | move to Inbox / area / project / heading |
| `P` `A` `H` | new project / area / heading |
| `J` `K` | reorder |
| `d` / `r` / `E` | trash / restore / empty Trash |
| `/` `F` `Esc` | filter this list / search everything / clear |
| `u` / `Ctrl-r` | undo / redo |
| `L` | log completed now |
| `?` `q` | help, quit |

The mouse works too: click a list or a to-do to select it, click a checkbox to complete it,
double-click to open or edit, scroll to move. (Hold Shift while dragging to select text in the terminal.)
Pasted text goes into whatever you are typing; it never runs as keys.

Every key, plus the date, reminder and repeat syntax: [docs/cheatsheet.md](docs/cheatsheet.md).

## Command line

```bash
omagtd add Buy milk                       # → Inbox
omagtd add Pay rent tomorrow              # → scheduled
omagtd add --notes "two bags" --when "fri 9am" Groceries
omagtd quick                              # the quick-entry window
omagtd notify                             # send due reminders (the systemd timer runs this)
```

## Configuration

`~/.config/omagtd/config.toml` (optional):

```toml
logbook = "daily"           # immediately | daily | manual
icons = "nerd"              # nerd (Omarchy's default font) | ascii
date_format = "YYYY-MM-DD"  # how you type numeric dates: YYYY-MM-DD | DD-MM-YYYY | MM-DD-YYYY
```

Data lives in `~/.local/share/omagtd/omagtd.db` (SQLite); `--db PATH` uses another file.
`OMAGTD_NOW=2026-10-12T09:00 omagtd` pretends it's another time, handy for watching Upcoming roll into Today.

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

- App icon: pixel art on Omarchy's 15×15 grid in `packaging/omagtd.txt`; `python3 tools/pixel_icon.py` redraws the SVG and PNGs
