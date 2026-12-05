# omatodo architecture

How the code fits together: what runs, where state lives, how a key press becomes a change, and
the rules every change must keep. Read this before changing code; update it in the same commit as
any change that moves a boundary described here.

## 1. One binary, several processes

omatodo is a single Rust binary (`src/main.rs` parses the command line). The same SQLite database
(`~/.local/share/omatodo/omatodo.db`, WAL mode) is shared by every process that runs at the same time:

| Command | What it is | Writes? |
|---|---|---|
| `omatodo` | the window: sidebar, list, prompts, pop-ups | yes |
| `omatodo quick --open` | opens quick entry (Super+Alt+T, menu Trigger › To-do, the bar's right click): asks the Omarchy shell to `summon omatodo`, else runs `omatodo quick` in a small terminal window | no |
| `omatodo quick` | quick entry in a terminal | yes |
| `omatodo quick --serve` | quick entry for the Omarchy overlay: one JSON line per key in, the whole card out | yes |
| `omatodo add …` | one to-do from the shell | yes |
| `omatodo notify` | syncs, then due reminders and the daily deadline notice; run every minute by the systemd timer `omatodo-notify.timer` | yes |
| `omatodo sync` | one sync round, and how it went | yes |
| `omatodo bar [--once]` | Today as JSON lines for the Omarchy bar widget (or Waybar) | no |
| `omatodo export` / `import` | everything as JSON or Markdown / into an empty database | import only |

Because several processes write, nothing may assume it is the only writer: the window reloads when
SQLite's `data_version` changes, and undo history is dropped when another process wrote (§4).
With sync on, every one of them also syncs: the window live (on its own thread), `add` and quick
entry before they exit (waiting at most 20 s), the timer every minute (§11).

## 2. Layers

The repository is a Cargo workspace. The root package is the terminal app; `core/` holds what every
omatodo shares (the terminal app re-exports its modules, so `crate::domain` and the rest read the
same); `ffi/` gives the phone its API; `android/` is the phone app (§12).

```
core/src/          omatodo-core: no terminal, no phone
  domain/          pure rules: no clock, no database, no I/O (lists, order, When, the title parser)
  store/           SQLite: schema migrations and every query
  sync/            sync through a shared folder (§11)
  view.rs          the rows of a list for a place, filter and day; loading the world and the moment
  capture.rs       one typed line → a to-do (where a list puts it) or an edit, and what it means
  actions.rs       completing and reopening (a project's question, a repeat's next copy)
  fuzzy.rs backup.rs export.rs clock.rs theme.rs
src/               the terminal app
  main.rs          command line, threads, the event loop, terminal setup
  app/             state and behavior: modes, keys → actions → store calls
    mod.rs           App: place, focus, cursor, Mode, undo/redo, reload
    picker.rs        every filterable list (find, move, tags, keys, countries, links)
    editor.rs        single-line and multi-line text editing (grapheme-aware)
    settings.rs      the settings pop-up's rows
    sync_ui.rs       Settings › Sync and sync's questions
  ui/              drawing only: reads App, never changes it
  theme/           Omarchy colors, watching for theme changes, the palettes put in the sync folder
  config.rs        config.toml (lossless save)
  keymap.rs        every key, once (KEYS), and key → Action
  app/complete.rs  Tab completion of +project %area #tag names (the window and quick entry)
  capture.rs       quick entry: what is typed, the keys (adding itself is the core's)
  serve.rs         `quick --serve`: quick entry over JSON lines, for the overlay
  watch.rs         watching the sync folder
  bar.rs notify.rs holidays.rs links.rs update.rs
ffi/src/           omatodo-ffi: the phone's calls (UniFFI)
android/app/       the phone app (Kotlin, Compose)
```

Dependencies point down: `ui` → `app` → `domain`/`store`; `domain` depends on nothing but `chrono`.

## 3. The window's event loop (`main.rs::run`)

Threads feed one channel of `AppEvent`s:

- **input**: terminal keys, paste and resize (paused while `$EDITOR` owns the terminal);
- **ticker**: `Tick` every second (day change, other processes' writes);
- **theme watcher** (`theme/watch.rs`): `ThemeChanged` when Omarchy switches theme;
- **light or dark** (`theme/scheme.rs`): `SchemeChanged(light)` from `gsettings monitor` on
  `color-scheme`, running only while Settings › Theme follows the system;
- **jobs**: network work (holiday lists via `curl`) comes back as events;
- **sync rounds**: each runs on its own thread and connection (`SyncRunner`) and comes back as
  `Synced`, so a sync folder that stops answering never freezes the window (Settings › Sync says
  so). Short commands (`add`, quick entry, the timer) wait a while for their round, never for good.

The loop blocks on the channel, hands every queued event to `App::handle(event, now)`, and draws only
when one of them returned `true`. An idle window writes nothing to the terminal (checked by
`tools/e2e/redraws.py`). Once a minute it also checks whether its own binary was replaced
(`update.rs`), to say "omatodo was updated".

## 4. State and changes (`app/`)

`App` holds the place shown (a list, project or area), the focus (sidebar or list), the cursor, the
marked rows, a status message and the current `Mode`:

`Normal`, `EditTitle`, `EditNotes`, `When`, `Deadline`, `Repeat`, `Filter`, `Prompt`, `Move`, `TagPick`,
`Search` (F, "Find"), `Checklist`, `Confirm`, `Keys` (?), `Settings`, `HolidayPrompt`, `Countries`,
`Links`.

**A key press** in Normal mode: `keymap::action_for(key)` → `Action` → `App::perform(action, now)` →
a `Store` call → `reload` rebuilds the cached `World` → the screen is redrawn. `reload` reads the
database (and runs repeats and reminders) only when this window or another wrote, or the minute
turned; a key that only moves or types rebuilds the view alone. Other modes route keys
to their editor or picker first. The `?` list runs the same `perform`, so a key and its row in `?`
can never behave differently.

**Undo/redo** (`App::recording`): before each action the whole user data is snapshotted
(`Store::snapshot`); if the action changed anything, only what it changed is kept as the step
(`Snapshot::delta_to`, 50 levels), so undo's memory doesn't grow with the list. Undo puts those rows
back on the current state (`Snapshot::with`) and restores that. If another process wrote since
(`data_version` moved), older steps are dropped: only what is still safe to undo is kept. Fetched data
(holidays) and "reminder already sent" survive undo. A restore (and an import) then empties references
to rows that no longer exist, as sync does for a deleted item: a repeat's copy made after the step
stays, as a plain to-do.

**Time** is always passed in (`now`), never read inside `app` or `domain`; `clock.rs` honours
`OMATODO_NOW` for trying out day changes.

## 5. Rules (`domain/`)

- `rules.rs`: which list a task is in and in what order; written down in `docs/list-rules.md`.
- `title.rs`: **the one parser** for a typed line (`+project`, `%area`, `#tag`, then a schedule
  in any order). The new-row line, an edited to-do's title (`capture::edit`), quick entry,
  `omatodo add` and the When prompt all use it.
- `parse.rs` (dates and times), `repeat.rs` (repeat rules and next dates), `when.rs` (When actions,
  promotion into Today), `sections.rs` (Upcoming, Logbook, area and project headers), `sidebar.rs`
  (places).
- `world.rs`: everything loaded at once, with lookups for projects, areas, headings and tags.

## 6. Storage (`store/`)

- `schema.rs`: migrations, append only, tracked with `PRAGMA user_version`. Never edit an existing
  migration; add one.
- Tables: `task` (to-dos, projects and headings), `area`, `tag`, `task_tag`, `checklist_item`,
  `setting` (small app state), `holiday`, `holiday_year` (fetched data, not user data).
- `store/mod.rs` holds data only; which list something belongs to is decided in `domain`.
- A backup is written once a day (`backup.rs`, `VACUUM INTO`, newest seven kept).

## 7. Drawing (`ui/`)

`ui::draw(frame, &app, &mut ui_state)` paints the sidebar, the list, any pop-up and the bottom line
from the state alone (`UiState` holds scroll positions only).

- `list.rs`, `sidebar.rs`: the two panes. `overlay.rs`: pop-ups, centered over the list, never over
  the sidebar. `mod.rs::status_bar`: prompts, messages, and the key hints that follow the place
  (they drop whole hints when narrow, and can be turned off).
- `text.rs`: display-width helpers. Widths are columns, cut points are graphemes: emoji, flags and
  accents are never split.
- `icons.rs`: Nerd Font glyphs or ASCII.

## 8. Theme (`theme/`)

Colors come from the active Omarchy theme's `colors.toml` (ANSI fallbacks elsewhere), plus the
built-in `arcticons-dark` and `arcticons-light` palettes in `core/src/theme.rs` (an installed
Omarchy theme of the same name wins). **The palette is used exactly as the theme defines it**:
omatodo never lightens, darkens or substitutes a theme color, and never paints the background.
Emphasis that must not rely on color uses bold.

Which theme is shown is `Config.theme` (`ThemeChoice`): Omarchy's current one, one installed theme,
or `System`, the `light_theme` / `dark_theme` pair chosen by the system's `color-scheme`
(`Config::shown_theme`). The palettes put in the sync folder name the theme shown now. On the
phone, `Omatodo::palettes()` gives a light and a dark palette (the same one unless the pair is
chosen) and the app picks by the phone's dark mode.

## 9. Omarchy integration (`install.sh`, `packaging/`)

`install.sh` builds and installs the binary, the desktop entry and icons, Hyprland key bindings
(managed blocks written by `packaging/blocks.sh`, tested in `tests/install_blocks.rs`), the
notification timer, the Omarchy shell plugin `omatodo` (`packaging/omarchy/omatodo/`) and the Omarchy
menu entry. `uninstall.sh` removes them.

The plugin has two parts. The bar widget (`BarWidget.qml`) shows Today from `omatodo bar`. The
quick-entry overlay (`QuickEntry.qml`) draws a card and nothing else: it starts `omatodo quick --serve`
when summoned, sends it every key as a JSON line, and draws the card it answers with (`ui::Card`: the
text, its colored pieces, the cursor in UTF-16 units, the lines under it, the keys, and `done` when it
is over). The card is built by `ui::card` from the same parts the terminal's `draw_quick` uses, and the
keys go through the same `capture::Quick`, so the window and the overlay can't drift apart. After a
saved to-do the process syncs on its way out; the overlay has already closed. `cardJson()` returns the
card on screen, for checks through `omarchy-shell shell call omatodo cardJson`.

## 10. Rules every change keeps

1. Keyboard only; the mouse stays the terminal's (no mouse capture).
2. Draw only when something changed.
3. The theme palette exactly as designed (§8).
4. One title parser (`domain/title.rs`); one key table (`keymap::KEYS`), tested against dispatch.
5. Rules live in `domain`, data in `store`; `domain` reads no clock and no database.
6. Migrations are append only.
7. Nothing shipped by default (no bundled data); the network only on an explicit request.
8. Show, don't make people remember: prompts show examples and current values, the bottom line shows
   the keys for where you are.

## 11. Sync (`sync/`)

The folder's files: `docs/sync-format.md`.

- `ids` (global ids: random, or derived from a tag's name / a repeat's template and day), `clock`
  (hybrid logical clock stamps), `capture` (the change-recording triggers), `format` (files),
  `crypto` (age), `apply` (newest-wins merging, references, notes), `merge3` (line merge),
  `folder` (layout, whole-file writes), `engine` (one sync round, trimming, checkpoints), `setup`
  (start, join, return, remove, leave), `watch` (the folder watcher).
- **Capture:** TEMP triggers, created by every connection on open, record each created, changed and
  deleted field in `outbox` while `sync_state.capture = '1'`; whether a write is another device's
  (not recorded) or automatic (recorded as derived) is asked through SQL functions reading in-memory
  flags, so toggling them writes nothing. Undo's restore records only real differences.
- **A round:** stamp the outbox into the next `batch` (in the database, before anything is applied),
  write it whole to the folder, forget it; apply other devices' files in number order; write the
  device file; trim hourly after a checkpoint.
- **Tables:** `uid` on `task`, `area`, `tag`, `checklist_item`; `field_stamp`, `tombstone`,
  `outbox`, `batch`, `pending`, `sync_state`.
- **Guarantees:** the same changes give the same list in any order; a file applies whole
  or not at all; each device's files apply in order; a crash loses nothing; nothing deleted comes
  back; a mass removal waits for the person.

## 12. The phone app (`ffi/`, `android/`)

Rust decides, Kotlin draws: every list, row, meaning line, question and sync step is a core call;
the app keeps no rule of its own. The core's words state the situation and name no key; how to act
on it is each app's to add (the terminal's keys in `src/ui/`, the phone's taps in `ffi/`): an empty
project's "press n" or "tap +", a typo taken with Tab or with a tap on one of the preview's
`choices`.

- **`ffi/`** (`omatodo-ffi`, a library with Kotlin bindings generated by UniFFI): `Omatodo` owns the
  phone's database behind a lock; every call takes the phone's `Moment` (Unix ms and its UTC
  offset). `rows.rs` shapes `view::View` and the sidebar into rows; `foreign.rs` holds what the
  phone implements: `FolderStorage` (the picked folder) and `KeySafe`, adapted to the core's
  `sync::storage` traits.
- **`android/`:** `CoreWorker` is the one thread that calls the core (screens observe its state);
  `App.kt` routes between home, a list and settings (Back returns); `Home.kt` draws home (lists, areas,
  projects with their progress; a dragged + makes a project, a dragged project lands by `place_project`)
  and Settings › Theme; `ListScreen.kt` a list; `PlusButton.kt` the + button and where a drag would drop
  (each row says where a to-do dropped below it goes, `RowView.drop_below`, so the rule is the core's);
  `TypedRow.kt` the new to-do typed in place; `OpenTodo.kt` a to-do opened in place (title and notes
  saved when it closes), `Checklist.kt` its checklist; `Choosers.kt` When, Deadline, Tags and Move for
  one to-do or a selection; `Swipes.kt` the swipes, the long-press drag (`move_row` places it with the
  same rule as a dropped +) and the selection bar; `Search.kt` search (the core's Find ranking,
  `search`) and the pull that opens it; `MainActivity` takes shared text, the New to-do shortcut and the
  widget's tap; `TodayWidget.kt` the Today widget (drawn again after every refresh, sync round and
  alarm); `Share.kt` export and backups through the share sheet (a `FileProvider` over `files/share/`
  only); `Damage.kt` the screen for a damaged database (kept, shareable, set aside to start over;
  background work skips while it can't be opened); `Settings.kt` the phone's own settings (stored as
  `phone_*` settings, never synced; the FFI feeds them to the same rules the computer's settings feed);
  `SyncScreen.kt` setup and Settings › Sync; `SyncWork` a background round every 15 minutes
  (WorkManager); `Reminders.kt` an exact alarm at the core's `next_alarm`, a sync round and `ring` when
  it goes off (notifications with Done and Open), and the alarm set again after a reboot or an update.
  `DocumentFolder` reaches the picked folder through Android's document API (only the phone's own
  storage: whole files, renames); `KeystoreSafe` seals the folder key with a key store key;
  `SwitchableFolder` lets the core keep one storage while the folder is picked later. `Palette.kt` maps
  a computer's Omarchy palette to Material's roles exactly.
- **The look:** the phone draws as the terminal does. `Look.kt` holds Omarchy's font (JetBrains
  Mono Nerd Font Mono, cut down to what omatodo draws, in `res/font/`), the terminal's glyphs and
  their colors (`src/ui/icons.rs`, `theme::list_color`), and the shared pieces: the title line,
  section headers with their rule, the pop-up frame every dialog and menu uses. It also holds every
  size (`Sizes`: three sizes of type, glyphs sized to the words beside them, spacing on 4dp steps,
  the column a row's words start in), so all screens line up; screens never set their own text size
  (a unit test checks). Sizes are in sp and dp only: the phone's own font and display size scale
  them, nothing scales with the screen's width. Choices follow one rule: a radio button for one of
  several (one unbroken list), a checkbox for any number (tags, a checklist, a to-do), a switch for
  a setting that turns on or off at once. A row's details
  (tags, checklist, repeat, reminder, deadline, where it lives) are decided once, in
  `core::view::details`; the terminal and the phone each draw the parts with their glyphs.
- **No network:** the manifest asks for no internet permission; nothing is backed up.

## 13. Tests

| Where | What |
|---|---|
| unit tests in each module | parsers, rules, fuzzy matching, config, store queries |
| `src/app/tests.rs` | behavior through key presses (`keys(&mut app, "1nBuy milk\n")`) |
| `src/ui/tests.rs` | rendered screens in a test terminal (text, colors, cursor) |
| `core/src/store/tests.rs` | persistence, undo snapshots, migrations |
| `tests/cli.rs`, `tests/install_blocks.rs` | the command line; installer blocks |
| `core/src/sync/sim_tests.rs` | convergence simulation: devices with random edits, skewed clocks, crashes, files delivered late and out of order |
| `src/app/monkey.rs` | the window under random keys, pastes and clock jumps, drawn at random sizes; the database must stay sound (`Store::integrity_check`) |
| `src/fuzz.rs` | random typed lines, damaged sync files, random sync changes, damaged imports and config files: nothing panics, every list still draws |
| `tools/e2e/` | the real binary in a pseudo-terminal; the phone and the computer together (see `docs/development.md`) |
| `ffi/tests/api.rs` | the phone's API without a phone (two phones over one folder in memory) |
| `android/app/src/test/` | the app's code without a phone: every text size comes from the look |
| `android/app/src/androidTest/` | the app on the emulator: folder, key, screens, sync, robustness, sizes |
