# omagtd cheatsheet

Every key in omagtd. Inside the app, `?` shows the short version.

## From anywhere on Omarchy

- `Super+Shift+T` — Open omagtd in a floating window
- `Super+Alt+T` — Quick entry: type one line, Enter saves, Esc closes

## Lists

| Key | List | Shows |
|---|---|---|
| `1` | Inbox | New, unsorted to-dos |
| `2` | Today | Today's to-dos; This Evening below |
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
| `e` | This Evening |
| `a` | Anytime (no date) |
| `s` | Someday |
| `I` | Back to the Inbox |
| `w` | Pick a date, optionally with a reminder time |
| `!` | Deadline |
| `R` | Repeat |

## Add and edit

| Keys | Does |
|---|---|
| `n` / `o` / `Space` | New to-do below (end the title with a date to schedule it) |
| `O` | New to-do above |
| `i` | Edit the title |
| `N` | Edit the notes |
| `T` | Tags, comma-separated |
| `c` | Checklist |
| `m` | Move to the Inbox, an area, a project or a heading |
| `J` / `K` | Move the row down / up |
| `U` | Open the links in the notes |

## File it while typing

| Keys | Does |
|---|---|
| `+name` | In a new to-do's title: put it in that project |
| `%name` | In a new to-do's title: put it in that area |
| `Tab` | Complete the name (again for the next match) |

## Select several

| Keys | Does |
|---|---|
| `v` | Mark / unmark the row |
| `Shift+↓` / `Shift+↑` | Mark this row and the next |
| `Esc` | Clear the marks |
| `x X t e a s I w ! d r m T` | With marks: act on all of them (one u undoes it) |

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
| `F` | Search everything, titles and notes, and jump there |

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
| `Esc` | Cancel |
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

## Pickers: move, search, tag

| Keys | Does |
|---|---|
| `type` | Narrow the list (every word must match) |
| `↑` / `↓` | Choose |
| `Ctrl+p` / `Ctrl+n` | Choose, without leaving the keyboard row |
| `Enter` | Go / move / filter |
| `Esc` | Close |

## Questions and help

| Keys | Does |
|---|---|
| `y` / `Enter` | Yes, when omagtd asks (any other key is no) |
| `,` | Settings: theme, date format, holidays, notifications… |
| `?` | Key help inside omagtd (any key closes) |
| `q` / `Ctrl+c` | Quit |

## Public holidays (asked at start)

| Keys | Does |
|---|---|
| `Enter` | Pick a country (fetched once, then kept offline) |
| `n` | Not now (asked again next start) |
| `d` | Don't ask again (change it in , settings) |

## Dates (`w`, `!`)

| Type | Means |
|---|---|
| `today, tod` | Today |
| `evening, tonight` | This Evening |
| `tomorrow, tom, tmr` | Tomorrow |
| `mon … sun, friday` | The next one (never today) |
| `next week` | Next Monday |
| `next month` | The 1st of next month |
| `+3, 3d, +3d, in 3 days` | In 3 days |
| `2w, +2w, in 2 weeks` | In 2 weeks |
| `oct 20, 20 oct, october 20` | This year, or next if it has passed |
| `2026-10-20, 2026/10/20` | That day, whatever the date format |
| `20-10-2026, 20/10/2026, 20.10.2026` | That day, with date_format = "DD-MM-YYYY" |
| `10-20-2026, 10/20/2026` | That day, with date_format = "MM-DD-YYYY" |
| `anytime, someday, inbox` | No date: that list |

## Dates with a reminder (`w`)

| Type | Means |
|---|---|
| `fri 9am` | Friday, reminder at 09:00 |
| `tomorrow 18:30` | Tomorrow, reminder at 18:30 |
| `fri at 6pm` | Friday, reminder at 18:00 |
| `2026-10-20@07:15` | That day, reminder at 07:15 |
| `9am` | Today, reminder at 09:00 |

## Repeat rules (`R`)

| Type | Means |
|---|---|
| `daily, weekly, monthly, yearly` | On a fixed schedule |
| `every 2 weeks, every 3 months` | Every few days, weeks, months or years |
| `every mon,thu, every monday and friday` | On those weekdays |
| `weekdays` | Monday to Friday |
| `after 3 days` | 3 days after you complete the last one |
| `none, stop` | Stop repeating |

## Dates in a new to-do's title

| New to-do | Becomes |
|---|---|
| `Pay rent tomorrow` | “Pay rent”, tomorrow |
| `Call mom friday 9am` | “Call mom”, Friday, reminder at 09:00 |
| `Review PR in 3 days` | “Review PR”, in 3 days |
| `Pay rent 20-10-2026` | “Pay rent”, Oct 20 (with date_format = "DD-MM-YYYY") |
| `Buy paint +Kitchen %Home tomorrow` | “Buy paint”, in Kitchen, tomorrow (Kitchen's own area wins) |
| `Score +1 for this` | Stays as typed: a marker that names nothing is just text |
| `Call Tom` | Stays “Call Tom”: short forms like tom, fri, +3 or 3d never schedule from a title |

## From the shell

| Command | Does |
|---|---|
| `omagtd add Buy milk` | Add to the Inbox |
| `omagtd add Pay rent tomorrow` | Add, scheduled |
| `omagtd add --notes "two bags" --when "fri 9am" Groceries` | Notes and a date |
| `omagtd add Buy paint +Kitchen` | Add, into a project (%Area for an area) |
| `omagtd add --project Kitchen Brushes` | The same, without a marker |
| `omagtd quick` | The quick-entry window |
| `omagtd export backup.json` | Everything as JSON (--markdown: a readable outline) |
| `omagtd --db new.db import backup.json` | Into an empty database |
| `omagtd --db ~/test.db` | Use another database |
| `OMAGTD_NOW=2026-10-12T09:00 omagtd` | Pretend it is another time |

A deadline (`!`) takes the same dates, except anytime, someday and inbox; leave it empty or type `none` to remove it.

Pick how you write numeric dates in `~/.config/omagtd/config.toml`: `date_format = "DD-MM-YYYY"` (or `"MM-DD-YYYY"`; the default is `"YYYY-MM-DD"`). Restart omagtd after changing it.
