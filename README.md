# omagtd

A keyboard-first to-do list for the terminal that **wears your Omarchy theme**. Switch themes with `omarchy-theme-set` and omagtd recolors live.

## Install on Omarchy

```bash
sudo pacman -S --needed rust
./install.sh
```

This builds omagtd, installs it to `~/.local/bin`, adds it to the app launcher, and binds
**SUPER + SHIFT + T** to open it as a floating window (changes are marked blocks in
`~/.config/hypr/bindings.lua` and `hyprland.lua`). Use `./install.sh --no-bind` to skip the binding,
`./uninstall.sh` to remove everything except your to-dos.

Anywhere else: `cargo install --path .` and run `omagtd` (ANSI colors when no Omarchy theme is found).

## How the lists work

Every list follows simple rules:

| List | Shows |
|---|---|
| **Inbox** | New, unsorted to-dos |
| **Today** | Anytime to-dos whose date is today or earlier; unfinished ones stay until done |
| **This Evening** | The part of Today you set aside for later in the day |
| **Upcoming** | Scheduled to-dos, by day for the next week, then by month, then Later. On their day they move to Today |
| **Anytime** | Everything you could do now (Today items marked with a star) |
| **Someday** | Ideas you're not committing to |
| **Logbook** | Completed and canceled to-dos |
| **Trash** | Deleted to-dos until you empty it |

Completed to-dos stay in their list, checked, until they're logged: at midnight by default
(`logbook = "immediately"` or `"manual"` in the config; `L` logs right away).

## Keys

| | |
|---|---|
| `j` `k` / `↓` `↑` | move |
| `g` `G` | top / bottom |
| `h` `l` / `Tab` | sidebar / list |
| `1` … `7` | Inbox, Today, Upcoming, Anytime, Someday, Logbook, Trash |
| `n` `o` `Space` / `O` | new to-do below / above |
| `i` `Enter` / `N` | edit title / notes (`Ctrl-S` saves notes) |
| `x` / `X` | complete / cancel (again to reopen) |
| `t` `e` `a` `s` `I` | Today, This Evening, Anytime, Someday, Inbox |
| `w` | pick a date: `tomorrow`, `fri`, `next week`, `+3d`, `2w`, `oct 20`, `2026-10-20`… |
| `J` `K` | move down / up |
| `d` / `r` / `E` | trash / restore / empty Trash |
| `/` `Esc` | filter / clear |
| `L` | log completed now |
| `?` `q` | help, quit |

The mouse works too: click a list or a to-do to select it, click a checkbox to complete it,
double-click to edit, scroll to move. (Hold Shift while dragging to select text in the terminal.)

## Configuration

`~/.config/omagtd/config.toml` (optional):

```toml
logbook = "daily"   # immediately | daily | manual
icons = "nerd"      # nerd (Omarchy's default font) | ascii
```

Data lives in `~/.local/share/omagtd/omagtd.db` (SQLite); `--db PATH` uses another file.
`OMAGTD_NOW=2026-10-12T09:00 omagtd` pretends it's another time, handy for watching Upcoming roll into Today.

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

