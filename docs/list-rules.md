# List rules

How omagtd decides what each list shows, and in what order. The code is `src/domain/rules.rs` (membership and order) and `src/domain/when.rs` (scheduling),
and neither reads the clock or the database: everything comes in through `Ctx` and `World`.

## 1. The fields that decide

| Field | Values |
|---|---|
| `kind` | to-do, project, heading (a heading belongs to a project) |
| `status` | open, completed, canceled |
| `start` | **Inbox** (not decided yet), **Anytime** (can be done now), **Later** (Someday, or scheduled for a date) |
| `start_date` | a calendar day, or none |
| `evening` | part of Today set aside for the evening |
| `stop_time` | when it was completed or canceled |
| `trashed` | in the Trash |
| `deadline`, `deadline_suppressed` | due day; the deadline for which it was taken out of Today |
| `index`, `today_index` | manual order in its list; manual order in Today |

"Today" is the local calendar day; there is no day-start offset.

## 2. What every working list leaves out

A task shows in Inbox, Today, Upcoming, Anytime or Someday only while it is **live**: not trashed
and not logged. It is **logged** once it is completed or canceled and its `stop_time` is at or
before the log cutoff, which the "Move completed to Logbook" setting decides:

| Setting | Cutoff |
|---|---|
| immediately | now |
| daily (default) | today's midnight: things completed today stay, checked, until tomorrow |
| manual | the last time you pressed `L` |

Headings and repeat templates never show as rows of these lists. A to-do inside a project shows only
while that project is live: completing, canceling or trashing a project takes its to-dos with it.

## 3. The lists

| List | Shows |
|---|---|
| **Inbox** | to-dos with start Inbox |
| **Today** | start Anytime with a start date today or earlier; plus undated tasks whose deadline is today or earlier (§5) |
| **This Evening** | the Today items marked evening |
| **Upcoming** | start Later with a start date after today; plus undated tasks whose deadline is after today, on their deadline day |
| **Anytime** | to-dos with start Anytime (Today's included, starred) outside projects or inside Anytime projects; projects that are Anytime |
| **Someday** | to-dos with start Later and no date, outside projects or inside Anytime projects; projects that are Someday |
| **Logbook** | logged items, unless their project is logged too (then the project stands for them) |
| **Trash** | trashed items, unless their project is trashed too |

A project's own When puts it in a **bucket** (Inbox, Anytime, Upcoming, Someday); Anytime and Someday
show a project's to-dos by the project's bucket, so a Someday project keeps its to-dos out of Anytime
until you activate it. A project's When does not hide its scheduled or Today to-dos.

## 4. Moving through time

- Scheduling a day stores start Later and the date. **When that day comes** the task becomes start
  Anytime (date unchanged) and so moves from Upcoming into Today, at the top, in date then list order.
  The window applies this whenever it reloads: at start, after each change, and when the day changes.
- To-dos left undone in Today **stay in Today** on later days; their date is not moved.
- Repeating to-dos are templates: on each repeat day a new to-do is created from the template (by the
  window when it reloads, and by `omagtd notify` every minute).

## 5. Projects, areas, headings and deadlines

- A heading always belongs to a project; to-dos under a heading belong to the project through it.
- A to-do is in a project or in an area, never both directly: a project's to-dos inherit its area.
- Inbox to-dos have no project or area.
- **Deadlines:** a task with no start date whose deadline is today or earlier is pulled into Today.
  Taking it out of Today (any When) records that deadline as suppressed, so it stays out until the
  deadline changes.

## 6. Order

| List | Order |
|---|---|
| Today | day part (evening last), then timed to-dos by time, then manual Today order |
| Upcoming | by day, then timed to-dos by time, then manual order |
| Inbox, Anytime, Someday, projects | manual order |
| Logbook | most recently completed first |
| Trash | most recently trashed first |

Sidebar counts are open to-dos (projects are not counted).
