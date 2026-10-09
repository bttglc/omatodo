//! Application state: which list is shown, the cursor, the input mode, and how key presses
//! become store changes. The clock is passed in so behavior across midnight is testable.

pub mod editor;
pub mod view;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::config::Config;
use crate::domain::parse::parse_when;
use crate::domain::rules::{is_today, list_tasks, log_cutoff, open_count, Ctx};
use crate::domain::sections::SectionKey;
use crate::domain::task::{ListId, Start, Status, Task};
use crate::domain::world::World;
use crate::domain::when::{placement, When};
use crate::keymap::{action_for, Action};
use crate::store::{NewTask, OrderField, Store};
use crate::theme::Theme;
use editor::{EditOutcome, LineEditor, TextArea};
pub use view::{Row, View};

/// Setting key holding the unix time of the last "Log Completed".
const MANUAL_LOG_KEY: &str = "manual_log_time";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Existing(i64),
    New { above: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmKind {
    EmptyTrash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Normal,
    EditTitle(LineEditor, Target),
    EditNotes(TextArea, i64),
    When(LineEditor, i64),
    Filter(LineEditor),
    Confirm(ConfirmKind),
    Help,
}

/// What a mouse click landed on, as resolved by the UI's hit map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickTarget {
    List(ListId),
    /// A row of the list pane (index into `view.rows`); `checkbox` when the click hit its box.
    Row { row: usize, checkbox: bool },
    /// Empty space; only closes overlays.
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    Key(KeyEvent),
    Click(ClickTarget),
    /// Mouse wheel over the sidebar (switches lists) or the list (moves the selection).
    Scroll { sidebar: bool, down: bool },
    ThemeChanged,
    Tick,
    Resize,
}

/// Two clicks on the same row within this many milliseconds edit its title.
const DOUBLE_CLICK_MS: i64 = 400;

pub struct App {
    store: Store,
    config: Config,
    theme: Theme,
    list: ListId,
    focus: Focus,
    /// Index into `view.selectable`.
    cursor: usize,
    filter: String,
    mode: Mode,
    status: Option<String>,
    quit: bool,
    world: World,
    ctx: Ctx,
    offset: FixedOffset,
    view: View,
    /// Task to select after the next reload (e.g. one just created).
    select_id: Option<i64>,
    /// Row and time (ms) of the previous click, for double-click detection.
    last_click: Option<(usize, i64)>,
}

impl App {
    pub fn new(store: Store, config: Config, theme: Theme, now: DateTime<Local>) -> Result<App> {
        let mut app = App {
            store,
            config,
            theme,
            list: ListId::Today,
            focus: Focus::List,
            cursor: 0,
            filter: String::new(),
            mode: Mode::Normal,
            status: None,
            quit: false,
            world: World::default(),
            ctx: Ctx { today: now.date_naive(), now: now.timestamp(), log_cutoff: i64::MIN },
            offset: *now.offset(),
            view: View::default(),
            select_id: None,
            last_click: None,
        };
        app.reload(now)?;
        Ok(app)
    }

    pub fn handle(&mut self, event: AppEvent, now: DateTime<Local>) {
        let result = match event {
            AppEvent::Key(key) => {
                self.status = None;
                self.on_key(key, now)
            }
            AppEvent::ThemeChanged => {
                let (theme, warning) = Theme::load();
                self.theme = theme;
                self.status = warning;
                Ok(())
            }
            AppEvent::Click(target) => {
                self.status = None;
                self.on_click(target, now)
            }
            AppEvent::Scroll { sidebar, down } => {
                if self.mode == Mode::Normal {
                    let focus = self.focus;
                    self.focus = if sidebar { Focus::Sidebar } else { Focus::List };
                    self.move_cursor(if down { Action::Down } else { Action::Up });
                    self.focus = if sidebar { focus } else { Focus::List };
                }
                Ok(())
            }
            AppEvent::Tick | AppEvent::Resize => Ok(()),
        };
        if let Err(e) = result.and_then(|_| self.reload(now)) {
            self.status = Some(format!("Error: {e:#}"));
        }
    }

    pub fn list(&self) -> ListId {
        self.list
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn set_status(&mut self, message: Option<String>) {
        self.status = message;
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn tasks(&self) -> &[Task] {
        &self.world.tasks
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// Index into `view.rows` of the cursor, if the list has anything selectable.
    pub fn selected_row_index(&self) -> Option<usize> {
        self.view.selectable.get(self.cursor).copied()
    }

    fn selected_row(&self) -> Option<&Row> {
        self.selected_row_index().map(|i| &self.view.rows[i])
    }

    pub fn selected_task(&self) -> Option<&Task> {
        match self.selected_row()? {
            Row::Task(task, _) => Some(task),
            _ => None,
        }
    }

    fn selected_key(&self) -> Option<&SectionKey> {
        match self.selected_row()? {
            Row::Task(_, key) | Row::Header(_, key) => Some(key),
            Row::Empty(_) => None,
        }
    }

    /// Open to-dos per list, for the sidebar badges.
    pub fn counts(&self) -> Vec<(ListId, usize)> {
        ListId::ALL.iter().map(|l| (*l, open_count(&self.world, *l, &self.ctx))).collect()
    }

    fn reload(&mut self, now: DateTime<Local>) -> Result<()> {
        let previous = self.select_id.take().or_else(|| self.selected_task().map(|t| t.id));
        let today = now.date_naive();
        self.store.promote_due(today, now.timestamp())?;
        self.world = World::new(self.store.all_tasks()?, self.store.all_areas()?);

        let manual: Option<i64> = self.store.get_setting(MANUAL_LOG_KEY)?.and_then(|v| v.parse().ok());
        let midnight = today
            .and_hms_opt(0, 0, 0)
            .and_then(|m| m.and_local_timezone(Local).earliest())
            .map_or(now.timestamp(), |m| m.timestamp());
        let cutoff = log_cutoff(self.config.logbook, now.timestamp(), midnight, manual).max(manual.unwrap_or(i64::MIN));
        self.ctx = Ctx { today, now: now.timestamp(), log_cutoff: cutoff };
        self.offset = *now.offset();
        self.view = View::build(self.list, &self.world, &self.ctx, self.offset, &self.filter);

        let found = previous.and_then(|id| {
            self.view
                .selectable
                .iter()
                .position(|&i| matches!(&self.view.rows[i], Row::Task(t, _) if t.id == id))
        });
        let last = self.view.selectable.len().saturating_sub(1);
        self.cursor = found.unwrap_or(self.cursor.min(last));
        Ok(())
    }

    fn on_key(&mut self, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        match mode {
            Mode::Normal => self.on_normal_key(key, now),
            Mode::Help => Ok(()),
            Mode::Confirm(kind) => {
                if matches!(key.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter) {
                    match kind {
                        ConfirmKind::EmptyTrash => {
                            let deleted = self.store.empty_trash()?;
                            self.status = Some(format!("Deleted {deleted} to-do{}", if deleted == 1 { "" } else { "s" }));
                        }
                    }
                }
                Ok(())
            }
            Mode::EditTitle(mut editor, target) => match editor.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::EditTitle(editor, target);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => self.submit_title(text.trim(), target, now),
            },
            Mode::EditNotes(mut area, id) => match area.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::EditNotes(area, id);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => self.store.update_notes(id, text.trim_end(), now.timestamp()),
            },
            Mode::When(mut editor, id) => match editor.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::When(editor, id);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => match parse_when(&text, self.ctx.today) {
                    Ok(when) => self.apply_when(id, when, now),
                    Err(message) => {
                        self.status = Some(message);
                        self.mode = Mode::When(editor, id);
                        Ok(())
                    }
                },
            },
            Mode::Filter(mut editor) => {
                match editor.handle(key) {
                    EditOutcome::Continue => {
                        self.filter = editor.text().to_string();
                        self.mode = Mode::Filter(editor);
                    }
                    EditOutcome::Submit(text) => self.filter = text,
                    EditOutcome::Cancel => self.filter.clear(),
                }
                Ok(())
            }
        }
    }

    fn on_click(&mut self, target: ClickTarget, now: DateTime<Local>) -> Result<()> {
        match self.mode {
            Mode::Help => {
                self.mode = Mode::Normal;
                return Ok(());
            }
            Mode::Normal => {}
            // Editing and prompts stay keyboard-driven; a stray click must not lose typed text.
            _ => return Ok(()),
        }
        match target {
            ClickTarget::List(list) => {
                self.show_list(list);
                self.focus = Focus::List;
            }
            ClickTarget::Row { row, checkbox } => {
                let Some(position) = self.view.selectable.iter().position(|&i| i == row) else {
                    return Ok(());
                };
                self.cursor = position;
                self.focus = Focus::List;
                let Some(task) = self.selected_task().cloned() else { return Ok(()) };
                let ms = now.timestamp_millis();
                if checkbox {
                    self.last_click = None;
                    return self.on_task_action(Action::Complete, task, now);
                }
                let double = matches!(self.last_click, Some((r, t)) if r == row && ms - t <= DOUBLE_CLICK_MS);
                self.last_click = if double { None } else { Some((row, ms)) };
                if double {
                    return self.on_task_action(Action::EditTitle, task, now);
                }
            }
            ClickTarget::Elsewhere => {}
        }
        Ok(())
    }

    fn on_normal_key(&mut self, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        let Some(action) = action_for(key) else { return Ok(()) };
        let ts = now.timestamp();
        match action {
            Action::Quit => self.quit = true,
            Action::Help => self.mode = Mode::Help,
            Action::FocusSidebar => self.focus = Focus::Sidebar,
            Action::FocusList => self.focus = Focus::List,
            Action::ToggleFocus => {
                self.focus = if self.focus == Focus::List { Focus::Sidebar } else { Focus::List };
            }
            Action::Jump(list) => {
                self.show_list(list);
                self.focus = Focus::List;
            }
            Action::Up | Action::Down | Action::Top | Action::Bottom => self.move_cursor(action),
            Action::Filter => self.mode = Mode::Filter(LineEditor::new(&self.filter)),
            Action::ClearFilter => self.filter.clear(),
            Action::EditTitle if self.focus == Focus::Sidebar => self.focus = Focus::List,
            Action::NewBelow | Action::NewAbove => {
                if matches!(self.list, ListId::Logbook | ListId::Trash) {
                    self.status = Some(format!("Can't add to-dos to {}", self.list.title()));
                } else {
                    self.focus = Focus::List;
                    self.mode = Mode::EditTitle(LineEditor::new(""), Target::New { above: action == Action::NewAbove });
                }
            }
            Action::LogNow => {
                self.store.set_setting(MANUAL_LOG_KEY, &ts.to_string())?;
                self.status = Some("Moved completed to-dos to the Logbook".to_string());
            }
            Action::EmptyTrash => {
                self.mode = Mode::Confirm(ConfirmKind::EmptyTrash);
                self.status = Some("Empty Trash permanently? (y/n)".to_string());
            }
            _ => {
                if let Some(task) = self.selected_task().cloned() {
                    self.on_task_action(action, task, now)?;
                }
            }
        }
        Ok(())
    }

    fn on_task_action(&mut self, action: Action, task: Task, now: DateTime<Local>) -> Result<()> {
        let ts = now.timestamp();
        match action {
            Action::Complete => {
                let next = if task.status == Status::Completed { Status::Open } else { Status::Completed };
                self.store.set_status(task.id, next, ts)?;
            }
            Action::Cancel => {
                let next = if task.status == Status::Canceled { Status::Open } else { Status::Canceled };
                self.store.set_status(task.id, next, ts)?;
            }
            Action::When(_) if task.trashed => self.status = Some("Restore the to-do first (r)".to_string()),
            Action::When(when) => self.apply_when(task.id, when, now)?,
            Action::WhenPrompt => self.mode = Mode::When(LineEditor::new(""), task.id),
            Action::EditTitle => self.mode = Mode::EditTitle(LineEditor::new(&task.title), Target::Existing(task.id)),
            Action::EditNotes => self.mode = Mode::EditNotes(TextArea::new(&task.notes), task.id),
            Action::Trash if !task.trashed => self.store.set_trashed(task.id, true, ts)?,
            Action::Restore if task.trashed => self.store.set_trashed(task.id, false, ts)?,
            Action::MoveUp | Action::MoveDown => self.move_task(&task, action == Action::MoveUp)?,
            _ => {}
        }
        Ok(())
    }

    fn show_list(&mut self, list: ListId) {
        if self.list != list {
            self.list = list;
            self.cursor = 0;
            self.filter.clear();
            self.view = View::build(list, &self.world, &self.ctx, self.offset, &self.filter);
        }
    }

    fn move_cursor(&mut self, action: Action) {
        if self.focus == Focus::Sidebar {
            let current = ListId::ALL.iter().position(|l| *l == self.list).unwrap_or(0);
            let next = match action {
                Action::Up => current.saturating_sub(1),
                Action::Down => (current + 1).min(ListId::ALL.len() - 1),
                Action::Top => 0,
                _ => ListId::ALL.len() - 1,
            };
            self.show_list(ListId::ALL[next]);
            return;
        }
        let last = self.view.selectable.len().saturating_sub(1);
        self.cursor = match action {
            Action::Up => self.cursor.saturating_sub(1),
            Action::Down => (self.cursor + 1).min(last),
            Action::Top => 0,
            _ => last,
        };
    }

    fn apply_when(&mut self, id: i64, when: When, now: DateTime<Local>) -> Result<()> {
        let mut place = placement(when, self.ctx.today);
        if let Some(task) = self.world.task(id)
            && is_today(task, &self.ctx)
            && place.start == Start::Anytime
            && place.start_date.is_some()
            && task.evening == place.evening
        {
            place.to_today_top = false;
        }
        self.store.apply_placement(id, &place, now.timestamp())
    }

    /// Tasks that share a manual order with `like` in the current list, in display order.
    fn order_group(&self, like: &Task) -> Vec<i64> {
        list_tasks(&self.world, self.list, &self.ctx)
            .into_iter()
            .filter(|t| match self.list {
                ListId::Today => t.evening == like.evening,
                ListId::Upcoming => t.start_date == like.start_date,
                _ => true,
            })
            .map(|t| t.id)
            .collect()
    }

    fn order_field(&self) -> OrderField {
        if self.list == ListId::Today { OrderField::TodayIndex } else { OrderField::Index }
    }

    fn move_task(&mut self, task: &Task, up: bool) -> Result<()> {
        if matches!(self.list, ListId::Logbook | ListId::Trash) {
            return Ok(());
        }
        if !self.filter.is_empty() {
            self.status = Some("Clear the filter to reorder".to_string());
            return Ok(());
        }
        let mut ids = self.order_group(task);
        let Some(pos) = ids.iter().position(|&id| id == task.id) else { return Ok(()) };
        let other = if up { pos.checked_sub(1) } else { Some(pos + 1).filter(|&p| p < ids.len()) };
        if let Some(other) = other {
            ids.swap(pos, other);
            self.store.reorder(&ids, self.order_field())?;
        }
        Ok(())
    }

    fn submit_title(&mut self, title: &str, target: Target, now: DateTime<Local>) -> Result<()> {
        if title.is_empty() {
            return Ok(());
        }
        match target {
            Target::Existing(id) => self.store.update_title(id, title, now.timestamp()),
            Target::New { above } => self.create_task(title, above, now),
        }
    }

    fn create_task(&mut self, title: &str, above: bool, now: DateTime<Local>) -> Result<()> {
        let today = self.ctx.today;
        let selected = self.selected_task().cloned();
        let key = self.selected_key().cloned();
        let (start, start_date, evening) = match self.list {
            ListId::Inbox => (Start::Inbox, None, false),
            ListId::Today => (Start::Anytime, Some(today), key == Some(SectionKey::Evening)),
            ListId::Anytime => (Start::Anytime, None, false),
            ListId::Someday => (Start::Later, None, false),
            ListId::Upcoming => {
                let date = selected.as_ref().and_then(|t| t.start_date).or(match key {
                    Some(SectionKey::Day(d)) | Some(SectionKey::Range(d, _)) => Some(d),
                    _ => None,
                });
                (Start::Later, Some(date.unwrap_or(today + chrono::Duration::days(1))), false)
            }
            ListId::Logbook | ListId::Trash => return Ok(()),
        };
        let id = self.store.insert(NewTask {
            title: title.to_string(),
            start,
            start_date,
            evening,
            now: now.timestamp(),
            ..NewTask::default()
        })?;

        // Position it next to the selection within its ordering group.
        self.world = World::new(self.store.all_tasks()?, self.store.all_areas()?);
        let created = self.world.task(id).cloned().expect("just inserted");
        let mut ids: Vec<i64> = self.order_group(&created).into_iter().filter(|&i| i != id).collect();
        let anchor = selected.and_then(|s| ids.iter().position(|&i| i == s.id));
        let at = match (anchor, above) {
            (Some(p), true) => p,
            (Some(p), false) => p + 1,
            (None, true) => 0,
            (None, false) => ids.len(),
        };
        ids.insert(at, id);
        self.store.reorder(&ids, self.order_field())?;
        self.select_id = Some(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
