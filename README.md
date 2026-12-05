# omatodo

A keyboard-only to-do list for the terminal that **wears your Omarchy theme**. Switch themes with
`omarchy-theme-set` and omatodo recolors live.

- **One line says it all:** `Standup +Work #calls weekdays 9:30 by fri` files, tags, schedules and
  repeats a to-do, and omatodo shows what it understood while you type.
- **Part of Omarchy:** Today on the bar, quick entry over the screen, reminders as notifications.
- **Yours:** a local file, no account, no server; sync through a folder you already sync, encrypted,
  with an Android app for the phone.

![omatodo in 40 seconds: typing a to-do, the lists, Find, four Omarchy themes, quick entry and sync](docs/media/demo.gif)

The same in full quality: [docs/media/demo.mp4](docs/media/demo.mp4).

## Install on Omarchy

```bash
sudo pacman -S --needed rust      # or: mise use -g rust
./install.sh
```

This builds omatodo, installs it to `~/.local/bin`, adds it to the app launcher, and sets up:

- **SUPER + SHIFT + T** — omatodo in a floating window
- **SUPER + ALT + T** — quick entry over the screen: one line, Enter saves, Esc closes
- a systemd user timer (`omatodo-notify`) that checks every minute and shows due reminders (and a daily
  notice of deadlines due) as desktop notifications, and keeps a daily backup
- **the omatodo plugin** for the Omarchy shell: Today on the bar, just before the clock, and quick entry
  over the screen (see below)
- **Trigger › To-do** in the Omarchy menu (SUPER + SPACE): quick entry from anywhere

Hyprland changes are marked blocks in `~/.config/hypr/bindings.lua` and `hyprland.lua`; the menu entry
is a marked block in `~/.config/omarchy/extensions/omarchy-menu.jsonc`. `./install.sh --no-bind` skips
the bindings and the menu entry, `--no-bar` skips the plugin (quick entry then opens in a small terminal
window); `./uninstall.sh` removes everything except your to-dos.

### Quick entry

SUPER + ALT + T, Trigger › To-do in the Omarchy menu and a right-click on Today all run
`omatodo quick --open`: a card in the middle of the screen, in the Omarchy menu's style, where you type
one line just as in omatodo. Projects, areas, tags and the schedule light up as you type, the line under
it says what omatodo understood, Tab completes a name, and a name that doesn't exist yet is asked about
once. Enter saves and closes, Esc closes, Ctrl+V pastes. Without the Omarchy shell (or with the plugin
off) the same quick entry opens in a small terminal window instead.

### On the Omarchy bar

The Today star and how many to-dos are open today (only the star when none are). Hover for Today's list,
timed ones first with their time; click to open omatodo, right-click to add a to-do. It updates the
moment anything changes, from omatodo, quick entry or the shell. It is part of the Omarchy shell plugin
`omatodo`: move it on the bar like any widget, or turn the plugin off with `omarchy plugin disable
omatodo` (a re-run of `install.sh` leaves it where you put it, and off if you turned it off; the shell
keeps the plugin it loaded, so a changed one shows after you log in again).

On Omarchy with Waybar (before Omarchy 4), add a custom module to `~/.config/waybar/config.jsonc` and
put `"custom/omatodo"` in one of the `modules-*` lists:

```jsonc
"custom/omatodo": {
  "exec": "omatodo bar",
  "return-type": "json",
  "escape": true,
  "on-click": "omarchy-launch-or-focus-tui omatodo",
  "on-click-right": "omatodo quick --open"
}
```

Anywhere else: `cargo install --path .` and run `omatodo` (ANSI colors when no Omarchy theme is found).

## How it works

Every list follows simple rules:

| List | Shows |
|---|---|
| **Inbox** | New, unsorted to-dos |
| **Today** | To-dos (and projects) for today or earlier; unfinished ones stay until done; items whose deadline has come |
| **Upcoming** | Scheduled to-dos and projects by day, then month, then Later; deadlines; repeating to-dos. On their day they move to Today |
| **Anytime** | Everything you could do now, grouped by area and project (Today items starred) |
| **Someday** | Ideas you're not committing to; someday projects |
| **Logbook** | Completed and canceled items |
| **Trash** | Deleted items until you empty it |

**Areas** hold projects and loose to-dos; **projects** hold to-dos under optional **headings**. To-dos
in a Someday project stay inside it until you activate the project. Completed items stay checked in
their list until they're logged (at midnight by default).

## Keys

| | |
|---|---|
| `j` `k` / `↓` `↑`, `g` `G` | move, top / bottom |
| `h` `l` / `Tab` | sidebar / list |
| `1` … `7` | Inbox, Today, Upcoming, Anytime, Someday, Logbook, Trash |
| `Enter` / `Backspace` | open project/area (or edit a to-do) / go back |
| `n` `o` `Space` / `O` | new to-do below / above — one line can say it all (see [Typing a to-do](#typing-a-to-do)) |
| `i` / `N` | edit title / notes (`Ctrl-S` saves notes, `Esc` twice discards a typed title or notes, `Ctrl-O` opens notes in `$EDITOR`) |
| `U` | open the links in a to-do's notes |
| `v` / `Shift ↓ ↑` | mark several (then `x` `t` `w` `!` `d` `m` `T`… act on all of them); `Esc` clears |
| `x` / `X` | complete / cancel (again to reopen) |
| `t` `a` `s` `I` | Today, Anytime, Someday, Inbox |
| `w` | When: `tomorrow`, `fri 9am`, `9am friday`, `next week`, `+3d`, `oct 20`, `every monday 7am`, `by fri` (see `date_format`) |
| `!` | deadline |
| `R` | repeat: `daily`, `every 2 weeks`, `every mon,thu`, `weekdays`, `after 3 days`, `none` |
| `T` / `#` | tags (comma-separated) / filter by tag |
| `c` | checklist (`n` add, `x` check, `i` edit, `d` delete, `J`/`K` move) |
| `m` | move to Inbox / area / project / heading |
| `P` `A` `H` | new project / area / heading |
| `J` `K` | reorder |
| `d` / `r` / `E` | trash / restore / empty Trash |
| `/` `F` `Esc` | filter this list / find anything: to-dos, projects, areas, lists, tags / clear |
| `u` / `Ctrl-r` | undo / redo |
| `L` | log completed now |
| `,` | settings (and Sync) |
| `?` `q` | every key, the ones for here first (type to find one, `Enter` does it) / quit |

omatodo is keyboard only; the mouse stays your terminal's (select and copy text as usual). The bottom
line shows the keys that matter where you are (Settings › Key hints turns it off), and the prompts show
what you can type and what is set now. Forgot a key? `?` lists them all, the ones that work here first;
type a few letters (`dead`) and `Enter` does it.

Every list you pick from (`F`, `m`, `#`, `?`…) matches the letters you type in order, even apart:
`bnkfee` finds "Call the bank about fees", `jose` finds "José"; case and accents don't matter. Best
matches come first and the matched letters light up.

Pasted text never runs as keys: it goes into whatever you are typing, and pasted in a list it adds one
to-do per line (list markers like `- ` or `1. ` are dropped; one `u` undoes the paste). Updated omatodo
while a window was open? That window says so: quit it and reopen.

## Typing a to-do

One line can say where a to-do goes and when:

```
Standup +Work #calls weekdays 9:30 by fri
```

- `+project`, `%area` and `#tag` go anywhere in the line (`Tab` completes them).
- A name that doesn't exist yet is created, after one question: `Fix fence +Garden work tomorrow`
  shows `new project "Garden work"` while you type, and Enter asks `Create project "Garden work"?` —
  Enter again creates it (in the line's area, if it names one) and adds the to-do; Esc goes back to
  the line. A new name runs to the next marker, the schedule or the end of the line (tags are one
  word); a likely typo says `did you mean Kitchen? Tab`. Markers starting with a digit stay text,
  so `Score +1 for this` is safe; so does anything in quotes.
- The schedule goes at the end, its parts in any order: a date (`tomorrow`, `fri`, `oct 20`,
  `in 3 days`), a time (`9am`, `9 am`, `17:30`, `at 9`), a repeat (`daily`, `weekdays`, `every mon,thu`,
  `every 3 days`) and a deadline (`by fri` or `before fri`). `on`, `at` and `next` may be there or not.
- Short forms (`tom`, `fri`, `+3`, `3d`) count only next to a clear word, so `Call Tom` stays a title.
- Text in quotes is always text: `Read "Tomorrow and tomorrow"`.
- Editing a to-do's title (`i`) reads the line the same way. `+project` or `%area` moves the to-do,
  `#tag` adds a tag to the ones it has, and a schedule sets its When, time, repeat or deadline.
  Whatever the line leaves out stays as it was, and markers on their own leave the title as it is.
  A project's or heading's title is plain text.

While you type, what omatodo recognized is colored and the line under it says what it understood
(`→ Work · Weekdays at 09:30 from Mon, Oct 12 · due Fri, Oct 16 · #calls`); until it recognizes
something, it shows what you can write. Quick entry and `omatodo add` read lines the same way.

A to-do with a day and a time reads like an appointment: the time comes first (`09:30  Standup`) and it
sorts by time ahead of the rest of its day in Today and Upcoming.

Every key, plus the date, reminder and repeat syntax: [docs/cheatsheet.md](docs/cheatsheet.md).

## Command line

```bash
omatodo add Buy milk                       # → Inbox
omatodo add Pay rent tomorrow              # → scheduled
omatodo add Standup weekdays 9:30 #work    # repeating, with a reminder and a tag
omatodo add --notes "two bags" --when "fri 9am" Groceries
omatodo add Buy paint +Kitchen             # → into a project (%Area for an area)
omatodo add --project Kitchen Buy brushes  # the same, no marker needed
omatodo quick --open                       # quick entry: over the screen on Omarchy, else a window
omatodo quick                              # quick entry in this terminal
omatodo bar                                # Today as JSON lines for a bar (--once: just one)
omatodo notify                             # send due notifications (the systemd timer runs this)
omatodo sync                               # sync now and say how it went (see Sync)
omatodo export backup.json                 # everything, as JSON (--markdown for a readable outline)
omatodo --db new.db import backup.json     # into an empty database
```

`OMATODO_NOW=2026-10-12T09:00 omatodo` pretends it's another time, handy for watching Upcoming roll into
Today.

## Settings

Press `,` in omatodo. Changes apply at once and are saved to `~/.config/omatodo/config.toml`.
You can edit that file by hand too: saving from omatodo changes only the settings you changed and
keeps your comments, blank lines and order (a file it can't read is kept as `config.toml.bak`).

```toml
logbook = "daily"            # immediately | daily | manual
icons = "nerd"               # nerd (Omarchy's default font) | ascii
key_hints = true             # the keys for where you are, on the bottom line
date_format = "YYYY-MM-DD"   # how you type numeric dates: YYYY-MM-DD | DD-MM-YYYY | MM-DD-YYYY
theme = "omarchy"            # omarchy | system | a theme's name (Omarchy or built-in)
light_theme = ""             # with theme = "system": the theme while the system prefers light
dark_theme = ""              # ...and while it prefers dark
holidays = "none"            # a country code (IT, FR, US…) to show its public holidays
holiday_prompt = true        # ask about holidays at start until a country is chosen
notify_reminders = true
notify_deadlines = true      # one notice a day listing deadlines due
deadline_time = "09:00"
```

**Light and dark:** with `theme = "system"` (Settings › Theme › By the system) omatodo shows your
light theme while the system prefers light and your dark theme otherwise, switching live. It reads
the system's `color-scheme` with `gsettings`; Omarchy's own theme switch sets it, and so does
anything else that changes it (a schedule, a toggle). No preference, or no `gsettings`, means dark.
Choosing it the first time fills the pair from your themes (their `mode`, else their background).
`arcticons-dark` and `arcticons-light` are built in (available on the computer and the phone); an
installed Omarchy theme of the same name overrides them. A theme of your own named `system` can't
be chosen by that name.

**Holidays** are never shipped: when you pick a country, omatodo fetches that year's and next year's
public holidays once (from Nager.Date, with `curl`), keeps them in its database, and shows them in
Upcoming and Today. Nothing is fetched until you choose.

## Sync

One list on every device, through a folder you already sync with Syncthing, Nextcloud, Dropbox or
anything else that keeps a folder the same on each machine. There is no server and no account, and
omatodo never talks to a cloud: it reads and writes files in that folder.

Turn it on in Settings (`,`) › Sync: pick the folder (Tab completes; `~/Sync` and friends are
offered when they exist), choose a passphrase (at least 10 characters; a few words are easy to
remember), name the device. On the next device, pick the same folder and type the same passphrase.

- **Everything is encrypted** with [age](https://age-encryption.org): the folder holds a key locked
  with your passphrase, and each device keeps its own copy of the key. With the passphrase, anyone
  can read the files with the `age` tool; the format is open (`docs/sync-format.md`).
- **What syncs:** to-dos, projects, headings, areas, tags, checklists and their order. Settings stay
  per device, and each device shows its own reminders.
- **Edits merge:** each change to each field carries a time; the newer one wins, so editing a
  to-do's title on the phone and its date on the laptop keeps both. Notes edited on two devices
  merge line by line. Emptying the Trash is final everywhere.
- **It just works offline:** changes wait and go out when the folder syncs; quick entry, `omatodo add`
  and the reminder timer sync too, so the bar follows edits from the phone.
- **It asks when it must:** joining with a list of your own (merge both, use the shared list, or keep
  yours), a device you removed coming back (catch up, or merge — nothing is lost), or another device
  removing a lot at once.
- **Settings › Sync** lists your devices, when each last synced and what waits for it; `d` removes
  one (or stops syncing on this one); you can change the passphrase there. A new passphrase is for
  devices that join from now on: devices already set up keep their copy of the key. For a lost or
  stolen device, **New key** changes the key itself: that device can't read anything new, and every
  other device asks for the new passphrase once (nothing is lost). Settings › Sync also says when
  sync failed or waits for an answer you put off (`r` asks again).
- Old changes are trimmed once every device has them, so the folder stays small. A copied database
  doesn't sync until you set it up again as a new device.

## Your data

Everything lives in one SQLite file, `~/.local/share/omatodo/omatodo.db` (`--db PATH` uses another).
Once a day a backup goes to `backups/` next to it, and the newest seven are kept; to restore one, quit
omatodo and copy it over `omatodo.db`. If the file is ever damaged, omatodo says so and where those
backups are, and changes nothing. `omatodo export` writes everything as JSON (or Markdown with
`--markdown`), and `omatodo --db new.db import file.json` reads it back into an empty database.

## On your phone

omatodo for Android (made for GrapheneOS, no Google services, no internet permission) shows the same
lists, looks like omatodo in your terminal, and syncs with your computers through the same folder.
Everything it does: [docs/phone.md](docs/phone.md).

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

- Start here: `docs/README.md` (every document and what it is for)
- How the code fits together: `docs/architecture.md`; how to build, test on Omarchy and ship:
  `docs/development.md`
- The phone app: `docs/phone.md`
- How each list decides what it shows: `docs/list-rules.md`
- The sync folder's files, for other programs: `docs/sync-format.md`
- App icons: desktop pixel art on Omarchy's 15×15 grid (`python3 tools/pixel_icon.py`);
  Arcticons-style phone launcher icon (`python3 tools/android/icon.py`, SVG in
  `android/icon/omatodo-arcticons.svg`)

## License

Licensed under the [GNU General Public License v3.0 or later](LICENSE). The phone app's bundled
font is under the SIL Open Font License ([android/fonts/OFL.txt](android/fonts/OFL.txt)).
