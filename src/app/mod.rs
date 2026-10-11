//! Application state: which place is shown, the cursor, the input mode, and how key presses
//! become store changes. The clock is passed in so behavior across midnight is testable.

pub mod editor;
pub mod picker;
pub mod settings;
pub mod sync_ui;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::config::Config;
use crate::domain::day::Day;
use crate::domain::parse::{format_date, parse_when};
use crate::domain::title::{self, Places};
use crate::domain::repeat;
use crate::domain::rules::{is_live, is_today, list_tasks, log_cutoff, open_count, Ctx};
use crate::domain::sections::SectionKey;
use crate::domain::sidebar::{sidebar_entries, Place, SidebarEntry};
use crate::domain::task::{Kind, ListId, Start, Status, Task};
use crate::domain::when::{placement, When};
use crate::domain::world::World;
use crate::keymap::{action_for, Action};
use crate::store::{Destination, NewTask, OrderField, Snapshot, Store};
use crate::theme::Theme;
use editor::{EditOutcome, LineEditor, TextArea};
use picker::{PickItem, PickOutcome, PickValue, Picker};
pub use crate::view::{Row, View};

/// Setting key holding the unix time of the last "Log Completed".
const MANUAL_LOG_KEY: &str = "manual_log_time";
/// Gap between manual positions of newly appended items.
const INDEX_STEP: i64 = 10;
/// How many places Backspace remembers.
const HISTORY: usize = 50;
/// How many changes `u` can undo.
const UNDO_LEVELS: usize = 50;
/// The most to-dos one paste adds.
const MAX_PASTED: usize = 200;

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
    /// Create the new projects, areas and tags a paste names, then paste.
    CreateForPaste,
    /// Complete or cancel a project together with its open to-dos.
    CloseProject { id: i64, status: Status },
    DeleteArea(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    NewProject { area: Option<i64> },
    NewArea,
    NewHeading { project: i64 },
    RenameArea(i64),
    Tags(i64),
    SyncFolder,
    SyncPassphrase,
    SyncPassphraseAgain,
    SyncName,
    SyncNewPassphrase,
}

impl PromptKind {
    pub fn label(self) -> &'static str {
        match self {
            PromptKind::NewProject { .. } => "New project",
            PromptKind::NewArea => "New area",
            PromptKind::NewHeading { .. } => "New heading",
            PromptKind::RenameArea(_) => "Rename area",
            PromptKind::Tags(_) => "Tags (comma-separated)",
            PromptKind::SyncFolder => "Sync folder",
            PromptKind::SyncPassphrase => "Passphrase",
            PromptKind::SyncPassphraseAgain => "Passphrase again",
            PromptKind::SyncName => "This device's name",
            PromptKind::SyncNewPassphrase => "New passphrase",
        }
    }

    /// Typed text never shown (dots instead).
    pub fn is_secret(self) -> bool {
        matches!(self, PromptKind::SyncPassphrase | PromptKind::SyncPassphraseAgain | PromptKind::SyncNewPassphrase)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Normal,
    EditTitle(LineEditor, Target),
    EditNotes(TextArea, i64),
    When(LineEditor, i64),
    Deadline(LineEditor, i64),
    Repeat(LineEditor, i64),
    Filter(LineEditor),
    Prompt(PromptKind, LineEditor),
    Move(Picker, i64),
    TagPick(Picker),
    Search(Picker),
    Checklist(ChecklistState),
    Confirm(ConfirmKind),
    /// `?`: every key, the ones that apply here first; Enter runs one.
    Keys(Picker),
    /// The settings popup, with the cursor on this row.
    Settings(usize),
    /// Settings › Sync, with the cursor on this row.
    Sync(usize),
    /// A question sync asks.
    SyncQuestion(sync_ui::SyncQuestion),
    /// "Show public holidays?" at start.
    HolidayPrompt,
    /// Choosing the country whose holidays are shown.
    Countries(Picker),
    /// Choosing which of a to-do's links to open.
    Links(Picker),
}

/// The checklist editor of one to-do: a cursor over its items and, while typing, the item being
/// edited (`None` = a new item appended at the end).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistState {
    pub task: i64,
    pub cursor: usize,
    pub edit: Option<(LineEditor, Option<i64>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    Key(KeyEvent),
    /// Text pasted into the terminal (bracketed paste), delivered whole.
    Paste(String),
    /// A fetch the app asked for (see `Job`) finished.
    CountriesFetched(Result<Vec<(String, String)>, String>),
    HolidaysFetched { country: String, year: i32, result: Result<Vec<(Day, String)>, String> },
    ThemeChanged,
    Tick,
    Resize,
    /// Something changed in the sync folder (another device's files arrived).
    SyncFolderChanged,
}

/// Network work the app asks for; it runs off the UI thread and comes back as an `AppEvent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    Countries,
    Holidays { country: String, year: i32 },
}

/// Starts a `Job` (the binary runs it on a thread; tests record it).
pub type Jobs = Box<dyn Fn(Job) + Send>;

/// Shows a notification (title, body); returns whether it was shown.
pub type Notifier = Box<dyn Fn(&str, &str) -> bool + Send>;

/// A tick reloads only when another window wrote (`data_version` moved) or a new minute began
/// (reminders come due, midnight rolls Today over); otherwise it costs one cheap query.
fn should_reload(seen_version: i64, version: i64, seen_minute: i64, minute: i64) -> bool {
    version != seen_version || minute != seen_minute
}

pub struct App {
    store: Store,
    config: Config,
    theme: Theme,
    place: Place,
    history: Vec<Place>,
    focus: Focus,
    /// Index into `view.selectable`.
    cursor: usize,
    sidebar: Vec<SidebarEntry>,
    filter: String,
    tag_filter: Option<i64>,
    mode: Mode,
    status: Option<String>,
    quit: bool,
    world: World,
    ctx: Ctx,
    offset: FixedOffset,
    view: View,
    /// Task to select after the next reload (e.g. one just created).
    select_id: Option<i64>,
    /// Delivers due reminders (title, body); none in tests unless set.
    notifier: Option<Notifier>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// `Store::data_version` the undo/redo snapshots belong to. Snapshots hold the whole database,
    /// so once another window has written, restoring one would erase that window's change.
    undo_version: i64,
    /// Tab completion in progress: where the marker starts, the choices, which one is shown.
    tab_cycle: Option<(usize, Vec<String>, usize)>,
    /// Enter was pressed on a new to-do that creates something; the next Enter creates it.
    asking: bool,
    /// Pasted text waiting for the answer to "Create …?".
    pending_paste: Option<String>,
    /// Esc was pressed once on a typed line; the next Esc discards it.
    discard_armed: bool,
    /// omagtd was installed again while this one runs.
    updated: bool,
    /// Sync, when it is set up on this device.
    sync: Option<crate::sync::engine::Engine>,
    /// The folder changed since the last sync round.
    sync_due: bool,
    /// When the last sync round ran (ms).
    last_sync_ms: i64,
    /// What the last sync round said (for Settings › Sync).
    sync_report: Option<crate::sync::engine::Report>,
    /// Why the last sync round failed (cleared by the next one that works).
    sync_error: Option<String>,
    /// The colors shown here, as put in the sync folder for the phone (read again when the theme
    /// changes).
    palettes: Option<crate::sync::format::ThemeFile>,
    /// Where the sync key lives and this device's fingerprint (set by `main`).
    sync_context: Option<(std::path::PathBuf, String)>,
    /// A folder to start watching (sync was just turned on).
    watch_request: Option<std::path::PathBuf>,
    /// Turning sync on, between prompts.
    sync_flow: Option<sync_ui::SyncFlow>,
    /// This device's name while the join question waits.
    sync_name: Option<String>,
    /// The last question sync asked (asked once, not every round).
    asked: Option<sync_ui::SyncQuestion>,
    /// Marked rows (multi-select).
    marked: Vec<i64>,
    /// Where settings changes are saved (none in tests that don't ask for it).
    config_path: Option<std::path::PathBuf>,
    jobs: Option<Jobs>,
    /// The country list, once fetched (code, name).
    countries: Vec<(String, String)>,
    /// Holiday years asked for this session (fetched or failed; failures retry next start).
    requested: Vec<(String, i32)>,
    /// Holidays of the chosen country around today, for the views.
    holidays: Vec<(Day, String)>,
    /// A link to open and notes to hand to `$EDITOR`, for the binary to act on.
    open_url: Option<String>,
    external_edit: Option<String>,
    link_choices: Vec<String>,
    /// `data_version` and minute (unix minutes) at the last reload, for ticks.
    seen_version: i64,
    seen_minute: i64,
}

impl App {
    pub fn new(store: Store, config: Config, theme: Theme, now: DateTime<Local>) -> Result<App> {
        let mut app = App {
            store,
            config,
            theme,
            place: Place::List(ListId::Today),
            history: Vec::new(),
            focus: Focus::List,
            cursor: 0,
            sidebar: Vec::new(),
            filter: String::new(),
            tag_filter: None,
            mode: Mode::Normal,
            status: None,
            quit: false,
            world: World::default(),
            ctx: Ctx { today: now.date_naive(), now: now.timestamp(), log_cutoff: i64::MIN },
            offset: *now.offset(),
            view: View::default(),
            select_id: None,
            notifier: None,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_version: 0,
            tab_cycle: None,
            asking: false,
            pending_paste: None,
            discard_armed: false,
            updated: false,
            sync: None,
            sync_due: false,
            last_sync_ms: 0,
            sync_report: None,
            sync_error: None,
            palettes: None,
            sync_context: None,
            watch_request: None,
            sync_flow: None,
            sync_name: None,
            asked: None,
            marked: Vec::new(),
            config_path: None,
            jobs: None,
            countries: Vec::new(),
            requested: Vec::new(),
            holidays: Vec::new(),
            open_url: None,
            external_edit: None,
            link_choices: Vec::new(),
            seen_version: 0,
            seen_minute: 0,
        };
        app.undo_version = app.store.data_version()?;
        app.reload(now)?;
        Ok(app)
    }

    /// Handles one event; returns whether the screen needs drawing again (an idle tick doesn't:
    /// redrawing would only restart the terminal's cursor blink).
    pub fn handle(&mut self, event: AppEvent, now: DateTime<Local>) -> bool {
        let result = match event {
            AppEvent::Key(key) if self.mode == Mode::Normal && matches!(action_for(key), Some(Action::Undo | Action::Redo)) => {
                self.status = None;
                self.undo_redo(action_for(key) == Some(Action::Undo))
            }
            AppEvent::Key(key) => {
                self.status = None;
                self.recording(|app| app.on_key(key, now))
            }
            // A theme chosen in settings stays put when Omarchy switches its own.
            AppEvent::ThemeChanged if self.config.theme.is_some() => {
                self.palettes = None;
                Ok(())
            }
            AppEvent::ThemeChanged => {
                self.palettes = None;
                let (theme, warning) = Theme::load();
                self.theme = theme;
                self.status = warning;
                Ok(())
            }
            AppEvent::Paste(text) => {
                self.status = None;
                if matches!(self.mode, Mode::Normal) {
                    self.recording(|app| app.paste_todos(&text, now, false))
                } else {
                    self.on_paste(&text);
                    Ok(())
                }
            }
            AppEvent::CountriesFetched(result) => {
                self.on_countries(result);
                Ok(())
            }
            AppEvent::HolidaysFetched { country, year, result } => match result {
                Ok(days) => self.store.set_holidays(&country, year, &days),
                Err(e) => {
                    self.status = Some(format!("Holidays: {e} — trying again next start"));
                    Ok(())
                }
            },
            AppEvent::SyncFolderChanged => {
                self.sync_due = true;
                return false;
            }
            AppEvent::Tick if self.sync_round(now) => Ok(()),
            AppEvent::Tick => match self.store.data_version() {
                Ok(version) if !should_reload(self.seen_version, version, self.seen_minute, now.timestamp().div_euclid(60)) => {
                    return false;
                }
                _ => Ok(()),
            },
            AppEvent::Resize => Ok(()),
        };
        if let Err(e) = result.and_then(|_| self.reload(now)) {
            self.status = Some(format!("Error: {e:#}"));
        }
        true
    }

    /// Runs a user action; if it wrote anything, the state before it becomes an undo step.
    fn recording(&mut self, action: impl FnOnce(&mut App) -> Result<()>) -> Result<()> {
        let before = self.store.total_changes()?;
        let version = self.store.data_version()?;
        let snapshot = self.store.snapshot()?;
        let result = action(self);
        if self.store.total_changes()? != before {
            if version != self.undo_version {
                // Older steps predate another window's change; only this one is still safe.
                self.undo.clear();
                self.undo_version = version;
            }
            self.undo.push(snapshot);
            if self.undo.len() > UNDO_LEVELS {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        result
    }

    fn undo_redo(&mut self, undo: bool) -> Result<()> {
        let version = self.store.data_version()?;
        if version != self.undo_version {
            let had_steps = !self.undo.is_empty() || !self.redo.is_empty();
            self.undo.clear();
            self.redo.clear();
            self.undo_version = version;
            if had_steps {
                let label = if undo { "undo" } else { "redo" };
                self.status = Some(format!("Can't {label}: omagtd was changed in another window"));
                return Ok(());
            }
        }
        let (from, label) = if undo { (&mut self.undo, "undo") } else { (&mut self.redo, "redo") };
        let Some(target) = from.pop() else {
            self.status = Some(format!("Nothing to {label}"));
            return Ok(());
        };
        let current = self.store.snapshot()?;
        let before = self.store.all_tasks()?;
        self.store.restore(&target)?;
        let after = self.store.all_tasks()?;
        if undo { self.redo.push(current) } else { self.undo.push(current) }
        // Undo reverses the step that led from `after` to `before`; redo replays `before` to `after`.
        let step = if undo { describe_change(&after, &before) } else { describe_change(&before, &after) };
        let done = if undo { "Undone" } else { "Redone" };
        self.status = Some(match step {
            Some(step) => format!("{done}: {step}"),
            None => done.to_string(),
        });
        Ok(())
    }

    // ----- read access for the UI and tests -----

    /// A link the user asked to open; the binary opens it.
    pub fn take_open_url(&mut self) -> Option<String> {
        self.open_url.take()
    }

    /// Notes the user wants to edit in `$EDITOR`; the binary runs the editor.
    pub fn take_external_edit(&mut self) -> Option<String> {
        self.external_edit.take()
    }

    /// The text the editor left; it replaces the notes being edited (unsaved, as usual).
    pub fn finish_external_edit(&mut self, text: String) {
        if let Mode::EditNotes(area, _) = &mut self.mode {
            area.set_text(text.trim_end_matches('\n'));
        }
    }

    /// `U`: open the selected to-do's link, or offer a choice when there are several.
    fn open_links(&mut self) {
        let Some(task) = self.selected_item() else { return };
        let links = crate::links::find(&task.notes);
        match links.len() {
            0 => self.status = Some("No links in this to-do's notes".to_string()),
            1 => self.open_url = links.into_iter().next(),
            _ => {
                let items = links.iter().enumerate().map(|(i, url)| PickItem::new(url.clone(), "", PickValue::Link(i))).collect();
                self.mode = Mode::Links(Picker::new("Open link", items));
                self.link_choices = links;
            }
        }
    }

    /// How the app starts network work (holidays); without it nothing is fetched.
    pub fn set_jobs(&mut self, jobs: Jobs) {
        self.jobs = Some(jobs);
    }

    /// At start: ask about holidays while no country is chosen (unless turned off), or fetch the
    /// chosen country's missing years in the background.
    pub fn holidays_at_start(&mut self) {
        if self.config.holidays.is_some() {
            self.fetch_missing_holidays();
        } else if self.config.holiday_prompt && self.mode == Mode::Normal {
            self.mode = Mode::HolidayPrompt;
        }
    }

    /// Today's (or any day's) holiday name, if the chosen country has one.
    pub fn holiday_on(&self, day: Day) -> Option<&str> {
        self.holidays.iter().find(|(d, _)| *d == day).map(|(_, name)| name.as_str())
    }

    fn fetch_missing_holidays(&mut self) {
        let Some(country) = self.config.holidays.clone() else { return };
        let year = chrono::Datelike::year(&self.ctx.today);
        for year in [year, year + 1] {
            let key = (country.clone(), year);
            if self.requested.contains(&key) || self.store.has_holiday_year(&country, year).unwrap_or(false) {
                continue;
            }
            self.requested.push(key);
            if let Some(jobs) = &self.jobs {
                jobs(Job::Holidays { country: country.clone(), year });
            }
        }
    }

    fn country_picker(&self) -> Picker {
        let mut items = vec![PickItem::new("No holidays", "", PickValue::Country(None))];
        items.extend(
            self.countries.iter().enumerate().map(|(i, (code, name))| PickItem::new(name.clone(), code.clone(), PickValue::Country(Some(i)))),
        );
        let title = if self.countries.is_empty() { "Holidays from (loading countries…)" } else { "Holidays from" };
        Picker::new(title, items)
    }

    fn open_country_picker(&mut self) {
        if self.countries.is_empty()
            && let Some(jobs) = &self.jobs
        {
            jobs(Job::Countries);
        }
        self.mode = Mode::Countries(self.country_picker());
    }

    fn on_countries(&mut self, result: Result<Vec<(String, String)>, String>) {
        match result {
            Ok(countries) => {
                self.countries = countries;
                if matches!(self.mode, Mode::Countries(_)) {
                    self.mode = Mode::Countries(self.country_picker());
                }
            }
            Err(e) => {
                self.status = Some(format!("Could not load the country list: {e}"));
                if matches!(self.mode, Mode::Countries(_)) {
                    self.mode = Mode::Normal;
                }
            }
        }
    }

    fn choose_country(&mut self, choice: Option<usize>) {
        let picked = choice.and_then(|i| self.countries.get(i).cloned());
        self.config.holidays = picked.as_ref().map(|(code, _)| code.clone());
        self.status = Some(match &picked {
            Some((_, name)) => format!("Holidays: {name}"),
            None => "Holidays off".to_string(),
        });
        self.save_config();
        self.fetch_missing_holidays();
    }

    /// Saves settings to config.toml (edited in place; see `Config::save`).
    fn save_config(&mut self) {
        let Some(path) = &self.config_path else { return };
        match self.config.save(path) {
            Ok(None) => {}
            Ok(Some(backup)) => {
                self.status = Some(format!("config.toml couldn't be edited, so it was rewritten; your old file is {}", backup.display()));
            }
            Err(e) => self.status = Some(format!("Could not save settings: {e}")),
        }
    }

    /// Where the settings popup saves changes (the user's config.toml).
    pub fn set_config_path(&mut self, path: std::path::PathBuf) {
        self.config_path = Some(path);
    }

    /// Turns on reminder notifications while the app runs.
    pub fn set_notifier(&mut self, notifier: Notifier) {
        self.notifier = Some(notifier);
    }

    pub fn place(&self) -> Place {
        self.place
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

    pub fn tag_filter(&self) -> Option<i64> {
        self.tag_filter
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn sidebar(&self) -> &[SidebarEntry] {
        &self.sidebar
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

    /// Display name of a place.
    pub fn place_title(&self, place: Place) -> String {
        match place {
            Place::List(list) => list.title().to_string(),
            Place::Project(id) => self.world.task(id).map_or_else(String::new, |t| t.title.clone()),
            Place::Area(id) => self.world.area(id).map_or_else(String::new, |a| a.title.clone()),
        }
    }

    /// Ids of the marked rows (multi-select), in the order they were marked.
    pub fn marked(&self) -> &[i64] {
        &self.marked
    }

    /// The rows an action applies to: the marked ones, or else `id`.
    fn targets(&self, id: i64) -> Vec<i64> {
        if self.marked.is_empty() { vec![id] } else { self.marked.clone() }
    }

    fn toggle_mark(&mut self) {
        if self.focus != Focus::List {
            return;
        }
        if let Some(id) = self.selected_task().map(|t| t.id) {
            match self.marked.iter().position(|&m| m == id) {
                Some(i) => {
                    self.marked.remove(i);
                }
                None => self.marked.push(id),
            }
        }
    }

    fn mark_selected(&mut self) {
        if let Some(id) = self.selected_task().map(|t| t.id)
            && !self.marked.contains(&id)
        {
            self.marked.push(id);
        }
    }

    /// An action on every marked row; prompts open once and apply to all on submit.
    fn on_marked_action(&mut self, action: Action, now: DateTime<Local>) -> Result<()> {
        let ts = now.timestamp();
        let tasks: Vec<Task> = self.marked.iter().filter_map(|id| self.world.task(*id).cloned()).collect();
        let Some(first) = self.selected_task().cloned().or_else(|| tasks.first().cloned()) else { return Ok(()) };
        match action {
            Action::Complete | Action::Cancel => {
                let target = if action == Action::Complete { Status::Completed } else { Status::Canceled };
                let next = if tasks.iter().all(|t| t.status == target) { Status::Open } else { target };
                for task in tasks.iter().filter(|t| t.kind != Kind::Heading && !t.is_template()) {
                    if task.kind == Kind::Project && next != Status::Open {
                        self.store.set_status_with_children(task.id, next, ts)?;
                    } else {
                        self.store.set_status(task.id, next, ts)?;
                        if next != Status::Open && task.repeat_template.is_some() {
                            self.store.on_completed(task.id, self.ctx.today, ts)?;
                        }
                    }
                }
            }
            Action::When(when) => {
                for task in tasks.iter().filter(|t| t.kind != Kind::Heading && !t.trashed && !t.is_template()) {
                    self.apply_when(task.id, when, now)?;
                }
            }
            Action::Trash => {
                for task in tasks.iter().filter(|t| !t.trashed) {
                    if task.is_template() {
                        self.store.set_repeat(task.id, None, self.ctx.today, ts)?;
                    } else {
                        self.store.set_trashed(task.id, true, ts)?;
                    }
                }
            }
            Action::Restore => {
                for task in tasks.iter().filter(|t| t.trashed) {
                    self.store.set_trashed(task.id, false, ts)?;
                }
            }
            Action::WhenPrompt => self.mode = Mode::When(LineEditor::new(""), first.id),
            Action::Deadline => self.mode = Mode::Deadline(LineEditor::new(""), first.id),
            Action::Move => self.mode = Mode::Move(self.move_picker(&first), first.id),
            Action::EditTags => {
                let tag_sets: Vec<Vec<String>> =
                    tasks.iter().map(|t| self.world.tags_of(t.id).iter().map(|g| g.title.clone()).collect()).collect();
                let shared: Vec<String> = tag_sets
                    .first()
                    .map(|first| first.iter().filter(|g| tag_sets.iter().all(|set| set.contains(g))).cloned().collect())
                    .unwrap_or_default();
                self.mode = Mode::Prompt(PromptKind::Tags(first.id), LineEditor::new(&shared.join(", ")));
            }
            _ => {}
        }
        Ok(())
    }

    /// Where the new to-do being typed will go, when markers or a date say something.
    pub fn new_todo_preview(&self) -> Option<String> {
        let Mode::EditTitle(editor, Target::New { .. }) = &self.mode else { return None };
        let parsed = self.parse_title(editor.text());
        let schedule = crate::capture::describe(&parsed.schedule, self.ctx.today);
        let place = parsed.project.map(Place::Project).or(parsed.area.map(Place::Area));
        if place.is_none() && schedule.is_empty() && parsed.tags.is_empty() && parsed.notes.is_empty() && parsed.new_names.is_empty() {
            return None;
        }
        let new = |kind: title::SpanKind| parsed.new_names.iter().find(|n| n.kind == kind);
        // A likely typo comes first: it is what matters before Enter.
        let mut parts: Vec<String> =
            parsed.new_names.iter().filter_map(|n| n.suggestion.as_ref()).map(|(name, _)| format!("did you mean {name}? Tab")).collect();
        match (new(title::SpanKind::Project), new(title::SpanKind::Area), place) {
            (Some(project), area, place) => {
                let area = area.map(|a| a.name.clone()).or(place.map(|p| self.place_title(p)));
                parts.push(match area {
                    Some(area) => format!("new project \"{}\" in {area}", project.name),
                    None => format!("new project \"{}\"", project.name),
                });
            }
            (None, Some(area), _) => parts.push(format!("new area \"{}\"", area.name)),
            (None, None, Some(place)) => parts.push(self.place_title(place)),
            (None, None, None) if parsed.schedule.when.is_none() => parts.push(self.place_title(self.place)),
            (None, None, None) => {}
        }
        parts.extend((!schedule.is_empty()).then_some(schedule));
        parts.extend(parsed.tags.iter().filter_map(|t| self.world.tag(*t)).map(|t| format!("#{}", t.title)));
        parts.extend(parsed.new_names.iter().filter(|n| n.kind == title::SpanKind::Tag).map(|n| format!("new tag \"{}\"", n.name)));
        parts.extend(parsed.notes);
        Some(format!("→ {}", parts.join(" · ")))
    }

    /// omagtd was updated on disk: the key bar says to reopen it.
    pub fn set_updated(&mut self) {
        self.updated = true;
    }

    pub fn updated(&self) -> bool {
        self.updated
    }

    /// The database, for opening sync on it.
    pub fn store_for_sync(&self) -> &Store {
        &self.store
    }

    /// Turns sync on (or off) for this window.
    pub fn set_sync(&mut self, engine: Option<crate::sync::engine::Engine>) {
        self.sync = engine;
        self.sync_due = true;
    }

    /// What the last sync round said, if sync is on.
    pub fn sync_report(&self) -> Option<&crate::sync::engine::Report> {
        self.sync.as_ref().and(self.sync_report.as_ref())
    }

    /// This device's name in the device list (when sync is on).
    pub fn sync_device_name(&self) -> Option<String> {
        self.sync.as_ref().map(|e| e.name.clone())
    }

    /// The sync folder's root, to watch (when sync is on).
    pub fn sync_folder(&self) -> Option<std::path::PathBuf> {
        self.sync.as_ref().map(|e| e.layout.root.clone())
    }

    /// A sync round when there is something to do: own changes waiting, another device's files
    /// arrived, or a minute passed. Returns whether other devices' changes were applied (then the
    /// list reloads, and undo forgets steps that came before them).
    fn sync_round(&mut self, now: DateTime<Local>) -> bool {
        let now_ms = now.timestamp_millis();
        let Some(engine) = self.sync.as_mut() else { return false };
        let waiting = self.store.has_outbox().unwrap_or(false);
        if !(waiting || self.sync_due || now_ms - self.last_sync_ms >= 60_000) {
            return false;
        }
        self.sync_due = false;
        self.last_sync_ms = now_ms;
        let palettes = self.palettes.get_or_insert_with(|| crate::theme::palettes(self.config.theme.as_deref()));
        let _ = engine.publish_theme(&self.store, palettes);
        match engine.sync_once(&self.store, now_ms) {
            Ok(report) => {
                let applied = report.applied > 0;
                let paused = report.paused.clone();
                self.sync_report = Some(report);
                if applied {
                    self.undo.clear();
                    self.redo.clear();
                }
                let asked = self.ask_about(paused.as_ref());
                let recovered = self.sync_error.take().is_some();
                applied || asked || recovered
            }
            Err(error) => {
                let error = error.to_string();
                let new = self.sync_error.as_ref() != Some(&error);
                self.sync_error = Some(error);
                new
            }
        }
    }

    /// Whether the new to-do's line is waiting for the answer to "Create …?".
    pub fn asking(&self) -> bool {
        self.asking
    }

    /// The line under the new to-do being typed: a hint at the cursor, what the line means, or
    /// the legend until something is recognized.
    pub fn new_todo_help(&self) -> Option<title::Help> {
        let Mode::EditTitle(editor, Target::New { .. }) = &self.mode else { return None };
        let names = self.parse_title(editor.text()).new_names;
        if self.asking && !names.is_empty() {
            return Some(title::Help::Question(crate::capture::question(&names)));
        }
        Some(title::Help::pick(editor.before_cursor(), &Places::from_world(&self.world), self.new_todo_preview()))
    }

    /// The recognized parts of the new to-do being typed, for coloring.
    pub fn new_todo_spans(&self) -> Vec<(std::ops::Range<usize>, title::SpanKind)> {
        let Mode::EditTitle(editor, Target::New { .. }) = &self.mode else { return Vec::new() };
        self.parse_title(editor.text()).spans
    }

    /// A typed title read against the current projects, areas and tags.
    fn parse_title(&self, line: &str) -> title::ParsedTitle {
        title::parse(line, &Places::from_world(&self.world), self.ctx.today, self.config.date_order)
    }

    /// Index into `view.rows` of the cursor, if the view has anything selectable.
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

    /// The selected task, including projects and headings that appear as section headers.
    fn selected_item(&self) -> Option<Task> {
        match self.selected_row()? {
            Row::Task(task, _) => Some(task.clone()),
            Row::Header(_, SectionKey::Project(id) | SectionKey::Heading(id)) => self.world.task(*id).cloned(),
            _ => None,
        }
    }

    fn selected_key(&self) -> Option<&SectionKey> {
        match self.selected_row()? {
            Row::Task(_, key) | Row::Header(_, key) => Some(key),
            Row::Empty(_) | Row::Info(_) => None,
        }
    }

    /// The place the sidebar cursor is on (the current place when the list has focus).
    pub fn sidebar_place(&self) -> Place {
        self.place
    }

    /// Open to-dos per list, for the sidebar badges.
    pub fn counts(&self) -> Vec<(ListId, usize)> {
        ListId::ALL.iter().map(|l| (*l, open_count(&self.world, *l, &self.ctx))).collect()
    }

    // ----- loading -----

    fn reload(&mut self, now: DateTime<Local>) -> Result<()> {
        let previous = self.select_id.take().or_else(|| self.selected_task().map(|t| t.id));
        let today = now.date_naive();
        self.store.run_repeats(today, now.timestamp())?;
        self.store.promote_due(today, now.timestamp())?;
        if let Some(notify) = &self.notifier {
            crate::notify::deliver(&self.store, &self.config, now.naive_local(), |title, body| notify(title, body))?;
        }
        self.reload_world()?;

        let manual: Option<i64> = self.store.get_setting(MANUAL_LOG_KEY)?.and_then(|v| v.parse().ok());
        let midnight = today
            .and_hms_opt(0, 0, 0)
            .and_then(|m| m.and_local_timezone(Local).earliest())
            .map_or(now.timestamp(), |m| m.timestamp());
        let cutoff = log_cutoff(self.config.logbook, now.timestamp(), midnight, manual).max(manual.unwrap_or(i64::MIN));
        self.seen_version = self.store.data_version()?;
        self.seen_minute = now.timestamp().div_euclid(60);
        self.ctx = Ctx { today, now: now.timestamp(), log_cutoff: cutoff };
        self.offset = *now.offset();
        self.sidebar = sidebar_entries(&self.world, &self.ctx);

        if !self.place_exists(self.place) {
            self.place = Place::List(ListId::Today);
            self.cursor = 0;
        }
        let history = std::mem::take(&mut self.history);
        self.history = history.into_iter().filter(|p| self.world_has(*p)).collect();
        self.holidays = match &self.config.holidays {
            Some(country) => self.store.holidays_between(country, today - chrono::Duration::days(7), today + chrono::Duration::days(450))?,
            None => Vec::new(),
        };
        self.view = View::build(self.place, &self.world, &self.ctx, self.offset, &self.filter, self.tag_filter, &self.holidays);
        // Marks follow the rows: a row that left the view is no longer marked.
        let shown: Vec<i64> =
            self.view.rows.iter().filter_map(|r| if let Row::Task(t, _) = r { Some(t.id) } else { None }).collect();
        self.marked.retain(|id| shown.contains(id));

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

    fn world_has(&self, place: Place) -> bool {
        match place {
            Place::List(_) => true,
            Place::Project(id) => self.world.task(id).is_some_and(|t| t.kind == Kind::Project),
            Place::Area(id) => self.world.area(id).is_some(),
        }
    }

    fn place_exists(&self, place: Place) -> bool {
        self.world_has(place)
    }

    // ----- navigation -----

    fn sidebar_places(&self) -> Vec<Place> {
        self.sidebar
            .iter()
            .filter_map(|e| match e {
                SidebarEntry::Place(p, _) => Some(*p),
                SidebarEntry::Spacer => None,
            })
            .collect()
    }

    /// Shows `place`; `remember` pushes the current place for Backspace.
    fn show_place(&mut self, place: Place, remember: bool) {
        if self.place == place {
            return;
        }
        self.marked.clear();
        if remember {
            self.history.push(self.place);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
        self.place = place;
        self.cursor = 0;
        self.filter.clear();
        self.tag_filter = None;
        self.view = View::build(place, &self.world, &self.ctx, self.offset, &self.filter, self.tag_filter, &self.holidays);
    }

    fn go_back(&mut self) {
        while let Some(previous) = self.history.pop() {
            if self.world_has(previous) {
                self.show_place(previous, false);
                return;
            }
        }
    }

    fn move_sidebar(&mut self, action: Action) {
        let places = self.sidebar_places();
        let current = places.iter().position(|p| *p == self.place).unwrap_or(0);
        let next = match action {
            Action::Up => current.saturating_sub(1),
            Action::Down => (current + 1).min(places.len() - 1),
            Action::Top => 0,
            _ => places.len() - 1,
        };
        self.show_place(places[next], false);
    }

    fn move_cursor(&mut self, action: Action) {
        if self.focus == Focus::Sidebar {
            self.move_sidebar(action);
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

    // ----- input -----

    fn on_key(&mut self, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        match mode {
            Mode::Normal => self.on_normal_key(key, now),
            Mode::Keys(mut picker) => {
                // `?` closes it again; everything else goes to the list.
                if key.code == KeyCode::Char('?') {
                    return Ok(());
                }
                match picker.handle(key) {
                    // A dim key says why it does nothing here, and the list stays open.
                    PickOutcome::Chosen(PickValue::Action(Some(action))) => match self.unavailable(action) {
                        Some(why) => {
                            self.status = Some(why.to_string());
                            self.mode = Mode::Keys(picker);
                            Ok(())
                        }
                        None => self.perform(action, now),
                    },
                    PickOutcome::Cancel => Ok(()),
                    _ => {
                        self.mode = Mode::Keys(picker);
                        Ok(())
                    }
                }
            }
            Mode::Settings(cursor) => self.on_settings_key(cursor, key),
            Mode::Sync(cursor) => self.on_sync_key(cursor, key, now),
            Mode::SyncQuestion(question) => self.on_sync_question_key(question, key, now),
            Mode::HolidayPrompt => {
                match key.code {
                    KeyCode::Enter | KeyCode::Char('y' | 'p') => self.open_country_picker(),
                    KeyCode::Char('d') => {
                        self.config.holiday_prompt = false;
                        self.save_config();
                    }
                    KeyCode::Char('n') | KeyCode::Esc => {}
                    _ => self.mode = Mode::HolidayPrompt,
                }
                Ok(())
            }
            Mode::Links(mut picker) => {
                match picker.handle(key) {
                    PickOutcome::Continue => self.mode = Mode::Links(picker),
                    PickOutcome::Chosen(PickValue::Link(i)) => self.open_url = self.link_choices.get(i).cloned(),
                    PickOutcome::Chosen(_) | PickOutcome::Cancel => {}
                }
                Ok(())
            }
            Mode::Countries(mut picker) => {
                match picker.handle(key) {
                    PickOutcome::Continue => self.mode = Mode::Countries(picker),
                    PickOutcome::Chosen(PickValue::Country(choice)) => self.choose_country(choice),
                    PickOutcome::Chosen(_) | PickOutcome::Cancel => {}
                }
                Ok(())
            }
            Mode::Confirm(kind) => {
                if matches!(key.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter) {
                    self.confirm(kind, now)?;
                }
                self.pending_paste = None;
                Ok(())
            }
            Mode::EditTitle(mut editor, target) => {
                // The question waits for Enter; Esc goes back to the line, any other key is typed.
                if std::mem::take(&mut self.asking) {
                    match key.code {
                        KeyCode::Enter => return self.submit_title(editor.text().trim(), target, now),
                        KeyCode::Esc => {
                            self.mode = Mode::EditTitle(editor, target);
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                // A typed or changed line survives one Esc; the second discards it.
                if key.code == KeyCode::Esc {
                    let changed = match target {
                        Target::New { .. } => !editor.text().trim().is_empty(),
                        Target::Existing(id) => self.world.task(id).is_none_or(|t| t.title != editor.text()),
                    };
                    if changed && !std::mem::take(&mut self.discard_armed) {
                        self.discard_armed = true;
                        self.status = Some("Esc again discards · Enter saves".to_string());
                        self.mode = Mode::EditTitle(editor, target);
                        return Ok(());
                    }
                } else {
                    self.discard_armed = false;
                }
                if key.code == KeyCode::Tab && matches!(target, Target::New { .. }) {
                    self.complete_marker(&mut editor);
                    self.mode = Mode::EditTitle(editor, target);
                    return Ok(());
                }
                self.tab_cycle = None;
                match editor.handle(key) {
                    EditOutcome::Continue => {
                        self.mode = Mode::EditTitle(editor, target);
                        Ok(())
                    }
                    EditOutcome::Cancel => Ok(()),
                    EditOutcome::Submit(text) if matches!(target, Target::New { .. }) && !self.parse_title(&text).new_names.is_empty() => {
                        self.asking = true;
                        self.mode = Mode::EditTitle(editor, target);
                        Ok(())
                    }
                    EditOutcome::Submit(text) => self.submit_title(text.trim(), target, now),
                }
            }
            Mode::EditNotes(area, id)
                if key.code == KeyCode::Char('o') && key.modifiers.contains(ratatui::crossterm::event::KeyModifiers::CONTROL) =>
            {
                self.external_edit = Some(area.text().to_string());
                self.mode = Mode::EditNotes(area, id);
                Ok(())
            }
            Mode::EditNotes(mut area, id) => match area.handle(key) {
                EditOutcome::Continue => {
                    if area.discard_armed() {
                        self.status = Some("Esc again discards your changes · Ctrl-S saves".to_string());
                    }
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
                EditOutcome::Submit(text) => match title::schedule(&text, self.ctx.today, self.config.date_order) {
                    Ok(schedule) => {
                        for target in self.targets(id) {
                            self.apply_schedule(target, &schedule, now)?;
                        }
                        Ok(())
                    }
                    Err(message) => {
                        self.status = Some(message);
                        self.mode = Mode::When(editor, id);
                        Ok(())
                    }
                },
            },
            Mode::Repeat(mut editor, id) => match editor.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::Repeat(editor, id);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => match repeat::parse_rule(&text) {
                    Ok(rule) => {
                        self.store.set_repeat(id, rule.as_ref(), self.ctx.today, now.timestamp())?;
                        self.status = Some(match &rule {
                            Some(rule) => format!("Repeats: {}", repeat::describe(rule)),
                            None => "Stopped repeating".to_string(),
                        });
                        Ok(())
                    }
                    Err(message) => {
                        self.status = Some(message);
                        self.mode = Mode::Repeat(editor, id);
                        Ok(())
                    }
                },
            },
            Mode::Deadline(mut editor, id) => match editor.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::Deadline(editor, id);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => {
                    let trimmed = text.trim().to_lowercase();
                    if trimmed.is_empty() || trimmed == "none" {
                        for target in self.targets(id) {
                            self.store.set_deadline(target, None, now.timestamp())?;
                        }
                        return Ok(());
                    }
                    let day = match parse_when(&text, self.ctx.today, self.config.date_order) {
                        Ok(When::Date(d)) => Ok(d),
                        Ok(When::Today) => Ok(self.ctx.today),
                        Ok(_) => Err("A deadline needs a date (e.g. fri, oct 20, +3d)".to_string()),
                        Err(e) => Err(e),
                    };
                    match day {
                        Ok(d) => {
                            for target in self.targets(id) {
                                self.store.set_deadline(target, Some(d), now.timestamp())?;
                            }
                            Ok(())
                        }
                        Err(message) => {
                            self.status = Some(message);
                            self.mode = Mode::Deadline(editor, id);
                            Ok(())
                        }
                    }
                }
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
            Mode::Prompt(PromptKind::SyncFolder, mut editor) if key.code == KeyCode::Tab => {
                sync_ui::complete_folder(&mut editor);
                self.mode = Mode::Prompt(PromptKind::SyncFolder, editor);
                Ok(())
            }
            Mode::Prompt(kind, mut editor) => match editor.handle(key) {
                EditOutcome::Continue => {
                    self.mode = Mode::Prompt(kind, editor);
                    Ok(())
                }
                EditOutcome::Cancel => Ok(()),
                EditOutcome::Submit(text) => self.submit_prompt(kind, if kind.is_secret() { &text } else { text.trim() }, now),
            },
            Mode::TagPick(mut picker) => {
                match picker.handle(key) {
                    PickOutcome::Continue => self.mode = Mode::TagPick(picker),
                    PickOutcome::Cancel => {}
                    PickOutcome::Chosen(PickValue::Tag(tag)) => {
                        self.tag_filter = tag;
                        self.cursor = 0;
                    }
                    PickOutcome::Chosen(_) => {}
                }
                Ok(())
            }
            Mode::Checklist(state) => self.on_checklist_key(state, key),
            Mode::Search(mut picker) => {
                match picker.handle(key) {
                    PickOutcome::Continue => self.mode = Mode::Search(picker),
                    PickOutcome::Chosen(PickValue::Goto(place, task)) => {
                        self.show_place(place, true);
                        self.focus = Focus::List;
                        self.select_id = task;
                    }
                    // A tag filters the list you're in, as `#` does.
                    PickOutcome::Chosen(PickValue::Tag(tag)) => {
                        self.tag_filter = tag;
                        self.cursor = 0;
                        self.focus = Focus::List;
                    }
                    _ => {}
                }
                Ok(())
            }
            Mode::Move(mut picker, id) => match picker.handle(key) {
                PickOutcome::Continue => {
                    self.mode = Mode::Move(picker, id);
                    Ok(())
                }
                PickOutcome::Cancel => Ok(()),
                PickOutcome::Chosen(value) => {
                    let label = picker.matches().get(picker.selected).map(|m| m.item.label.clone()).unwrap_or_default();
                    if let PickValue::Destination(destination) = value {
                        // The picker offers what fits the cursor's kind; marked rows of another kind stay.
                        let kind = self.world.task(id).map(|t| t.kind);
                        for target in self.targets(id) {
                            if self.world.task(target).map(|t| t.kind) == kind {
                                self.store.move_task(target, destination, now.timestamp())?;
                            }
                        }
                        self.status = Some(format!("Moved to {label}"));
                    }
                    Ok(())
                }
            },
        }
    }

    /// Keys in the settings popup: j/k move, l/h (or Enter/Space) change the value, Esc closes.
    /// Every change applies at once and is saved.
    fn on_settings_key(&mut self, cursor: usize, key: KeyEvent) -> Result<()> {
        use settings::{change, ROWS};
        let last = ROWS.len() - 1;
        let forward = match key.code {
            KeyCode::Esc | KeyCode::Char('q' | ',') => return Ok(()),
            KeyCode::Char('j') | KeyCode::Down => {
                self.mode = Mode::Settings((cursor + 1).min(last));
                return Ok(());
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.mode = Mode::Settings(cursor.saturating_sub(1));
                return Ok(());
            }
            KeyCode::Char('l' | ' ') | KeyCode::Right | KeyCode::Enter => true,
            KeyCode::Char('h') | KeyCode::Left => false,
            _ => {
                self.mode = Mode::Settings(cursor);
                return Ok(());
            }
        };
        self.mode = Mode::Settings(cursor);
        let row = ROWS[cursor.min(last)];
        if row == settings::Row::Holidays {
            self.open_country_picker();
            return Ok(());
        }
        if row == settings::Row::Sync {
            self.open_sync();
            return Ok(());
        }
        let themes: Vec<String> = crate::theme::installed_themes().into_iter().map(|(name, _)| name).collect();
        change(row, &mut self.config, forward, &themes);
        if row == settings::Row::Theme {
            self.palettes = None;
            let (theme, warning) = Theme::load_choice(self.config.theme.as_deref());
            self.theme = theme;
            self.status = warning;
        }
        self.save_config();
        Ok(())
    }

    /// Tab after `+ki`: replace the marker with the first matching name; Tab again cycles.
    fn complete_marker(&mut self, editor: &mut LineEditor) {
        let before = editor.before_cursor();
        if let Some((start, choices, shown)) = self.tab_cycle.take()
            && before.get(start..) == Some(choices[shown].as_str())
        {
            let next = (shown + 1) % choices.len();
            editor.replace_before_cursor(start, &choices[next]);
            self.tab_cycle = Some((start, choices, next));
            return;
        }
        let start = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
        let choices = title::completions(&before[start..], &Places::from_world(&self.world));
        if let Some(first) = choices.first() {
            editor.replace_before_cursor(start, first);
            self.tab_cycle = Some((start, choices, 0));
            return;
        }
        // Nothing to complete here: take a did-you-mean name instead.
        let parsed = self.parse_title(editor.text());
        if let Some((new, (name, range))) = parsed.new_names.iter().find_map(|n| n.suggestion.clone().map(|s| (n, s))) {
            let sigil = match new.kind {
                title::SpanKind::Area => '%',
                title::SpanKind::Tag => '#',
                _ => '+',
            };
            editor.replace_range(range, &format!("{sigil}{name}"));
        }
    }

    /// Pasted text goes into whatever is being typed; it is never read as keys.
    fn on_paste(&mut self, text: &str) {
        // A changed line is asked about again.
        self.asking = false;
        match &mut self.mode {
            Mode::EditTitle(editor, _)
            | Mode::When(editor, _)
            | Mode::Deadline(editor, _)
            | Mode::Repeat(editor, _)
            | Mode::Prompt(_, editor) => editor.paste(text),
            Mode::Filter(editor) => {
                editor.paste(text);
                self.filter = editor.text().to_string();
            }
            Mode::EditNotes(area, _) => area.paste(text),
            Mode::Move(picker, _)
            | Mode::TagPick(picker)
            | Mode::Search(picker)
            | Mode::Countries(picker)
            | Mode::Links(picker) => {
                picker.query.paste(text);
                picker.selected = 0;
            }
            Mode::Checklist(state) => {
                if let Some((editor, _)) = &mut state.edit {
                    editor.paste(text);
                }
            }
            Mode::Keys(picker) => {
                picker.query.paste(text);
                picker.selected = 0;
            }
            Mode::Normal | Mode::Confirm(_) | Mode::Settings(_) | Mode::HolidayPrompt | Mode::Sync(_) | Mode::SyncQuestion(_) => {}
        }
    }

    fn on_normal_key(&mut self, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        match action_for(key) {
            Some(action) => self.perform(action, now),
            None => Ok(()),
        }
    }

    /// The keys list: every key, the ones that apply here first and the others dim.
    fn keys_picker(&self) -> Picker {
        let mut rows: Vec<PickItem> = crate::keymap::KEYS
            .iter()
            .map(|row| {
                let mut item = PickItem::new(format!("{:<12}{}", row.keys, row.what), "", PickValue::Action(row.action));
                item.muted = row.action.is_some_and(|action| self.unavailable(action).is_some());
                item
            })
            .collect();
        rows.sort_by_key(|item| item.muted);
        Picker::new("Keys", rows)
    }

    /// Why an action does nothing where you are, if it doesn't (the keys list dims it and says so).
    fn unavailable(&self, action: Action) -> Option<&'static str> {
        const SELECT: &str = "Select a to-do first";
        const NOT_HERE: &str = "Not in the Logbook or Trash";
        let selected = self.selected_task();
        let (in_logbook, in_trash) = (self.place == Place::List(ListId::Logbook), self.place == Place::List(ListId::Trash));
        // From the sidebar, i and d rename and delete the project or area you're on.
        let sidebar_item = self.focus == Focus::Sidebar && matches!(self.place, Place::Area(_) | Place::Project(_));
        match action {
            Action::EditTitle | Action::Trash if sidebar_item => None,
            Action::Complete
            | Action::Cancel
            | Action::When(_)
            | Action::WhenPrompt
            | Action::Deadline
            | Action::Repeat
            | Action::EditTags
            | Action::EditTitle
            | Action::EditNotes
            | Action::Checklist
            | Action::Move
            | Action::Mark
            | Action::ExtendDown
            | Action::ExtendUp
            | Action::Trash => match () {
                _ if in_trash => Some("In the Trash: restore it first (r)"),
                _ if selected.is_none() => Some(SELECT),
                _ => None,
            },
            Action::MoveUp | Action::MoveDown if in_trash || in_logbook => Some(NOT_HERE),
            Action::MoveUp | Action::MoveDown => selected.is_none().then_some(SELECT),
            Action::OpenLinks => match selected {
                None => Some(SELECT),
                Some(task) if crate::links::find(&task.notes).is_empty() => Some("No links in its notes"),
                Some(_) => None,
            },
            Action::Restore | Action::EmptyTrash if !in_trash => Some("Only in the Trash"),
            Action::Restore => selected.is_none().then_some(SELECT),
            Action::NewBelow | Action::NewAbove => (in_trash || in_logbook).then_some(NOT_HERE),
            Action::NewHeading => (!matches!(self.place, Place::Project(_))).then_some("Only in a project"),
            _ => None,
        }
    }

    /// Runs a normal-mode action, from its key or from the keys list.
    fn perform(&mut self, action: Action, now: DateTime<Local>) -> Result<()> {
        let ts = now.timestamp();
        if self.focus == Focus::Sidebar
            && let Some(done) = self.on_sidebar_action(action, now)?
        {
            return Ok(done);
        }
        match action {
            Action::Quit => self.quit = true,
            Action::Help => self.mode = Mode::Keys(self.keys_picker()),
            Action::FocusSidebar => self.focus = Focus::Sidebar,
            Action::FocusList => self.focus = Focus::List,
            Action::ToggleFocus => {
                self.focus = if self.focus == Focus::List { Focus::Sidebar } else { Focus::List };
            }
            Action::Jump(list) => {
                self.show_place(Place::List(list), true);
                self.focus = Focus::List;
            }
            Action::Back => self.go_back(),
            Action::Up | Action::Down | Action::Top | Action::Bottom => self.move_cursor(action),
            Action::Filter => self.mode = Mode::Filter(LineEditor::new(&self.filter)),
            Action::ClearFilter if !self.marked.is_empty() => self.marked.clear(),
            Action::ClearFilter => {
                self.filter.clear();
                self.tag_filter = None;
            }
            Action::Mark => self.toggle_mark(),
            Action::ExtendDown | Action::ExtendUp => {
                self.focus = Focus::List;
                self.mark_selected();
                self.move_cursor(if action == Action::ExtendDown { Action::Down } else { Action::Up });
                self.mark_selected();
            }
            Action::Complete
            | Action::Cancel
            | Action::When(_)
            | Action::WhenPrompt
            | Action::Deadline
            | Action::Trash
            | Action::Restore
            | Action::Move
            | Action::EditTags
                if !self.marked.is_empty() =>
            {
                self.on_marked_action(action, now)?
            }
            Action::TagFilter => {
                let mut items = vec![PickItem::new("All to-dos", "", PickValue::Tag(None))];
                items.extend(self.world.tags.iter().map(|t| PickItem::new(format!("#{}", t.title), "", PickValue::Tag(Some(t.id)))));
                self.mode = Mode::TagPick(Picker::new("Filter by tag", items));
            }
            Action::Open => self.open_selected(now)?,
            Action::NewBelow | Action::NewAbove => {
                if matches!(self.place, Place::List(ListId::Logbook | ListId::Trash)) {
                    self.status = Some(format!("Can't add to-dos to {}", self.place_title(self.place)));
                } else {
                    self.focus = Focus::List;
                    self.mode = Mode::EditTitle(LineEditor::new(""), Target::New { above: action == Action::NewAbove });
                }
            }
            Action::NewProject => {
                let area = match self.place {
                    Place::Area(id) => Some(id),
                    Place::Project(id) => self.world.task(id).and_then(|p| p.area),
                    Place::List(_) => None,
                };
                self.mode = Mode::Prompt(PromptKind::NewProject { area }, LineEditor::new(""));
            }
            Action::NewArea => self.mode = Mode::Prompt(PromptKind::NewArea, LineEditor::new("")),
            Action::Search => self.mode = Mode::Search(self.search_picker()),
            Action::Settings => self.mode = Mode::Settings(0),
            Action::OpenLinks => self.open_links(),
            Action::NewHeading => match self.place {
                Place::Project(project) => {
                    self.mode = Mode::Prompt(PromptKind::NewHeading { project }, LineEditor::new(""));
                }
                _ => self.status = Some("Open a project to add headings".to_string()),
            },
            Action::LogNow => {
                self.store.set_setting(MANUAL_LOG_KEY, &ts.to_string())?;
                self.status = Some("Moved completed to-dos to the Logbook".to_string());
            }
            Action::EmptyTrash if self.place != Place::List(ListId::Trash) => {
                self.status = Some("E empties the Trash; open it with 7".to_string());
            }
            Action::EmptyTrash => {
                self.mode = Mode::Confirm(ConfirmKind::EmptyTrash);
                self.status = Some("Empty Trash permanently? (y/n)".to_string());
            }
            _ => {
                if let Some(task) = self.selected_item() {
                    self.on_task_action(action, task, now)?;
                }
            }
        }
        Ok(())
    }

    /// Sidebar-specific meaning of a few keys; `None` lets the normal handling run.
    fn on_sidebar_action(&mut self, action: Action, now: DateTime<Local>) -> Result<Option<()>> {
        let ts = now.timestamp();
        match (action, self.place) {
            (Action::Open, _) => self.focus = Focus::List,
            (Action::EditTitle, Place::Area(id)) => {
                let title = self.place_title(Place::Area(id));
                self.mode = Mode::Prompt(PromptKind::RenameArea(id), LineEditor::new(&title));
            }
            (Action::EditTitle, Place::Project(id)) => {
                let title = self.place_title(Place::Project(id));
                self.mode = Mode::EditTitle(LineEditor::new(&title), Target::Existing(id));
            }
            (Action::Trash, Place::Area(id)) => {
                self.mode = Mode::Confirm(ConfirmKind::DeleteArea(id));
                self.status = Some(format!(
                    "Delete area \"{}\"? Its projects and to-dos go to the Trash. (y/n)",
                    self.place_title(Place::Area(id))
                ));
            }
            (Action::Trash, Place::Project(id)) => self.store.set_trashed(id, true, ts)?,
            (Action::EditTitle | Action::Trash, Place::List(_)) => {}
            _ => return Ok(None),
        }
        Ok(Some(()))
    }

    fn open_selected(&mut self, now: DateTime<Local>) -> Result<()> {
        let Some(row) = self.selected_row().cloned() else { return Ok(()) };
        match row {
            Row::Header(_, SectionKey::Project(id)) => self.show_place(Place::Project(id), true),
            Row::Header(_, SectionKey::Area(id)) => self.show_place(Place::Area(id), true),
            Row::Task(task, _) if task.kind == Kind::Project => self.show_place(Place::Project(task.id), true),
            _ => {
                if let Some(task) = self.selected_item() {
                    self.on_task_action(Action::EditTitle, task, now)?;
                }
            }
        }
        Ok(())
    }

    fn on_task_action(&mut self, action: Action, task: Task, now: DateTime<Local>) -> Result<()> {
        let ts = now.timestamp();
        let heading = task.kind == Kind::Heading;
        if task.is_template() {
            // Repeat templates only take title, notes and rule edits; trashing stops the repeat.
            return match action {
                Action::EditTitle => {
                    self.mode = Mode::EditTitle(LineEditor::new(&task.title), Target::Existing(task.id));
                    Ok(())
                }
                Action::EditNotes => {
                    self.mode = Mode::EditNotes(TextArea::new(&task.notes), task.id);
                    Ok(())
                }
                Action::Repeat => {
                    let rule = task.repeat_rule.clone().unwrap_or_default();
                    self.mode = Mode::Repeat(LineEditor::new(&rule), task.id);
                    Ok(())
                }
                Action::Trash => {
                    self.store.set_repeat(task.id, None, self.ctx.today, ts)?;
                    self.status = Some("Stopped repeating".to_string());
                    Ok(())
                }
                _ => Ok(()),
            };
        }
        match action {
            Action::Complete | Action::Cancel if heading => {}
            Action::Complete | Action::Cancel => {
                let target = if action == Action::Complete { Status::Completed } else { Status::Canceled };
                let next = if task.status == target { Status::Open } else { target };
                self.change_status(&task, next, ts)?;
            }
            Action::When(_) | Action::WhenPrompt if heading => {}
            Action::When(_) if task.trashed => self.status = Some("Restore it first (r)".to_string()),
            Action::When(when) => self.apply_when(task.id, when, now)?,
            Action::WhenPrompt => self.mode = Mode::When(LineEditor::new(""), task.id),
            Action::EditTags if !heading => {
                let current: Vec<String> = self.world.tags_of(task.id).iter().map(|t| t.title.clone()).collect();
                self.mode = Mode::Prompt(PromptKind::Tags(task.id), LineEditor::new(&current.join(", ")));
            }
            Action::Checklist if task.kind == Kind::Todo => {
                self.mode = Mode::Checklist(ChecklistState { task: task.id, cursor: 0, edit: None });
            }
            Action::Repeat if task.kind == Kind::Todo => {
                let rule = task.repeat_template.and_then(|t| self.world.task(t)).and_then(|t| t.repeat_rule.clone());
                self.mode = Mode::Repeat(LineEditor::new(&rule.unwrap_or_default()), task.id);
            }
            Action::Deadline => {
                let current = task.deadline.map(|d| format_date(d, self.config.date_order)).unwrap_or_default();
                self.mode = Mode::Deadline(LineEditor::new(&current), task.id);
            }
            Action::EditTitle => self.mode = Mode::EditTitle(LineEditor::new(&task.title), Target::Existing(task.id)),
            Action::EditNotes if !heading => self.mode = Mode::EditNotes(TextArea::new(&task.notes), task.id),
            Action::Trash if heading => self.store.delete_heading(task.id, ts)?,
            Action::Trash if !task.trashed => self.store.set_trashed(task.id, true, ts)?,
            Action::Restore if task.trashed => self.store.set_trashed(task.id, false, ts)?,
            Action::MoveUp | Action::MoveDown if !heading => self.move_task(&task, action == Action::MoveUp)?,
            Action::Move if !heading => self.mode = Mode::Move(self.move_picker(&task), task.id),
            _ => {}
        }
        Ok(())
    }

    /// Projects with open to-dos ask before closing them all; everything else changes directly.
    fn change_status(&mut self, task: &Task, status: Status, ts: i64) -> Result<()> {
        if task.kind == Kind::Project && status != Status::Open {
            let open = self.world.children(task.id).iter().filter(|t| t.status == Status::Open && !t.trashed).count();
            if open > 0 {
                let verb = if status == Status::Completed { "Complete" } else { "Cancel" };
                self.mode = Mode::Confirm(ConfirmKind::CloseProject { id: task.id, status });
                self.status = Some(format!(
                    "{verb} \"{}\" and its {open} open to-do{}? (y/n)",
                    task.title,
                    if open == 1 { "" } else { "s" }
                ));
                return Ok(());
            }
            self.store.set_status_with_children(task.id, status, ts)?;
            return Ok(());
        }
        self.store.set_status(task.id, status, ts)?;
        if status != Status::Open && task.repeat_template.is_some() {
            self.store.on_completed(task.id, self.ctx.today, ts)?;
        }
        Ok(())
    }

    fn confirm(&mut self, kind: ConfirmKind, now: DateTime<Local>) -> Result<()> {
        let ts = now.timestamp();
        match kind {
            ConfirmKind::CreateForPaste => {
                if let Some(text) = self.pending_paste.take() {
                    self.paste_todos(&text, now, true)?;
                }
            }
            ConfirmKind::EmptyTrash => {
                let deleted = self.store.empty_trash()?;
                self.status = Some(format!("Deleted {deleted} item{}", if deleted == 1 { "" } else { "s" }));
            }
            ConfirmKind::CloseProject { id, status } => {
                self.store.set_status_with_children(id, status, ts)?;
            }
            ConfirmKind::DeleteArea(id) => {
                self.store.delete_area(id, ts)?;
                if self.place == Place::Area(id) {
                    self.place = Place::List(ListId::Today);
                    self.cursor = 0;
                }
            }
        }
        Ok(())
    }

    fn submit_prompt(&mut self, kind: PromptKind, text: &str, now: DateTime<Local>) -> Result<()> {
        if matches!(
            kind,
            PromptKind::SyncFolder | PromptKind::SyncPassphrase | PromptKind::SyncPassphraseAgain | PromptKind::SyncName | PromptKind::SyncNewPassphrase
        ) {
            // A passphrase is used as typed (spaces count); other answers are trimmed.
            return self.submit_sync_prompt(kind, if kind.is_secret() { text } else { text.trim() }, now);
        }
        if let PromptKind::Tags(task) = kind {
            let names: Vec<String> = text.split(',').map(|n| n.trim().to_string()).collect();
            for id in self.targets(task) {
                self.store.set_task_tags(id, &names)?;
            }
            return Ok(());
        }
        if text.is_empty() {
            return Ok(());
        }
        let ts = now.timestamp();
        match kind {
            PromptKind::NewProject { area } => {
                let index = self.next_index(|t| t.kind == Kind::Project && t.area == area);
                let id = self.store.insert(NewTask {
                    kind: Kind::Project,
                    title: text.to_string(),
                    area,
                    start: Start::Anytime,
                    index,
                    now: ts,
                    ..NewTask::default()
                })?;
                self.reload_world()?;
                self.show_place(Place::Project(id), true);
                self.focus = Focus::List;
            }
            PromptKind::NewArea => {
                let id = self.store.insert_area(text)?;
                self.reload_world()?;
                self.show_place(Place::Area(id), true);
                self.focus = Focus::List;
            }
            PromptKind::NewHeading { project } => {
                let index = self.next_index(|t| t.project == Some(project));
                self.store.insert(NewTask {
                    kind: Kind::Heading,
                    title: text.to_string(),
                    project: Some(project),
                    start: Start::Anytime,
                    index,
                    now: ts,
                    ..NewTask::default()
                })?;
            }
            PromptKind::RenameArea(id) => self.store.rename_area(id, text)?,
            PromptKind::Tags(_) => unreachable!("tags are submitted before the empty check"),
            PromptKind::SyncFolder
            | PromptKind::SyncPassphrase
            | PromptKind::SyncPassphraseAgain
            | PromptKind::SyncName
            | PromptKind::SyncNewPassphrase => unreachable!("sync prompts are submitted first"),
        }
        Ok(())
    }

    fn on_checklist_key(&mut self, mut state: ChecklistState, key: KeyEvent) -> Result<()> {
        let items: Vec<i64> = self.world.checklist(state.task).iter().map(|i| i.id).collect();
        if let Some((mut editor, item)) = state.edit.take() {
            match editor.handle(key) {
                EditOutcome::Continue => state.edit = Some((editor, item)),
                EditOutcome::Cancel => {}
                EditOutcome::Submit(text) => {
                    let text = text.trim();
                    match (item, text.is_empty()) {
                        (_, true) => {}
                        (Some(id), false) => self.store.rename_checklist_item(id, text)?,
                        (None, false) => {
                            self.store.add_checklist_item(state.task, text)?;
                            state.cursor = items.len();
                            // Keep going: Enter on an empty line ends entry.
                            state.edit = Some((LineEditor::new(""), None));
                        }
                    }
                }
            }
            self.mode = Mode::Checklist(state);
            return Ok(());
        }
        let selected = items.get(state.cursor).copied();
        let last = items.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
            KeyCode::Char('j') | KeyCode::Down => state.cursor = (state.cursor + 1).min(last),
            KeyCode::Char('k') | KeyCode::Up => state.cursor = state.cursor.saturating_sub(1),
            KeyCode::Char('n' | 'o') => state.edit = Some((LineEditor::new(""), None)),
            KeyCode::Char('x' | ' ') => {
                if let Some(id) = selected {
                    let done = self.world.checklist(state.task).iter().any(|i| i.id == id && i.done);
                    self.store.set_checklist_done(id, !done)?;
                }
            }
            KeyCode::Char('i') | KeyCode::Enter => {
                if let Some(item) = self.world.checklist(state.task).into_iter().find(|i| Some(i.id) == selected) {
                    state.edit = Some((LineEditor::new(&item.title), Some(item.id)));
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(id) = selected {
                    self.store.delete_checklist_item(id)?;
                    state.cursor = state.cursor.min(items.len().saturating_sub(2));
                }
            }
            KeyCode::Char(c @ ('J' | 'K')) => {
                let other = if c == 'K' { state.cursor.checked_sub(1) } else { Some(state.cursor + 1).filter(|&p| p < items.len()) };
                if let Some(other) = other {
                    let mut ids = items.clone();
                    ids.swap(state.cursor, other);
                    self.store.reorder_checklist(&ids)?;
                    state.cursor = other;
                }
            }
            _ => {}
        }
        self.mode = Mode::Checklist(state);
        Ok(())
    }

    fn reload_world(&mut self) -> Result<()> {
        self.world = World::new(self.store.all_tasks()?, self.store.all_areas()?)
            .with_tags(self.store.all_tags()?, self.store.task_tag_links()?)
            .with_checklists(self.store.all_checklist_items()?);
        Ok(())
    }

    /// Manual position after every task matching `sibling`.
    fn next_index(&self, sibling: impl Fn(&Task) -> bool) -> i64 {
        self.world.tasks.iter().filter(|t| sibling(t)).map(|t| t.index).max().map_or(0, |m| m + INDEX_STEP)
    }

    /// Where a task lives: its project, its area, or the first list that shows it. Logged to-dos
    /// live in the Logbook (projects hide them).
    fn home_of(&self, task: &Task) -> Place {
        if task.kind == Kind::Project {
            return Place::Project(task.id);
        }
        if crate::domain::rules::in_list(task, ListId::Logbook, &self.world, &self.ctx) {
            return Place::List(ListId::Logbook);
        }
        if let Some(project) = self.world.project_of(task) {
            return Place::Project(project.id);
        }
        if let Some(area) = task.area {
            return Place::Area(area);
        }
        [ListId::Today, ListId::Inbox, ListId::Upcoming, ListId::Anytime, ListId::Someday, ListId::Logbook]
            .into_iter()
            .find(|l| crate::domain::rules::in_list(task, *l, &self.world, &self.ctx))
            .map_or(Place::List(ListId::Anytime), Place::List)
    }

    /// `F`: everything you can go to — the lists, to-dos and projects, areas, tags — each saying
    /// where it lives and when.
    fn search_picker(&self) -> Picker {
        let mut items: Vec<PickItem> =
            ListId::ALL.iter().map(|&list| PickItem::new(self.place_title(Place::List(list)), "List", PickValue::Goto(Place::List(list), None))).collect();
        let mut tasks: Vec<&Task> = self
            .world
            .tasks
            .iter()
            .filter(|t| t.kind != Kind::Heading && !t.is_template() && !t.trashed)
            .collect();
        // Open items first, then most recently touched.
        tasks.sort_by_key(|t| (t.status != Status::Open, std::cmp::Reverse(t.modified), t.id));
        for task in tasks {
            let home = self.home_of(task);
            let mut hint = if task.kind == Kind::Project {
                match self.world.area_of(task) {
                    Some(area) => format!("Project · {}", area.title),
                    None => "Project".to_string(),
                }
            } else {
                let mut parts = vec![self.place_title(home)];
                parts.extend(self.when_words(task, home));
                parts.join(" · ")
            };
            if task.status != Status::Open {
                hint.push_str(" · done");
            }
            let select = (task.kind != Kind::Project).then_some(task.id);
            let mut item = PickItem::new(task.title.clone(), hint, PickValue::Goto(home, select));
            item.search = task.notes.clone();
            items.push(item);
        }
        items.extend(self.world.areas.iter().map(|a| PickItem::new(a.title.clone(), "Area", PickValue::Goto(Place::Area(a.id), None))));
        items.extend(self.world.tags.iter().map(|t| PickItem::new(format!("#{}", t.title), "Tag", PickValue::Tag(Some(t.id)))));
        Picker::new("Find", items)
    }

    /// When a to-do is set for, beyond what its list says: "Tomorrow at 15:00", "due Friday".
    fn when_words(&self, task: &Task, home: Place) -> Option<String> {
        let today = self.ctx.today;
        let in_today = home == Place::List(ListId::Today);
        let when = task.start_date.and_then(|day| match (day <= today && task.start == Start::Anytime, in_today) {
            (true, true) => None,
            (true, false) => Some(When::Today),
            (false, _) => Some(When::Date(day)),
        });
        let schedule = title::Schedule { when, time: when.and(task.reminder), deadline: task.deadline, repeat: None };
        let words = crate::capture::describe(&schedule, today);
        (!words.is_empty()).then_some(words)
    }

    fn move_picker(&self, task: &Task) -> Picker {
        let mut items = Vec::new();
        let item =
            |label: String, hint: &str, destination: Destination| PickItem::new(label, hint, PickValue::Destination(destination));
        let mut areas: Vec<_> = self.world.areas.iter().collect();
        areas.sort_by_key(|a| (a.index, a.uid.clone()));
        if task.kind == Kind::Project {
            items.push(item("No area".to_string(), "", Destination::NoArea));
            items.extend(areas.iter().map(|a| item(a.title.clone(), "Area", Destination::Area(a.id))));
            return Picker::new("Move project to", items);
        }
        items.push(item("Inbox".to_string(), "", Destination::Inbox));
        items.extend(areas.iter().map(|a| item(a.title.clone(), "Area", Destination::Area(a.id))));
        let mut projects: Vec<&Task> =
            self.world.tasks.iter().filter(|t| t.kind == Kind::Project && is_live(t, &self.ctx)).collect();
        projects.sort_by_key(|p| (p.index, p.created, p.uid.clone()));
        for project in projects {
            let label = match self.world.area_of(project) {
                Some(area) => format!("{} › {}", area.title, project.title),
                None => project.title.clone(),
            };
            items.push(item(label, "Project", Destination::Project(project.id)));
            for heading in self.world.headings(project.id).into_iter().filter(|h| is_live(h, &self.ctx)) {
                items.push(item(format!("{} › {}", project.title, heading.title), "Heading", Destination::Heading(heading.id)));
            }
        }
        Picker::new("Move to", items)
    }

    // ----- edits -----

    fn apply_when(&mut self, id: i64, when: When, now: DateTime<Local>) -> Result<()> {
        let mut place = placement(when, self.ctx.today);
        // Taking a deadline-due task out of Today keeps it out until the deadline changes.
        if let Some(task) = self.world.task(id)
            && crate::domain::rules::deadline_due(task, &self.ctx)
            && when != When::Today
        {
            self.store.suppress_deadline(id, now.timestamp())?;
        }
        if let Some(task) = self.world.task(id)
            && is_today(task, &self.ctx)
            && place.start == Start::Anytime
            && place.start_date.is_some()
        {
            place.to_today_top = false;
        }
        self.store.apply_placement(id, &place, now.timestamp())
    }

    /// Everything a schedule says: the When day, then reminder, deadline and repeat.
    fn apply_schedule(&mut self, id: i64, schedule: &title::Schedule, now: DateTime<Local>) -> Result<()> {
        if let Some(when) = schedule.when {
            self.apply_when(id, when, now)?;
        }
        crate::capture::apply_schedule_extras(&self.store, id, schedule, self.ctx.today, now.timestamp())
    }

    /// Tasks that share a manual order with `like` in the current place, in display order.
    fn order_group(&self, like: &Task) -> Vec<i64> {
        let same_container = |t: &Task| t.project == like.project && t.area == like.area;
        let ids = |tasks: Vec<&Task>| tasks.into_iter().map(|t| t.id).collect();
        match self.place {
            Place::List(list) => list_tasks(&self.world, list, &self.ctx)
                .into_iter()
                .filter(|t| match list {
                    ListId::Upcoming => t.start_date == like.start_date,
                    ListId::Anytime | ListId::Someday => t.kind == like.kind && same_container(t),
                    _ => true,
                })
                .map(|t| t.id)
                .collect(),
            Place::Project(project) => ids(
                self.world
                    .children(project)
                    .into_iter()
                    .filter(|t| is_live(t, &self.ctx) && t.heading == like.heading)
                    .collect(),
            ),
            Place::Area(area) => {
                let mut members: Vec<&Task> = self
                    .world
                    .tasks
                    .iter()
                    .filter(|t| t.kind == like.kind && !t.is_template() && t.area == Some(area) && is_live(t, &self.ctx))
                    .collect();
                members.sort_by_key(|t| (t.index, t.created, t.uid.clone()));
                ids(members)
            }
        }
    }

    fn order_field(&self) -> OrderField {
        if self.place == Place::List(ListId::Today) { OrderField::TodayIndex } else { OrderField::Index }
    }

    fn move_task(&mut self, task: &Task, up: bool) -> Result<()> {
        if matches!(self.place, Place::List(ListId::Logbook | ListId::Trash)) {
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
            // Today and Upcoming show timed to-dos by their time, whatever their order says.
            let timed = |id: i64| self.world.task(id).is_some_and(|t| t.reminder.is_some());
            if matches!(self.place, Place::List(ListId::Today | ListId::Upcoming)) && (timed(task.id) || timed(ids[other])) {
                self.status = Some("Timed to-dos stay in time order · w changes the time".to_string());
                return Ok(());
            }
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
        let selected = self.selected_task().cloned();
        let key = self.selected_key().cloned();
        let anchor = selected.as_ref().map(|t| t.id);
        // The line was asked about (Enter on the question), so what it names new is created.
        self.create_at(title, selected.as_ref(), key.as_ref(), anchor, above, true, now).map(|_| ())
    }

    /// Pasting in a list: one to-do per line, each after the one before, as one undo step. When
    /// the lines name new projects, areas or tags, one question for all of them comes first.
    fn paste_todos(&mut self, text: &str, now: DateTime<Local>, create_new: bool) -> Result<()> {
        if matches!(self.place, Place::List(ListId::Logbook | ListId::Trash)) {
            self.status = Some(format!("Can't add to-dos to {}", self.place_title(self.place)));
            return Ok(());
        }
        let titles = title::pasted_titles(text);
        if !create_new {
            let mut names: Vec<title::NewName> = Vec::new();
            for line in titles.iter().take(MAX_PASTED) {
                for new in self.parse_title(line).new_names {
                    if !names.iter().any(|n| n.kind == new.kind && n.name.to_lowercase() == new.name.to_lowercase()) {
                        names.push(new);
                    }
                }
            }
            if !names.is_empty() {
                self.pending_paste = Some(text.to_string());
                self.status = Some(format!("{} (y/n)", crate::capture::question(&names)));
                self.mode = Mode::Confirm(ConfirmKind::CreateForPaste);
                return Ok(());
            }
        }
        let selected = self.selected_task().cloned();
        let key = self.selected_key().cloned();
        let mut anchor = selected.as_ref().map(|t| t.id);
        let mut added = 0;
        for line in titles.iter().take(MAX_PASTED) {
            if let Some((id, in_view)) = self.create_at(line, selected.as_ref(), key.as_ref(), anchor, false, create_new, now)? {
                added += 1;
                if in_view {
                    anchor = Some(id);
                }
            }
        }
        let skipped = titles.len().saturating_sub(MAX_PASTED);
        if added == 0 && skipped == 0 {
            return Ok(());
        }
        let noun = if added == 1 { "to-do" } else { "to-dos" };
        self.status = Some(match skipped {
            0 => format!("Added {added} {noun}"),
            n => format!("Added {added} {noun} · {n} more lines skipped ({MAX_PASTED} at most)"),
        });
        self.focus = Focus::List;
        Ok(())
    }

    /// Creates a to-do from a typed line next to `anchor` (below, or `above`), in the container
    /// that `selected` and `key` stand for unless the line names one. What the line names new is
    /// created first with `create_new`, or else read as text. Returns its id and whether it joined
    /// the anchor's ordering group, or `None` when nothing was created.
    #[allow(clippy::too_many_arguments)]
    fn create_at(
        &mut self,
        title: &str,
        selected: Option<&Task>,
        key: Option<&SectionKey>,
        anchor: Option<i64>,
        above: bool,
        create_new: bool,
        now: DateTime<Local>,
    ) -> Result<Option<(i64, bool)>> {
        let today = self.ctx.today;
        let mut parsed = self.parse_title(title);
        if !parsed.new_names.is_empty() {
            if create_new && !parsed.title.is_empty() {
                crate::capture::create_names(&self.store, &parsed, now.timestamp())?;
                self.reload_world()?;
                parsed = self.parse_title(title);
            } else {
                parsed = title::parse_keeping_text(title, &Places::from_world(&self.world), today, self.config.date_order);
            }
        }
        let title = parsed.title.as_str();
        if title.is_empty() {
            return Ok(None);
        }
        let mut new = NewTask { title: title.to_string(), now: now.timestamp(), ..NewTask::default() };
        let container_from_key = |new: &mut NewTask| match key {
            Some(SectionKey::Project(p)) => new.project = Some(*p),
            Some(SectionKey::Area(a)) => new.area = Some(*a),
            _ => {}
        };
        match self.place {
            Place::List(ListId::Inbox) => new.start = Start::Inbox,
            Place::List(ListId::Today) => {
                new.start = Start::Anytime;
                new.start_date = Some(today);
            }
            Place::List(ListId::Anytime) => {
                new.start = Start::Anytime;
                container_from_key(&mut new);
            }
            Place::List(ListId::Someday) => {
                new.start = Start::Later;
                container_from_key(&mut new);
            }
            Place::List(ListId::Upcoming) => {
                let date = selected.and_then(|t| t.start_date).or(match key {
                    Some(SectionKey::Day(d)) | Some(SectionKey::Range(d, _)) => Some(*d),
                    _ => None,
                });
                new.start = Start::Later;
                new.start_date = Some(date.unwrap_or(today + chrono::Duration::days(1)));
            }
            Place::List(ListId::Logbook | ListId::Trash) => return Ok(None),
            Place::Project(project) => {
                new.start = Start::Anytime;
                new.project = Some(project);
                if let Some(SectionKey::Heading(h)) = key {
                    new.heading = Some(*h);
                }
            }
            Place::Area(area) => {
                new.start = Start::Anytime;
                new.area = Some(area);
            }
        }
        // Markers name the container outright; leaving the Inbox makes it Anytime (as `m` does).
        let marked = parsed.project.map(Place::Project).or(parsed.area.map(Place::Area));
        if marked.is_some() {
            (new.project, new.area, new.heading) = (parsed.project, parsed.area, None);
            if new.start == Start::Inbox {
                new.start = Start::Anytime;
            }
            let (project, area) = (new.project, new.area);
            new.index = self.next_index(|t| t.project == project && t.area == area && t.kind == Kind::Todo);
        }
        let id = self.store.insert(new)?;
        // In a tag-filtered list the new to-do takes the tag, so it stays in view.
        let mut tags: Vec<String> = parsed.tags.iter().filter_map(|t| self.world.tag(*t)).map(|t| t.title.clone()).collect();
        if let Some(tag) = self.tag_filter.and_then(|t| self.world.tag(t))
            && !tags.contains(&tag.title)
        {
            tags.push(tag.title.clone());
        }
        if !tags.is_empty() {
            self.store.set_task_tags(id, &tags)?;
        }

        // Position it next to the selection within its ordering group.
        self.reload_world()?;
        let created = self.world.task(id).cloned().expect("just inserted");
        let group = self.order_group(&created);
        let in_view = group.contains(&id);
        if in_view {
            let mut ids: Vec<i64> = group.into_iter().filter(|&i| i != id).collect();
            let at = match (anchor.and_then(|a| ids.iter().position(|&i| i == a)), above) {
                (Some(p), true) => p,
                (Some(p), false) => p + 1,
                (None, true) => 0,
                (None, false) => ids.len(),
            };
            ids.insert(at, id);
            self.store.reorder(&ids, self.order_field())?;
        }
        self.select_id = Some(id);
        let mut notes = parsed.notes.clone();
        if let Some(place) = marked {
            notes.insert(0, format!("Added to {}", self.place_title(place)));
        }
        if !notes.is_empty() {
            self.status = Some(notes.join(" · "));
        }
        // A schedule at the end of the title applies too ("Standup weekdays 9:30 by fri").
        if parsed.schedule != title::Schedule::default() {
            self.apply_schedule(id, &parsed.schedule, now)?;
            // A schedule may take it out of this list.
            self.reload_world()?;
            let scheduled = self.world.task(id).cloned().expect("just inserted");
            return Ok(Some((id, in_view && self.order_group(&scheduled).contains(&id))));
        }
        Ok(Some((id, in_view)))
    }
}

/// What a step did, going from the tasks `from` to the tasks `to`: `added "Fix fence"`,
/// `completed "Pay rent" and 2 more`. Hidden repeat templates count as their to-do's repeat.
fn describe_change(from: &[Task], to: &[Task]) -> Option<String> {
    let find = |tasks: &[Task], id: i64| tasks.iter().find(|t| t.id == id).cloned();
    let ids: std::collections::BTreeSet<i64> = from.iter().chain(to).map(|t| t.id).collect();
    let mut changes: Vec<String> = Vec::new();
    let mut repeats: Vec<String> = Vec::new();
    for id in ids {
        let (old, new) = (find(from, id), find(to, id));
        let task = new.as_ref().or(old.as_ref()).expect("in one of them");
        let what = match (&old, &new) {
            (None, Some(_)) => "added",
            (Some(_), None) => "deleted",
            (Some(old), Some(new)) if old == new => continue,
            (Some(old), Some(new)) if old.status != new.status => match new.status {
                Status::Completed => "completed",
                Status::Canceled => "canceled",
                Status::Open => "reopened",
            },
            (Some(old), Some(new)) if old.trashed != new.trashed => {
                if new.trashed { "trashed" } else { "restored" }
            }
            (Some(old), Some(new)) if old.title != new.title => "renamed",
            (Some(old), Some(new))
                if (old.start, old.start_date, old.reminder, old.deadline)
                    != (new.start, new.start_date, new.reminder, new.deadline) =>
            {
                "scheduled"
            }
            (Some(old), Some(new))
                if (old.project, old.area, old.heading, old.index, old.today_index)
                    != (new.project, new.area, new.heading, new.index, new.today_index) =>
            {
                "moved"
            }
            _ => "changed",
        };
        let line = format!("{what} \"{}\"", task.title);
        if task.is_template() { repeats.push(format!("changed the repeat of \"{}\"", task.title)) } else { changes.push(line) }
    }
    if changes.is_empty() {
        changes = repeats;
    }
    match changes.len() {
        0 => None,
        1 => Some(changes.remove(0)),
        n => Some(format!("{} and {} more", changes[0], n - 1)),
    }
}

#[cfg(test)]
mod tests;
