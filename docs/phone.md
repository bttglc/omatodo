# omatodo on your phone

omatodo for Android shows the same lists as the computer and syncs with it through the same folder.
It is made for GrapheneOS and runs on any Android 10 or newer, without Google services. It looks like
omatodo in your terminal: Omarchy's font, the same glyphs, and your theme's colors.

## Getting it and syncing

- **Install:** download `omatodo-v*-arm64-v8a.apk` from GitHub Releases (or add this repository in
  Obtainium for automatic updates; while the repository is private, paste a read-only GitHub PAT in
  Obtainium's settings), or build the APK locally (`docs/development.md`). It asks for no internet
  access, so it can't reach the network at all.
- **Sync:** keep a folder on the phone in sync with your computer's sync folder (Syncthing-Fork, from
  F-Droid, does this). In omatodo choose *Sync with your computer*, pick that folder (omatodo reaches
  only that folder), type the passphrase and name the phone. Home's ⋮ › Sync lists your devices,
  changes the passphrase, gives the folder a new key or stops syncing.
- **When it syncs:** when you open it, a second after an edit, every 30 seconds while it is open,
  every 15 minutes in the background and when a reminder is due; the sync app moves the files on its
  own schedule.

## Lists

- **Home:** every list with its count, then each area with its projects (a pie shows how far along a
  project is). Tap one to open it; Back (or the arrow at the top) returns. The ⋮ menu holds Sync and
  Theme.
- **Completing:** tap a to-do's box; it stays a moment, then leaves for the Logbook. Undo is right
  there.
- **Ordering:** long-press a to-do and drag it to reorder; in Upcoming, drop it under another day to
  move it there.
- **Swipes:** swipe a to-do right for When (Today, Tomorrow, a day, Someday, Clear, or anything the
  computer's When takes, such as "fri 9am", its meaning shown as you type). Swipe left to select it,
  tap more to add them, and act on all from the bar: When, Move, Tags, Complete, Trash. Without
  swiping: When in the opened to-do, Select in the list's ⋮ menu.
- **Search:** pull any list (or home) down, or ⋮ › Search: lists, to-dos, projects, areas, tags and
  headings, best first with the matched letters lit, as the computer's Find. "Search further" also
  reads notes and checklists. A to-do found opens in its list; a tag narrows the open list to it (tap
  the tag to show everything again).
- **Logbook and Trash:** tap a logged to-do's box to reopen it. In the Trash, open a to-do (or select
  several) and Put back; ⋮ › Empty Trash deletes them for good, on every device, after saying how many.

## Adding and editing

- **Adding:** tap + for a new to-do at the end of the list, or drag + to where it should go: between
  two rows, under a heading, onto a day in Upcoming, or onto the Inbox target at the bottom left. You
  type it in place, read as the computer reads a line: the line under it says what it will do, and a
  new project, area or tag is asked about first. A bar above the keyboard puts `+`, `%`, `#` or `"`
  into the line in one tap (and shows matching names right away); tap a name to put it in (a likely
  typo's name the same way). Done adds it and opens the next row; ✕ or Back closes it.
- **A to-do:** tap it to open it in place: its title and notes (links in notes show underneath, a
  tap to open), its When, deadline (Today, Tomorrow, a day or typed), tags and checklist, with
  buttons to add the missing ones, and Move and Trash (Undo offered). Tap anywhere else, or Back,
  to close it; what you typed is kept. Its title reads like a new to-do's line: `+project`,
  `%area`, `#tag` and a schedule (`fri 9am`) work there too, with the same `+`, `%`, `#` and `"`
  bar above the keyboard while you edit it. Done applies it and asks first about a new project,
  area or tag; close without answering and those words stay as text.
- **Repeats:** type one in When ("every monday") or pick one in Repeat (Daily, Weekdays, Weekly,
  Monthly, or typed like "every 2 weeks", "3 days after"); tap the repeat line to change it or
  stop repeating.
- **Checklists:** in an opened to-do, tap an item's box to tick it, edit its words in place, swipe it
  away (or ✕), drag its ≡ to reorder; the field at the end adds the next one.
- **Projects, areas and headings:** on home, drag + under an area to make a project there (anywhere
  else: a project without an area), or ⋮ › New project / New area. Long-press a project on home to
  move it. In a project, drag + to the far left for a heading where you drop it (or ⋮ › New heading,
  at the end); tap a heading to rename or delete it. A project's or area's ⋮ menu renames it,
  completes or cancels a project (asking first when to-dos are still open) and deletes.

## Reminders

A to-do's time rings as a notification at that time, even with omatodo closed, after a restart (one
missed while the phone was off rings when it starts) and across a clock change or a new time zone
(9:00 stays 9:00 where the phone is); once a day comes the notice of deadlines due, as on the
computer. Done on the notification completes the to-do (a project's opens it, which asks first while
it has open to-dos); Open shows omatodo. omatodo asks to show notifications the first time one is
waiting, saying why.

## Settings and looks

- **Settings** (⋮ › Settings, on this phone only): when completed to-dos leave their list (a moment
  after, or at the end of the day as the computer does by default), how typed dates read, reminders,
  the deadline notice and its time.
- **Colors:** the theme your computer shows (computers put their colors in the folder), a palette
  chosen in ⋮ › Theme (`arcticons-dark` and `arcticons-light` are built in, even without sync), or
  **Light and dark with the phone**: one palette while the phone is light and another while it is
  dark, switching with it. Follow the computer uses the phone's own light or dark look until the
  first sync.
- **Size:** omatodo follows the phone's Font size and Display size; at the largest font, long titles
  wrap and an opened to-do's buttons stack. On a tablet or a phone on its side, lines stop at a
  comfortable width.

## From anywhere

- **Share** text from another app to omatodo: it waits as a new to-do typed in the Inbox (read as a
  line, never added unseen).
- **New to-do:** long-press omatodo's icon.
- **Today widget:** what's open today in your theme's colors, drawn as the terminal's ASCII mode
  (`*`, `[ ]`); a tap opens Today.
- **Export and backups:** ⋮ › Export shares Markdown, JSON (which `omatodo import` reads on a
  computer) or a backup of the whole database through the share sheet.

## Safety

- **A damaged file:** omatodo says so instead of opening, keeps the file, and offers to share it or to
  start with an empty list (set sync up again and the list comes back).
- **Private:** the folder key is sealed by the phone's key store, and nothing goes into Android backups
  (a copy on another phone is set up again).
