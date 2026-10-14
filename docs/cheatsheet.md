# omatodo cheatsheet

Every key in omatodo. Inside the app, `?` lists them, the ones that work where you are first.

## From anywhere on Omarchy

- `Super+Shift+T` — Open omatodo in a floating window
- `Super+Alt+T` — Quick entry over the screen: type one line, Tab completes, Enter saves, Esc closes
- `Super+Space` — Omarchy menu › Trigger › To-do: quick entry too

## Lists

| Key | List | Shows |
|---|---|---|
| `1` | Inbox | New, unsorted to-dos |
| `2` | Today | Today's to-dos |
| `3` | Upcoming | Scheduled, by day, then month |
| `4` | Anytime | Everything you could do now |
| `5` | Someday | Ideas, not commitments |
| `6` | Logbook | Completed and canceled |
| `7` | Trash | Deleted, until you empty it |

## Move around

| Keys | Does |
|---|---|
| `j` / `↓` | Next row |
| `k` / `↑` | Previous row |
| `g` / `Home` | Top |
| `G` / `End` | Bottom |
| `h` / `←` | Go to the sidebar |
| `l` / `→` | Go to the list |
| `Tab` | Switch between sidebar and list |
| `1 … 7` | Jump to a list |
| `Enter` | Open a project or area (on a to-do: edit its title) |
| `Backspace` | Back to where you were |

## When

| Keys | Does |
|---|---|
| `t` | Today |
| `a` | Anytime (no date) |
| `s` | Someday |
| `I` | Back to the Inbox |
| `w` | Schedule: a date, a time, a repeat or a deadline, in any order |
| `!` | Deadline |
| `R` | Repeat |

## Add and edit

| Keys | Does |
|---|---|
| `n` / `o` / `Space` | New to-do below (one line can say it all: see below) |
| `O` | New to-do above |
| `i` | Edit the title (it reads like a new to-do's line: see below) |
| `N` | Edit the notes |
| `T` | Tags, comma-separated |
| `c` | Checklist |
| `m` | Move to the Inbox, an area, a project or a heading |
| `J` / `K` | Move the row down / up |
| `U` | Open the links in the notes |

## Type a whole to-do

| Keys | Does |
|---|---|
| `+name` | Anywhere in a new to-do: put it in that project |
| `%name` | Anywhere in a new to-do: put it in that area |
| `#name` | Anywhere in a new to-do: add that tag |
| `Enter` | On a name that doesn't exist yet: asks once, Enter again creates it |
| `Tab` | Complete the name (again for the next match), or take "did you mean" |
| `"quotes"` | Keep words as text, never a date or a marker |
| `Paste` | In a list: one to-do per line (one u undoes it) |

## Select several

| Keys | Does |
|---|---|
| `v` | Mark / unmark the row |
| `Shift+↓` / `Shift+↑` | Mark this row and the next |
| `Esc` | Clear the marks |
| `x X t a s I w ! d r m T` | With marks: act on all of them (one u undoes it) |

## Finish and tidy

| Keys | Does |
|---|---|
| `x` | Complete (press again to reopen) |
| `X` | Cancel (press again to reopen) |
| `d` / `Delete` | Move to the Trash (on a heading: remove the heading, keep its to-dos) |
| `r` | Restore from the Trash |
| `E` | Empty the Trash (in the Trash; asks first) |
| `L` | Send completed to-dos to the Logbook now |
| `u` | Undo |
| `Ctrl+r` | Redo |

## Projects, areas, tags

| Keys | Does |
|---|---|
| `P` | New project (inside the current area) |
| `A` | New area |
| `H` | New heading (in a project) |
| `#` | Show only one tag |
| `/` | Filter this list by text |
| `Esc` | Clear the filter |
| `F` | Find anything: to-dos, projects, areas, lists, tags (letters in order, even apart), and go there |

## In the sidebar

| Keys | Does |
|---|---|
| `Enter` | Go to the list |
| `i` | Rename the project or area |
| `d` | Trash the project, or delete the area (asks first) |

## Typing in a field

| Keys | Does |
|---|---|
| `Enter` | Save |
| `Esc` | Cancel (twice when something was typed) |
| `←` / `→` | Move the cursor |
| `Home` / `Ctrl+a` | Start of the line |
| `End` / `Ctrl+e` | End of the line |
| `Ctrl+w` | Delete the previous word |
| `Ctrl+u` | Delete to the start |
| `Paste` | Goes into the field; a title joins pasted lines |

## Notes

| Keys | Does |
|---|---|
| `Enter` | New line |
| `↑` / `↓` | Previous / next line |
| `Ctrl+s` | Save |
| `Ctrl+o` | Edit them in $EDITOR (nvim), then come back |
| `Esc Esc` | Discard your changes (the first Esc only warns) |

## Checklist

| Keys | Does |
|---|---|
| `n` / `o` | Add items (Enter on an empty line stops) |
| `x` / `Space` | Check / uncheck |
| `i` / `Enter` | Edit the item |
| `d` / `Delete` | Delete the item |
| `J` / `K` | Move the item down / up |
| `j` / `k` | Next / previous item |
| `Esc` / `q` | Close |

## Pickers: find, move, tag, keys

| Keys | Does |
|---|---|
| `type` | Narrow the list: letters in order, even apart (bnkfee finds "bank about fees"); case and accents don't matter |
| `↑` / `↓` | Choose |
| `Ctrl+p` / `Ctrl+n` | Choose, without leaving the keyboard row |
| `Enter` | Go / move / filter / do it |
| `Esc` | Close |

## Questions and help

| Keys | Does |
|---|---|
| `y` / `Enter` | Yes, when omatodo asks (any other key is no) |
| `,` | Settings: theme, date format, key hints, holidays, notifications… |
| `?` | Every key, the ones for here first: type to find one, Enter does it, Esc closes |
| `q` / `Ctrl+c` | Quit |

## Public holidays (asked at start)

| Keys | Does |
|---|---|
| `Enter` | Pick a country (fetched once, then kept offline) |
| `n` | Not now (asked again next start) |
| `d` | Don't ask again (change it in , settings) |

## Sync (Settings › Sync)

| Keys | Does |
|---|---|
| `Enter` | Turn sync on: the folder your sync tool keeps, a passphrase, this device's name |
| `Tab` | Complete the folder's name |
| `d` | Remove a device (everywhere), or stop syncing on this one |
| `m` | When asked: merge both lists (nothing is lost) |
| `s` | When joining: use the shared list (yours is backed up) |
| `k` | When joining: keep this computer's list as the shared one |
| `u` | When coming back: get up to date with the shared list |
| `a` | When many items would go at once: apply them |
| `r` | Answer a question put off with Esc (sync waits for it) |

## Dates (`w`, `!`)

| Type | Means |
|---|---|
| `today, tod, tonight` | Today |
| `tomorrow, tom, tmr` | Tomorrow |
| `friday, next friday, mon … sun` | The next one (never today) |
| `next week` | Next Monday |
| `next month` | The 1st of next month |
| `+3, 3d, +3d, in 3 days` | In 3 days |
| `2w, +2w, in 2 weeks` | In 2 weeks |
| `oct 20, 20 oct, october 20` | This year, or next if it has passed |
| `2026-10-20, 2026/10/20` | That day, whatever the date format |
| `20-10-2026, 20/10/2026, 20.10.2026` | That day, with date_format = "DD-MM-YYYY" |
| `10-20-2026, 10/20/2026` | That day, with date_format = "MM-DD-YYYY" |
| `anytime, someday, inbox` | No date: that list |

## Times (in titles and `w`)

| Type | Means |
|---|---|
| `fri 9am, 9 am fri, fri at 9 a.m.` | Friday, reminder at 09:00 (any order, with or without a space) |
| `tomorrow 18:30` | Tomorrow, reminder at 18:30 |
| `fri at 6pm, at 6pm on fri` | Friday, reminder at 18:00 |
| `2026-10-20@07:15` | That day, reminder at 07:15 |
| `9am` | Today, reminder at 09:00 |
| `every monday 7am` | Repeats, reminder at 07:00 each time |

## Repeats (in titles, `w` and `R`)

| Type | Means |
|---|---|
| `daily, weekly, monthly, yearly` | On a fixed schedule |
| `every 2 weeks, every 3 months` | Every few days, weeks, months or years |
| `every mon,thu, every monday and friday` | On those weekdays |
| `every month on the 1st, every 2 months on 15` | On that day of the month |
| `weekdays` | Monday to Friday |
| `after 3 days` | 3 days after you complete the last one |
| `none, stop` | Stop repeating |

## One line says it all: new and edited to-dos

| New to-do | Becomes |
|---|---|
| `Pay rent tomorrow` | “Pay rent”, tomorrow |
| `Call mom 9am friday` | “Call mom”, Friday at 09:00 (date and time in any order) |
| `Standup weekdays 9:30` | “Standup”, every weekday at 09:30 |
| `Gym every mon,thu 7am` | “Gym”, Mondays and Thursdays at 07:00 |
| `Water plants every 3 days` | “Water plants”, today, then every 3 days |
| `File taxes by oct 20` | “File taxes”, deadline Oct 20 (by or before sets a deadline) |
| `Buy paint +Kitchen #errands tomorrow` | “Buy paint”, in Kitchen, tagged errands, tomorrow |
| `Read "Tomorrow and tomorrow"` | Stays as typed: quotes keep text |
| `Fix fence +Garden work tomorrow` | Asks "Create project Garden work?"; Enter: new project, “Fix fence”, tomorrow |
| `Buy +Kitchn paint` | Says "did you mean Kitchen? Tab" before you press Enter |
| `Score +1 for this` | Stays as typed: a marker starting with a digit is just text |
| `Call Tom` | Stays: short forms like tom, fri, +3 or 3d count only next to a clear word (Call Tom fri 9am) |

Editing a to-do's title (`i`) reads the line the same way: `Buy paint +Kitchen #errands tomorrow` moves
it to Kitchen, adds the errands tag to the ones it has, and schedules it for tomorrow. Whatever the line
leaves out stays as it was. Markers on their own leave the title as it is. A project's title is plain
text.

## From the shell

| Command | Does |
|---|---|
| `omatodo add Buy milk` | Add to the Inbox |
| `omatodo add Pay rent tomorrow` | Add, scheduled |
| `omatodo add Standup weekdays 9:30 #work` | Add, repeating, tagged: the same line as in the app |
| `omatodo add --notes "two bags" --when "fri 9am" Groceries` | Notes and a date |
| `omatodo add Buy paint +Kitchen` | Add, into a project (%Area for an area) |
| `omatodo add --project Kitchen Brushes` | The same, without a marker |
| `omatodo quick --open` | Quick entry: over the screen on Omarchy, else a small window |
| `omatodo quick` | Quick entry in this terminal |
| `omatodo bar` | Today for a bar, as JSON lines (the Omarchy widget runs it) |
| `omatodo export backup.json` | Everything as JSON (--markdown: a readable outline) |
| `omatodo --db new.db import backup.json` | Into an empty database |
| `omatodo --db ~/test.db` | Use another database |
| `OMATODO_NOW=2026-10-12T09:00 omatodo` | Pretend it is another time |

While you type a new to-do or edit one, what omatodo recognized is colored (projects and areas, tags,
the schedule) and the line under it says what it understood; until it recognizes something, it shows
what you can write.

A to-do with a day and a time reads like an appointment: the time comes first, and it sorts by time
ahead of the rest of its day.

A deadline (`!`) takes the same dates, except anytime, someday and inbox; leave it empty or type `none`
to remove it.

Pick how you write numeric dates in `~/.config/omatodo/config.toml`: `date_format = "DD-MM-YYYY"` (or
`"MM-DD-YYYY"`; the default is `"YYYY-MM-DD"`). Restart omatodo after changing it.
