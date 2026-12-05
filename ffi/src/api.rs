//! The phone's calls. One `Omatodo` per process owns the database; calls are serialized (the app
//! makes them from one worker thread, and a lock keeps any other caller in line).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{FixedOffset, TimeZone};
use omatodo_core::actions;
use omatodo_core::capture::{self, add_in, day_words, describe, meaning, Added, Edited, Spot};
use omatodo_core::domain::day;
use omatodo_core::domain::repeat;
use omatodo_core::domain::sidebar::place_title;
use omatodo_core::domain::task::{Kind, Start};
use omatodo_core::domain::title::Schedule;
use omatodo_core::domain::when::When;
use omatodo_core::find;
use omatodo_core::fuzzy;
use omatodo_core::notify::{self, NoticeSettings};
use omatodo_core::store::{Destination, NewTask, INDEX_STEP};
use omatodo_core::view::{order_field, order_group};
use omatodo_core::domain::day::Day;
use omatodo_core::domain::parse::DateOrder;
use omatodo_core::domain::rules::{Ctx, LogbookMode};
use omatodo_core::domain::sidebar::Place;
use omatodo_core::domain::task::Status;
use omatodo_core::domain::title::{self, Places, SpanKind};
use omatodo_core::domain::world::World;
use omatodo_core::store::{Delta, Snapshot, Store};
use omatodo_core::sync::engine::{Engine, Pause, ReturnReason};
use omatodo_core::sync::setup::{Here, JoinChoice, Joined, ReturnChoice, DIR};
use omatodo_core::sync::storage::{KeySafe as CoreKeySafe, Storage};
use omatodo_core::view::{ctx_at, load_world};

use crate::foreign::{FolderStorage, ForeignKeySafe, ForeignStorage, KeySafe};
use crate::rows::{self, Insert, ListScreen, PlaceRow};

/// Undo keeps this many steps, as on the computer.
const UNDO_LEVELS: usize = 50;
/// When a completed to-do leaves its list for the Logbook on the phone: a moment after (`Soon`), or
/// when the day ends (`Daily`, the computer's default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LogbookChoice {
    Soon,
    Daily,
}

/// How a typed day like 3/11 is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DayOrder {
    YearMonthDay,
    DayMonthYear,
    MonthDayYear,
}

/// The phone's own settings (only the theme syncs; these stay on the phone).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneSettings {
    pub logbook: LogbookChoice,
    pub date_order: DayOrder,
    pub reminders: bool,
    pub deadlines: bool,
    /// When the day's deadline notice is given, as `HH:MM`.
    pub deadline_time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ExportFormat {
    Markdown,
    Json,
}

/// How long a completed to-do stays in its list on the phone before it leaves for the Logbook.
pub const LINGER_SECONDS: i64 = 3;

/// Settings › Theme's choice on the phone (none: follow the computer).
const PALETTE_KEY: &str = "phone_palette";
const PALETTE_LIGHT_KEY: &str = "phone_palette_light";
const PALETTE_DARK_KEY: &str = "phone_palette_dark";
/// `phone_palette`'s value for the light and dark pair (no theme name starts with a control character).
const PAIR: &str = "\u{1}pair";

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum OmatodoError {
    Failed { reason: String },
}

impl std::fmt::Display for OmatodoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OmatodoError::Failed { reason } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for OmatodoError {}

impl From<anyhow::Error> for OmatodoError {
    fn from(e: anyhow::Error) -> OmatodoError {
        failed(format!("{e:#}"))
    }
}

/// The computer's words for a setting, said the phone's way (the phone has no config.toml).
fn phone_words(text: &str) -> String {
    text.replace(
        "needs date_format = \"DD-MM-YYYY\" or \"MM-DD-YYYY\" in config.toml",
        "needs days or months first: choose it in Settings › Dates typed as",
    )
}

type Outcome<T> = Result<T, OmatodoError>;

/// The phone's clock: Unix milliseconds and the local offset from UTC, as Android says them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Moment {
    pub ms: i64,
    pub offset_minutes: i32,
}

impl Moment {
    fn offset(&self) -> FixedOffset {
        self.offset_minutes
            .checked_mul(60)
            .and_then(FixedOffset::east_opt)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("zero offset"))
    }

    fn today(&self) -> Day {
        self.offset().timestamp_millis_opt(self.ms).single().map_or_else(|| chrono::Utc::now().date_naive(), |t| t.date_naive())
    }

    fn local(&self) -> chrono::NaiveDateTime {
        self.offset().timestamp_millis_opt(self.ms).single().map_or_else(|| chrono::Utc::now().naive_utc(), |t| t.naive_local())
    }

    fn seconds(&self) -> i64 {
        self.ms.div_euclid(1000)
    }

    fn midnight(&self) -> i64 {
        let today = self.today().and_hms_opt(0, 0, 0).expect("midnight");
        self.offset().from_local_datetime(&today).single().map_or(self.seconds(), |m| m.timestamp())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SpanView {
    /// UTF-16 indices into the line, as Kotlin counts them.
    pub start: u32,
    pub end: u32,
    /// `project`, `area`, `tag` or `schedule`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LinePreview {
    pub spans: Vec<SpanView>,
    /// The line under the capture bar: what the line means, a hint, or the legend.
    pub help: String,
    /// What a tap can put in the line: the names the word being typed can complete to, or the
    /// name a likely typo meant (where the computer takes them with Tab).
    pub choices: Vec<LineChoice>,
}

/// A tap that puts `text` in the line in place of `start..end` (UTF-16 indices).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LineChoice {
    pub label: String,
    pub start: u32,
    pub end: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AddResult {
    Added { id: i64, destination: String },
    /// The line names something new: ask, then add again with the answer.
    Ask { question: String },
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EditResult {
    /// Saved; the title it kept (the line without its markers and schedule).
    Done { title: String },
    /// The line names something new: ask, then edit again with the answer.
    Ask { question: String },
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum DoneResult {
    Done,
    /// Closing a project closes its open to-dos too: ask, then call again confirmed.
    Ask { question: String },
}

/// What `refresh` reads at once.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Refreshed {
    pub places: Vec<PlaceRow>,
    pub screen: ListScreen,
    pub today: ListScreen,
    pub palettes: Palettes,
    pub next_alarm: Option<String>,
    pub sync: SyncSetup,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SyncSetup {
    Off,
    On { name: String },
    /// This database was copied from another device: set sync up again first.
    Copied,
    /// This phone lost its folder key (a reset or a damaged key): set sync up again (the list stays).
    KeyLost,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum JoinOutcome {
    Ready,
    /// The phone has to-dos of its own: merge, use the shared list, or keep this one.
    Ask { local: u32, shared: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum JoinAnswer {
    Merge,
    UseShared,
    KeepMine,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Choice {
    /// What `sync_answer` takes.
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Question {
    pub text: String,
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    pub sent: u32,
    pub applied: u32,
    /// What's wrong, in a line (none: all is well).
    pub problem: Option<String>,
    /// A question sync needs answered before it goes on.
    pub question: Option<Question>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    /// "synced 2 min ago · 3 updates waiting for it".
    pub detail: String,
}

/// The colors for a light and for a dark system: the same palette unless the pair is chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct Palettes {
    pub light: Option<PaletteView>,
    pub dark: Option<PaletteView>,
}

/// What Settings › Theme says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PaletteChoice {
    /// The most recently active computer's current theme.
    Follow,
    One { name: String },
    /// One palette while the phone is light, another while it is dark.
    Pair { light: String, dark: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PaletteView {
    pub name: String,
    /// `colors.toml`'s keys to `#rrggbb`, exactly as the computer has them.
    pub colors: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChecklistRow {
    pub id: i64,
    pub title: String,
    pub done: bool,
}

/// Everything about one to-do, for its opened card.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TaskDetail {
    pub id: i64,
    pub title: String,
    pub notes: String,
    /// When, said as everywhere ("Tomorrow at 09:00", "Someday"); empty when it has none.
    pub when: String,
    /// The deadline, said as a day ("Friday"); none without one.
    pub deadline: Option<String>,
    pub tags: Vec<String>,
    pub checklist: Vec<ChecklistRow>,
    /// Where it lives (a place id) and that place's name.
    pub place: String,
    pub place_title: String,
    pub is_project: bool,
    pub done: bool,
    /// How it repeats ("Every Mon"); none when it doesn't.
    pub repeat: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum WhenChoice {
    Today,
    Tomorrow,
    Anytime,
    Someday,
    /// A day as `YYYY-MM-DD`.
    Date { day: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MoveRow {
    pub label: String,
    pub hint: String,
    /// What `move_to` takes: `inbox`, `noarea`, `area:<id>`, `project:<id>`, `heading:<id>`.
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindRow {
    pub label: String,
    pub hint: String,
    /// The place it opens (a place id, or `tag:<id>`), and the to-do to show there.
    pub target: String,
    pub select: Option<i64>,
    /// The label's matched letters, as UTF-16 positions.
    pub lit: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NoticeView {
    pub title: String,
    pub body: String,
    /// The to-do a reminder is for (none for the day's deadline notice).
    pub id: Option<i64>,
}

struct Inner {
    store: Store,
    data_dir: PathBuf,
    fingerprint: String,
    storage: Arc<dyn Storage>,
    key_safe: Arc<dyn CoreKeySafe>,
    engine: Option<Engine>,
    copied: bool,
    /// Sync was on, but this phone's folder key is gone: it must be set up again.
    key_lost: bool,
    /// The pause the last round reported (what `sync_answer` answers).
    paused: Option<Pause>,
    /// Each step back: only the rows it changed.
    undo: Vec<Delta>,
    /// The palettes to draw with, kept until a sync round brings changes (or periodically), a
    /// choice or a setup change (reading them means opening every computer's theme file).
    palettes: Option<Palettes>,
    /// Timestamp (`at.ms`) when `palettes` was last refreshed from the sync folder.
    palettes_checked_ms: i64,
}

impl Inner {
    fn setting(&self, key: &str) -> Option<String> {
        self.store.get_setting(&format!("phone_{key}")).ok().flatten().filter(|v| !v.is_empty())
    }

    fn settings(&self) -> PhoneSettings {
        let flag = |key: &str| self.setting(key).is_none_or(|v| v != "off");
        PhoneSettings {
            logbook: if self.setting("logbook").as_deref() == Some("daily") { LogbookChoice::Daily } else { LogbookChoice::Soon },
            date_order: match self.setting("date_order").as_deref() {
                Some("dmy") => DayOrder::DayMonthYear,
                Some("mdy") => DayOrder::MonthDayYear,
                _ => DayOrder::YearMonthDay,
            },
            reminders: flag("reminders"),
            deadlines: flag("deadlines"),
            deadline_time: self.setting("deadline_time").unwrap_or_else(|| "09:00".to_string()),
        }
    }

    fn date_order(&self) -> DateOrder {
        match self.settings().date_order {
            DayOrder::YearMonthDay => DateOrder::YearMonthDay,
            DayOrder::DayMonthYear => DateOrder::DayMonthYear,
            DayOrder::MonthDayYear => DateOrder::MonthDayYear,
        }
    }

    /// What the phone is to say, as the settings allow.
    fn notices(&self) -> NoticeSettings {
        let s = self.settings();
        let nine = chrono::NaiveTime::from_hms_opt(9, 0, 0).expect("09:00");
        NoticeSettings {
            reminders: s.reminders,
            deadlines: s.deadlines,
            deadline_time: chrono::NaiveTime::parse_from_str(&s.deadline_time, "%H:%M").unwrap_or(nine),
        }
    }

    /// Puts a to-do where it was dropped in `place`: after a to-do (joining its heading in a
    /// project, its day in Upcoming), first under a heading or on a day, or at the top or end.
    fn place_at(&self, place: Place, id: i64, position: &Insert, at: Moment) -> Outcome<()> {
        let (store, now) = (&self.store, at.seconds());
        let Some(moving) = store.find_task(id)? else { return Ok(()) };
        if matches!(position, Insert::After { id: anchor } if *anchor == id) {
            return Ok(());
        }
        // Where it goes: a heading (in a project) and a day (in Upcoming).
        let (heading, day) = match (position, place) {
            (Insert::Heading { id: heading }, _) => (Some(Some(*heading)), None),
            (Insert::Day { day }, _) => (None, Some(day::from_text(day).ok_or_else(|| failed("not a day"))?)),
            (Insert::After { id: anchor }, Place::Project(_)) => (store.find_task(*anchor)?.map(|a| a.heading), None),
            (Insert::After { id: anchor }, Place::List(omatodo_core::domain::task::ListId::Upcoming)) => (None, store.find_task(*anchor)?.and_then(|a| a.start_date)),
            (Insert::Top, Place::Project(_)) => (Some(None), None),
            _ => (None, None),
        };
        match (heading, place) {
            (Some(Some(h)), _) if moving.heading != Some(h) => store.move_task(id, Destination::Heading(h), now)?,
            (Some(None), Place::Project(project)) if moving.heading.is_some() => store.move_task(id, Destination::Project(project), now)?,
            _ => {}
        }
        if let Some(day) = day.filter(|d| moving.start_date != Some(*d)) {
            let (world, ctx) = self.now(at)?;
            actions::apply_when(store, &world, &ctx, id, When::Date(day), now)?;
        }
        let (world, ctx) = self.now(at)?;
        if let Some(task) = world.task(id) {
            let mut group: Vec<i64> = order_group(&world, &ctx, place, task).into_iter().filter(|other| *other != id).collect();
            let at_index = match position {
                Insert::Top | Insert::Heading { .. } | Insert::Day { .. } => 0,
                Insert::After { id: anchor } => group.iter().position(|g| g == anchor).map_or(group.len(), |p| p + 1),
                Insert::End => group.len(),
            };
            group.insert(at_index.min(group.len()), id);
            store.reorder(&group, order_field(place))?;
        }
        Ok(())
    }

    fn setup(&self) -> SyncSetup {
        match (&self.engine, self.copied) {
            (_, true) => SyncSetup::Copied,
            (None, false) if self.key_lost => SyncSetup::KeyLost,
            (Some(engine), false) => SyncSetup::On { name: engine.name.clone() },
            (None, false) => SyncSetup::Off,
        }
    }

    /// The colors to draw with (see `Omatodo::palettes`), kept until something changes them.
    fn palettes(&mut self) -> Palettes {
        if self.palettes.is_none() {
            let themes = self.engine.as_ref().map(|e| e.themes()).unwrap_or_default();
            self.palettes = Some(resolve_palettes(themes, &self.palette_choice()));
        }
        self.palettes.clone().unwrap_or_default()
    }

    fn palette_choice(&self) -> PaletteChoice {
        let setting = |key: &str| self.store.get_setting(key).ok().flatten().unwrap_or_default();
        match setting(PALETTE_KEY).as_str() {
            "" => PaletteChoice::Follow,
            PAIR => PaletteChoice::Pair { light: setting(PALETTE_LIGHT_KEY), dark: setting(PALETTE_DARK_KEY) },
            name => PaletteChoice::One { name: name.to_string() },
        }
    }

    fn here(&self) -> Here<'_> {
        Here::new(&self.store, &self.data_dir, &self.fingerprint).with_storage(self.storage.clone(), self.key_safe.clone())
    }

    /// Brings the lists up to `at` (repeats made, scheduled to-dos into Today) and loads them.
    fn now(&self, at: Moment) -> Outcome<(World, Ctx)> {
        let (today, now) = (at.today(), at.seconds());
        self.store.run_repeats(today, now)?;
        self.store.promote_due(today, now)?;
        let world = load_world(&self.store)?;
        let ctx = match self.settings().logbook {
            // A completed to-do stays a moment, then leaves for the Logbook.
            LogbookChoice::Soon => ctx_at(&self.store, today, now - LINGER_SECONDS, at.midnight(), LogbookMode::Immediately)?,
            LogbookChoice::Daily => ctx_at(&self.store, today, now, at.midnight(), LogbookMode::Daily)?,
        };
        Ok((world, Ctx { now, ..ctx }))
    }

    /// Keeps the list as it was before an action, for undo.
    fn keep(&mut self, before: Snapshot) {
        // Only what the action changed is kept (a whole copy each step would grow with the list).
        let Ok(after) = self.store.snapshot() else { return };
        self.undo.push(before.delta_to(&after));
        if self.undo.len() > UNDO_LEVELS {
            self.undo.remove(0);
        }
    }

    fn device_name(&self, id: &str) -> String {
        let devices = self.engine.as_ref().and_then(|e| e.devices().ok()).unwrap_or_default();
        devices.into_iter().find(|d| d.id == id).map_or_else(|| id.to_string(), |d| d.name)
    }

    fn question(&self, pause: &Pause) -> Option<Question> {
        let later = Choice { key: "later".into(), label: "Later (sync stays paused)".into() };
        match pause {
            Pause::Returning(ReturnReason::NewKey) => Some(Question {
                text: "Another device changed this folder's key (one may have been lost). Sync waits here until you type the new passphrase; nothing is lost.".to_string(),
                // `p`: the app asks for the passphrase, then calls `sync_rejoin`.
                choices: vec![Choice { key: "p".into(), label: "Type the new passphrase".into() }, later],
            }),
            Pause::Returning(reason) => Some(Question {
                text: match reason {
                    ReturnReason::Removed { by, .. } => format!("This phone was removed from sync on {}.", self.device_name(by)),
                    ReturnReason::NewHistory => "Another device made its own list the shared one.".to_string(),
                    ReturnReason::Gap { .. } => "Some changes this phone never got are no longer in the folder.".to_string(),
                    ReturnReason::NewKey => unreachable!("asked above"),
                },
                choices: vec![
                    Choice { key: "u".into(), label: "Get up to date with the shared list (this phone's list is backed up)".into() },
                    Choice { key: "m".into(), label: "Merge (nothing is lost; newest change wins)".into() },
                    later,
                ],
            }),
            Pause::MassChange { device, removed } => Some(Question {
                text: format!("{}'s changes would remove {removed} to-dos.", self.device_name(device)),
                choices: vec![Choice { key: "a".into(), label: "Apply them".into() }, later],
            }),
            _ => None,
        }
    }
}

#[derive(uniffi::Object)]
pub struct Omatodo {
    inner: Mutex<Inner>,
}

fn ago(now_ms: i64, then_ms: i64) -> String {
    let minutes = now_ms.saturating_sub(then_ms).max(0) / 60_000;
    match minutes {
        0 => "just now".to_string(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

impl Omatodo {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[uniffi::export]
impl Omatodo {
    /// Opens (or creates) the phone's database. `storage` is the picked sync folder (it may be
    /// empty until sync is set up); `fingerprint` notices a database copied from another phone.
    #[uniffi::constructor]
    pub fn open(db_path: String, data_dir: String, fingerprint: String, storage: Arc<dyn FolderStorage>, key_safe: Arc<dyn KeySafe>) -> Outcome<Arc<Omatodo>> {
        let store = Store::open(Path::new(&db_path))?;
        let mut inner = Inner {
            store,
            data_dir: PathBuf::from(data_dir),
            fingerprint,
            storage: Arc::new(ForeignStorage(storage)),
            key_safe: Arc::new(ForeignKeySafe(key_safe)),
            engine: None,
            copied: false,
            key_lost: false,
            paused: None,
            undo: Vec::new(),
            palettes: None,
            palettes_checked_ms: 0,
        };
        inner.copied = inner.here().is_copied()?;
        if !inner.copied {
            // A lost or damaged key never keeps the list from opening: sync asks to be set up again.
            match inner.here().open() {
                Ok(engine) => inner.engine = engine,
                Err(_) => inner.key_lost = true,
            }
        }
        Ok(Arc::new(Omatodo { inner: Mutex::new(inner) }))
    }

    /// Everything a screen shows after a change, read once: the places, the open list (Today when
    /// that place is gone), Today (for the widget), the palette, the next alarm and sync's state.
    pub fn refresh(&self, place: String, tag: Option<i64>, at: Moment) -> Outcome<Refreshed> {
        let mut inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let places = rows::places(&world, &ctx);
        let today_place = Place::List(omatodo_core::domain::task::ListId::Today);
        let (shown, tag) = match rows::parse_place(&place) {
            Some(p) if places.iter().any(|r| r.id == place) || matches!(p, Place::List(_)) => (p, tag),
            _ => (today_place, None),
        };
        let screen = rows::screen(shown, tag, &world, &ctx, at.offset());
        let today = if shown == today_place && tag.is_none() {
            screen.clone()
        } else {
            rows::screen(today_place, None, &world, &ctx, at.offset())
        };
        let next_alarm = notify::next_due(&inner.store, &inner.notices(), at.local())?.map(|local| local.format("%Y-%m-%dT%H:%M").to_string());
        Ok(Refreshed { places, screen, today, palettes: inner.palettes(), next_alarm, sync: inner.setup() })
    }

    /// Every place, as the computer's sidebar lists them.
    pub fn places(&self, at: Moment) -> Outcome<Vec<PlaceRow>> {
        let inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        Ok(rows::places(&world, &ctx))
    }

    /// A place's list, exactly as the computer shows it.
    pub fn view(&self, place: String, at: Moment) -> Outcome<ListScreen> {
        self.view_tagged(place, None, at)
    }

    /// A place's list narrowed to one tag (as a tag found by Find narrows the computer's list).
    pub fn view_tagged(&self, place: String, tag: Option<i64>, at: Moment) -> Outcome<ListScreen> {
        let inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let place = rows::parse_place(&place).ok_or_else(|| OmatodoError::Failed { reason: format!("no place {place}") })?;
        Ok(rows::screen(place, tag, &world, &ctx, at.offset()))
    }

    /// What a line typed in the capture bar means: its colored parts and the line under it.
    /// `cursor` is a UTF-16 index (hints follow the word being typed).
    pub fn preview(&self, line: String, cursor: u32, place: String, at: Moment) -> Outcome<LinePreview> {
        let place = rows::parse_place(&place).unwrap_or(Place::List(omatodo_core::domain::task::ListId::Inbox));
        let inner = self.lock();
        let world = load_world(&inner.store)?;
        Ok(Self::line_preview(&inner, &world, &line, cursor, at, |parsed, world| meaning(parsed, place, world, at.today(), None)))
    }

    /// What an opened to-do's edited title means, as `preview` says a new line's; nothing for a
    /// title that is only text (a project's or a repeat's).
    pub fn edit_preview(&self, id: i64, line: String, cursor: u32, at: Moment) -> Outcome<LinePreview> {
        let inner = self.lock();
        let world = load_world(&inner.store)?;
        if !world.task(id).is_some_and(capture::edit_reads_line) {
            return Ok(LinePreview { spans: Vec::new(), help: String::new(), choices: Vec::new() });
        }
        Ok(Self::line_preview(&inner, &world, &line, cursor, at, |parsed, world| capture::edit_meaning(parsed, world, at.today(), None)))
    }

    /// Saves an opened to-do's edited title, read as a new line is (see `capture::edit`).
    pub fn edit(&self, id: i64, line: String, create_new: Option<bool>, at: Moment) -> Outcome<EditResult> {
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let edited = capture::edit(&inner.store, id, &line, create_new, at.today(), at.seconds(), inner.date_order())?;
        Ok(match edited {
            Edited::Done => {
                inner.keep(snapshot);
                let title = inner.store.find_task(id)?.map(|t| t.title).unwrap_or_default();
                EditResult::Done { title }
            }
            Edited::Ask(question) => EditResult::Ask { question },
            Edited::Nothing => EditResult::Nothing,
        })
    }


    /// Adds the to-do a line describes, typed in `place` (see `capture::add_in`).
    pub fn add(&self, line: String, place: String, create_new: Option<bool>, at: Moment) -> Outcome<AddResult> {
        let mut inner = self.lock();
        let place = rows::parse_place(&place).ok_or_else(|| OmatodoError::Failed { reason: format!("no place {place}") })?;
        let snapshot = inner.store.snapshot()?;
        let added = add_in(&inner.store, place, &Spot::default(), &line, create_new, at.today(), at.seconds(), inner.date_order())?;
        Ok(match added {
            Added::Task { id, destination } => {
                inner.keep(snapshot);
                AddResult::Added { id, destination }
            }
            Added::Ask(question) => AddResult::Ask { question },
            Added::Nothing => AddResult::Nothing,
        })
    }

    /// Completes (or reopens) a to-do or project.
    pub fn set_done(&self, id: i64, done: bool, confirmed: bool, at: Moment) -> Outcome<DoneResult> {
        let mut inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let task = world.task(id).cloned().ok_or_else(|| OmatodoError::Failed { reason: "that to-do is gone".into() })?;
        let status = if done { Status::Completed } else { Status::Open };
        let snapshot = inner.store.snapshot()?;
        match omatodo_core::actions::set_status(&inner.store, &world, &task, status, ctx.today, at.seconds(), confirmed)? {
            Some(question) => Ok(DoneResult::Ask { question }),
            None => {
                inner.keep(snapshot);
                Ok(DoneResult::Done)
            }
        }
    }

    /// Undoes the last action; false when there is none.
    pub fn undo(&self, _at: Moment) -> Outcome<bool> {
        let mut inner = self.lock();
        let Some(step) = inner.undo.pop() else { return Ok(false) };
        let current = inner.store.snapshot()?;
        inner.store.restore(&current.with(&step))?;
        Ok(true)
    }

    pub fn sync_setup(&self) -> SyncSetup {
        self.lock().setup()
    }

    /// Whether the picked folder already holds omatodo sync (join it) or not (start it).
    pub fn folder_has_sync(&self) -> bool {
        let inner = self.lock();
        inner.storage.read(&Path::new(DIR).join("key.age")).is_ok()
    }

    /// Starts sync in the picked folder (it has none yet).
    pub fn sync_start(&self, passphrase: String, name: String, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let engine = inner.here().start(Path::new(""), &passphrase, &name, at.ms)?;
        (inner.engine, inner.copied, inner.key_lost) = (Some(engine), false, false);
        inner.palettes = None;
        Ok(())
    }

    /// Joins the sync in the picked folder; asks when this phone has to-dos of its own.
    pub fn sync_join(&self, passphrase: String, name: String, at: Moment) -> Outcome<JoinOutcome> {
        let mut inner = self.lock();
        let joined = inner.here().join(Path::new(""), &passphrase, &name, at.ms)?;
        Ok(match joined {
            Joined::Ready(engine) => {
                (inner.engine, inner.copied, inner.key_lost) = (Some(engine), false, false);
        inner.palettes = None;
                inner.undo.clear();
                JoinOutcome::Ready
            }
            Joined::Ask { local, shared } => JoinOutcome::Ask { local: local as u32, shared: shared as u32 },
        })
    }

    pub fn sync_join_answer(&self, passphrase: String, name: String, answer: JoinAnswer, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let choice = match answer {
            JoinAnswer::Merge => JoinChoice::Merge,
            JoinAnswer::UseShared => JoinChoice::UseShared,
            JoinAnswer::KeepMine => JoinChoice::KeepMine,
        };
        let engine = inner.here().resolve_join(Path::new(""), &passphrase, &name, choice, at.ms)?;
        (inner.engine, inner.copied, inner.key_lost) = (Some(engine), false, false);
        inner.palettes = None;
        inner.undo.clear();
        Ok(())
    }

    /// One sync round. What arrives drops older undo steps (as on the computer).
    pub fn sync_round(&self, at: Moment) -> Outcome<SyncReport> {
        let mut inner = self.lock();
        let Some(mut engine) = inner.engine.take() else {
            return Ok(SyncReport { sent: 0, applied: 0, problem: None, question: None });
        };
        let result = engine.sync_once(&inner.store, at.ms);
        inner.engine = Some(engine);
        let report = match result {
            Ok(report) => report,
            Err(e) => return Ok(SyncReport { sent: 0, applied: 0, problem: Some(format!("Sync failed: {e:#}")), question: None }),
        };
        if report.applied > 0 {
            inner.undo.clear();
        }
        // Re-reading theme files hits SAF Binder IPC for every computer; refresh when changes
        // arrived, palettes haven't loaded yet, or 5 minutes have passed.
        if report.applied > 0 || inner.palettes.is_none() || at.ms.saturating_sub(inner.palettes_checked_ms) >= 5 * 60_000 {
            inner.palettes = None;
            inner.palettes_checked_ms = at.ms;
        }
        let mut problems: Vec<String> = Vec::new();
        match &report.paused {
            Some(Pause::FolderMissing) => problems.push("Folder not found: changes wait here".to_string()),
            Some(Pause::NewerFormat { device }) => problems.push(format!("{} runs a newer omatodo: update omatodo here", inner.device_name(device))),
            Some(Pause::Returning(_) | Pause::MassChange { .. }) => problems.push("Sync paused: it has a question".to_string()),
            Some(Pause::CopiedDatabase) | None => {}
        }
        if !report.unreadable.is_empty() {
            let n = report.unreadable.len();
            problems.push(format!("{n} file{} couldn't be read yet", if n == 1 { "" } else { "s" }));
        }
        if report.skipped > 0 {
            let n = report.skipped;
            problems.push(format!("{n} change{} from other devices couldn't be used", if n == 1 { "" } else { "s" }));
        }
        for device in &report.clock_ahead {
            problems.push(format!("{}'s clock is ahead: set it right", inner.device_name(device)));
        }
        let question = report.paused.as_ref().and_then(|p| inner.question(p));
        inner.paused = report.paused.clone();
        Ok(SyncReport {
            sent: report.sent as u32,
            applied: report.applied as u32,
            problem: (!problems.is_empty()).then(|| problems.join(" · ")),
            question,
        })
    }

    /// Answers the question the last round asked (`u`, `m` or `a`; `later` keeps it paused).
    pub fn sync_answer(&self, key: String, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        match (inner.paused.clone(), key.as_str()) {
            (Some(Pause::Returning(_)), "u" | "m") => {
                let choice = if key == "u" { ReturnChoice::CatchUp } else { ReturnChoice::Merge };
                let Some(engine) = inner.engine.take() else { return Ok(()) };
                match inner.here().resolve_return(engine, choice, at.ms) {
                    Ok(engine) => {
                        inner.engine = Some(engine);
                        inner.undo.clear();
                    }
                    Err(e) => {
                        inner.engine = inner.here().open().ok().flatten();
                        return Err(e.into());
                    }
                }
            }
            (Some(Pause::MassChange { device, .. }), "a") => {
                if let Some(engine) = &inner.engine {
                    engine.approve_mass_change(&inner.store, &device)?;
                }
            }
            _ => return Ok(()),
        }
        inner.paused = None;
        inner.palettes = None;
        Ok(())
    }

    /// The other devices, with when each last synced and what waits for it.
    pub fn sync_devices(&self, at: Moment) -> Outcome<Vec<DeviceRow>> {
        let inner = self.lock();
        let Some(engine) = &inner.engine else { return Ok(Vec::new()) };
        Ok(engine
            .devices()?
            .into_iter()
            .map(|d| {
                let when = d.active_ms.map_or_else(|| "not synced yet".to_string(), |ms| format!("synced {}", ago(at.ms, ms)));
                let waiting = if d.waiting > 0 { format!(" · {} updates waiting for it", d.waiting) } else { String::new() };
                DeviceRow { id: d.id, name: d.name, detail: format!("{when}{waiting}") }
            })
            .collect())
    }

    /// Removes another device (everywhere): its changes stop being waited for.
    pub fn sync_remove_device(&self, id: String, at: Moment) -> Outcome<()> {
        let inner = self.lock();
        if let Some(engine) = &inner.engine {
            inner.here().remove(engine, &id, at.ms)?;
        }
        Ok(())
    }

    /// Stops syncing on this phone (its folder and key are removed; the list stays).
    pub fn sync_leave(&self) -> Outcome<()> {
        let mut inner = self.lock();
        if let Some(engine) = inner.engine.take()
            && let Err(e) = inner.here().leave(engine)
        {
            inner.engine = inner.here().open().ok().flatten();
            return Err(e.into());
        }
        inner.palettes = None;
        Ok(())
    }

    /// Changes the folder's key with a new passphrase: a lost device can't read anything new; every
    /// other device asks for the new passphrase once (`sync_rejoin`).
    pub fn sync_new_key(&self, passphrase: String, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let Some(engine) = inner.engine.take() else { return Ok(()) };
        let result = inner.here().new_key(engine, &passphrase, at.ms);
        match result {
            Ok(engine) => {
                (inner.engine, inner.paused, inner.palettes) = (Some(engine), None, None);
                inner.undo.clear();
                Ok(())
            }
            Err(e) => {
                inner.engine = inner.here().open().ok().flatten();
                Err(e.into())
            }
        }
    }

    /// Back in after another device changed the folder's key: the new passphrase opens it, and this
    /// phone's list merges in.
    pub fn sync_rejoin(&self, passphrase: String, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let Some(engine) = inner.engine.take() else { return Ok(()) };
        let result = inner.here().rejoin(engine, &passphrase, at.ms);
        match result {
            Ok(engine) => {
                (inner.engine, inner.paused, inner.palettes) = (Some(engine), None, None);
                inner.undo.clear();
                Ok(())
            }
            Err(e) => {
                inner.engine = inner.here().open().ok().flatten();
                Err(e.into())
            }
        }
    }

    pub fn sync_change_passphrase(&self, passphrase: String) -> Outcome<()> {
        let inner = self.lock();
        if let Some(engine) = &inner.engine {
            inner.here().change_passphrase(engine, &passphrase)?;
        }
        Ok(())
    }

    /// The colors to draw with for a light and a dark phone: the chosen palette (or pair), else the
    /// most recently active computer's current one; none before a computer's colors arrive.
    pub fn palettes(&self) -> Palettes {
        self.lock().palettes()
    }

    /// What Settings › Theme says.
    pub fn palette_choice(&self) -> PaletteChoice {
        self.lock().palette_choice()
    }

    /// Every palette to choose from: built-in themes and every palette computers put in the folder.
    pub fn palette_names(&self) -> Vec<String> {
        let inner = self.lock();
        let mut names: Vec<String> = omatodo_core::theme::builtins().iter().map(|t| t.name.to_string()).collect();
        if let Some(engine) = &inner.engine {
            names.extend(engine.themes().into_iter().flat_map(|(_, _, t)| t.palettes.into_keys()));
        }
        names.sort();
        names.dedup();
        names
    }

    /// Chooses a palette for a light phone and one for a dark phone.
    pub fn choose_palette_pair(&self, light: String, dark: String) -> Outcome<()> {
        let mut inner = self.lock();
        inner.store.set_setting(PALETTE_LIGHT_KEY, &light)?;
        inner.store.set_setting(PALETTE_DARK_KEY, &dark)?;
        inner.store.set_setting(PALETTE_KEY, PAIR)?;
        inner.palettes = None;
        Ok(())
    }

    /// Chooses the light and dark pair: the one chosen before, else a light palette (by its
    /// background) and the computer's current one when it is dark (else the first dark one).
    pub fn start_palette_pair(&self) -> Outcome<()> {
        let mut inner = self.lock();
        let setting = |key: &str| inner.store.get_setting(key).ok().flatten().filter(|n| !n.is_empty());
        let before = setting(PALETTE_LIGHT_KEY).zip(setting(PALETTE_DARK_KEY));
        let themes = inner.engine.as_ref().map(|e| e.themes()).unwrap_or_default();
        let (light, dark) = before.or_else(|| default_pair(&themes)).unwrap_or_default();
        inner.store.set_setting(PALETTE_LIGHT_KEY, &light)?;
        inner.store.set_setting(PALETTE_DARK_KEY, &dark)?;
        inner.store.set_setting(PALETTE_KEY, PAIR)?;
        inner.palettes = None;
        Ok(())
    }

    /// Chooses a palette by name, or follows the computer again (`None`).
    pub fn choose_palette(&self, name: Option<String>) -> Outcome<()> {
        let mut inner = self.lock();
        inner.store.set_setting(PALETTE_KEY, name.as_deref().unwrap_or(""))?;
        inner.palettes = None;
        Ok(())
    }

    /// Everything about a to-do, for its opened card.
    pub fn detail(&self, id: i64, at: Moment) -> Outcome<TaskDetail> {
        let inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let task = world.task(id).ok_or_else(|| failed("that to-do is gone"))?;
        let today = ctx.today;
        let when = match (task.start_date, task.start) {
            (Some(day), _) if day <= today => Some(When::Today),
            (Some(day), _) => Some(When::Date(day)),
            (None, Start::Later) => Some(When::Someday),
            _ => None,
        };
        let when = describe(&Schedule { when, time: when.and(task.reminder), deadline: None, repeat: None }, today);
        let home = find::home_of(&world, &ctx, task);
        Ok(TaskDetail {
            id,
            title: task.title.clone(),
            notes: task.notes.clone(),
            when,
            deadline: task.deadline.map(|d| day_words(d, today)),
            tags: world.tags_of(id).into_iter().map(|t| t.title.clone()).collect(),
            checklist: world.checklist(id).iter().map(|c| ChecklistRow { id: c.id, title: c.title.clone(), done: c.done }).collect(),
            place: rows::place_id(home),
            place_title: place_title(&world, home),
            is_project: task.kind == Kind::Project,
            done: task.status != Status::Open,
            repeat: {
                let template = if task.is_template() { Some(task) } else { task.repeat_template.and_then(|t| world.task(t)) };
                template.and_then(|t| t.repeat_rule.as_deref()).and_then(|r| repeat::parse_rule(r).ok().flatten()).map(|r| repeat::describe(&r))
            },
        })
    }

    pub fn set_title(&self, id: i64, title: String, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| store.update_title(id, title.trim(), at.seconds()), at)
    }

    pub fn set_notes(&self, id: i64, notes: String, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| store.update_notes(id, &notes, at.seconds()), at)
    }

    /// What a typed When means ("fri 9am" → "Friday at 09:00"); none when it can't be read.
    pub fn when_preview(&self, text: String, at: Moment) -> Option<String> {
        let order = self.lock().date_order();
        let schedule = title::schedule(&text, at.today(), order).ok()?;
        let words = describe(&schedule, at.today());
        (!words.is_empty()).then_some(words)
    }

    /// Schedules with anything the computer's When takes ("fri 9am", "every monday", "by fri").
    pub fn set_when(&self, ids: Vec<i64>, text: String, at: Moment) -> Outcome<()> {
        let order = self.lock().date_order();
        let schedule = title::schedule(&text, at.today(), order).map_err(failed)?;
        self.change(|store, world, ctx| actions::schedule_all(store, world, ctx, &ids, &schedule, at.seconds()), at)
    }

    pub fn set_when_choice(&self, ids: Vec<i64>, choice: WhenChoice, at: Moment) -> Outcome<()> {
        let when = match choice {
            WhenChoice::Today => When::Today,
            WhenChoice::Tomorrow => When::Date(at.today().checked_add_days(chrono::Days::new(1)).ok_or_else(|| failed("date out of range"))?),
            WhenChoice::Anytime => When::Anytime,
            WhenChoice::Someday => When::Someday,
            WhenChoice::Date { day } => When::Date(day::from_text(&day).ok_or_else(|| failed("not a day"))?),
        };
        self.change(|store, world, ctx| actions::when_all(store, world, ctx, &ids, when, at.seconds()), at)
    }

    /// Sets a deadline typed as on the computer ("fri", "oct 20"), or clears it (`None`).
    pub fn set_deadline(&self, ids: Vec<i64>, text: Option<String>, at: Moment) -> Outcome<()> {
        let order = self.lock().date_order();
        let day = actions::deadline_day(text.as_deref().unwrap_or(""), at.today(), order).map_err(failed)?;
        self.change(|store, world, _| actions::deadline_all(store, world, &ids, day, at.seconds()), at)
    }

    /// Every tag's name.
    pub fn tags(&self) -> Outcome<Vec<String>> {
        Ok(self.lock().store.all_tags()?.into_iter().map(|t| t.title).collect())
    }

    /// Gives these to-dos exactly these tags (new names become tags).
    pub fn set_tags(&self, ids: Vec<i64>, tags: Vec<String>, at: Moment) -> Outcome<()> {
        self.change(|store, world, _| actions::tags_all(store, world, &ids, &tags), at)
    }

    /// Where a to-do (or a project) can be moved.
    pub fn move_targets(&self, project: bool, at: Moment) -> Outcome<Vec<MoveRow>> {
        let inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        Ok(find::move_targets(&world, &ctx, project)
            .into_iter()
            .map(|t| MoveRow {
                label: t.label,
                hint: t.hint,
                destination: match t.destination {
                    Destination::Inbox => "inbox".to_string(),
                    Destination::NoArea => "noarea".to_string(),
                    Destination::Area(id) => format!("area:{id}"),
                    Destination::Project(id) => format!("project:{id}"),
                    Destination::Heading(id) => format!("heading:{id}"),
                },
            })
            .collect())
    }

    pub fn move_to(&self, ids: Vec<i64>, destination: String, at: Moment) -> Outcome<()> {
        let destination = match destination.split_once(':') {
            None if destination == "inbox" => Destination::Inbox,
            None if destination == "noarea" => Destination::NoArea,
            Some(("area", id)) => Destination::Area(number(id)?),
            Some(("project", id)) => Destination::Project(number(id)?),
            Some(("heading", id)) => Destination::Heading(number(id)?),
            _ => return Err(failed("no such place")),
        };
        self.change(
            |store, _, _| store.in_write_tx(|| ids.iter().try_for_each(|id| store.move_task(*id, destination, at.seconds()))),
            at,
        )
    }

    /// Completes several to-dos at once (projects with their contents), or reopens them when all
    /// were done: the selection bar's Complete, one undo step.
    pub fn complete(&self, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        self.change(|store, world, ctx| actions::set_status_all(store, world, &ids, Status::Completed, ctx.today, at.seconds()), at)
    }

    pub fn trash(&self, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        self.change(|store, world, ctx| actions::trash_all(store, world, &ids, ctx.today, at.seconds()), at)
    }

    /// Adds a to-do from a line where the + button was dropped (see `add` for the line). In a list
    /// narrowed to `tag`, the new to-do takes it, so it stays in view.
    pub fn insert(&self, line: String, place: String, position: Insert, create_new: Option<bool>, tag: Option<i64>, at: Moment) -> Outcome<AddResult> {
        let place = rows::parse_place(&place).ok_or_else(|| failed("no such place"))?;
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let spot = Spot { tag, ..Spot::default() };
        let added = add_in(&inner.store, place, &spot, &line, create_new, at.today(), at.seconds(), inner.date_order())?;
        let Added::Task { id, destination } = added else {
            return Ok(match added {
                Added::Ask(question) => AddResult::Ask { question },
                _ => AddResult::Nothing,
            });
        };
        inner.place_at(place, id, &position, at)?;
        inner.keep(snapshot);
        Ok(AddResult::Added { id, destination })
    }

    /// A new heading at the end of a project; returns its id.
    pub fn add_heading(&self, project: String, title: String, at: Moment) -> Outcome<i64> {
        let Some(Place::Project(project)) = rows::parse_place(&project) else { return Err(failed("headings live in projects")) };
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let last = inner.store.all_tasks()?.iter().filter(|t| t.project == Some(project)).map(|t| t.index).max();
        let id = inner.store.insert(NewTask {
            title: title.trim().to_string(),
            kind: Kind::Heading,
            project: Some(project),
            start: Start::Anytime,
            index: last.map_or(0, |i| i.saturating_add(INDEX_STEP)),
            now: at.seconds(),
            ..NewTask::default()
        })?;
        inner.keep(snapshot);
        Ok(id)
    }

    /// Moves a to-do to where it was dragged in a list (see `RowView::drop_below`): reordered, and
    /// in Upcoming onto another day. One undo step.
    pub fn move_row(&self, place: String, id: i64, position: Insert, at: Moment) -> Outcome<()> {
        let place = rows::parse_place(&place).ok_or_else(|| failed("no such place"))?;
        if position == (Insert::After { id }) {
            return Ok(()); // dropped where it was
        }
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        inner.place_at(place, id, &position, at)?;
        inner.keep(snapshot);
        Ok(())
    }

    /// A new heading where the + was dropped at the far left: after the heading the drop was under
    /// (first when above every heading, last at the end); returns its id. One undo step.
    pub fn add_heading_at(&self, project: String, title: String, position: Insert, at: Moment) -> Outcome<i64> {
        let Some(Place::Project(project_id)) = rows::parse_place(&project) else { return Err(failed("headings live in projects")) };
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let world = load_world(&inner.store)?;
        let headings: Vec<i64> = world.headings(project_id).iter().map(|h| h.id).collect();
        let after = match position {
            Insert::Top => None,
            Insert::End => headings.last().copied(),
            Insert::Heading { id } => Some(id),
            Insert::After { id } => world.task(id).and_then(|t| t.heading),
            Insert::Day { .. } => headings.last().copied(),
        };
        let id = inner.store.insert(NewTask {
            title: title.trim().to_string(),
            kind: Kind::Heading,
            project: Some(project_id),
            start: Start::Anytime,
            now: at.seconds(),
            ..NewTask::default()
        })?;
        let mut order: Vec<i64> = headings;
        let at_index = after.and_then(|a| order.iter().position(|h| *h == a)).map_or(0, |p| p + 1);
        order.insert(at_index, id);
        inner.store.reorder(&order, omatodo_core::store::OrderField::Index)?;
        inner.keep(snapshot);
        Ok(id)
    }

    /// Puts these to-dos in this order in a list (a drag).
    pub fn reorder(&self, place: String, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        let place = rows::parse_place(&place).ok_or_else(|| failed("no such place"))?;
        self.change(|store, _, _| store.reorder(&ids, order_field(place)), at)
    }

    /// Moves a to-do to another day (a drag in Upcoming), as `YYYY-MM-DD`.
    pub fn reschedule(&self, id: i64, day: String, at: Moment) -> Outcome<()> {
        let day = day::from_text(&day).ok_or_else(|| failed("not a day"))?;
        self.change(|store, world, ctx| actions::apply_when(store, world, ctx, id, When::Date(day), at.seconds()), at)
    }

    /// Everything matching what was typed, best first, as the computer's Find ranks it; `further`
    /// also searches notes.
    pub fn search(&self, query: String, further: bool, at: Moment) -> Outcome<Vec<FindRow>> {
        let inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let mut found: Vec<(i32, FindRow)> = find::items(&world, &ctx)
            .into_iter()
            .filter_map(|item| {
                let hidden = if further { item.search.as_str() } else { "" };
                let (score, lit) = fuzzy::rank(&query, &item.label, &item.hint, hidden)?;
                let mut lit_u16 = Vec::with_capacity(lit.len());
                let mut lit_iter = lit.into_iter().peekable();
                let mut u16_pos: u32 = 0;
                for (char_idx, ch) in item.label.chars().enumerate() {
                    while lit_iter.peek() == Some(&char_idx) {
                        lit_u16.push(u16_pos);
                        lit_iter.next();
                    }
                    if lit_iter.peek().is_none() {
                        break;
                    }
                    u16_pos = u16_pos.saturating_add(ch.len_utf16() as u32);
                }
                let (target, select) = match item.target {
                    find::Target::Place(place, select) => (rows::place_id(place), select),
                    find::Target::Tag(tag) => (format!("tag:{tag}"), None),
                };
                Some((score, FindRow { lit: lit_u16, label: item.label, hint: item.hint, target, select }))
            })
            .collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Ok(found.into_iter().take(50).map(|(_, row)| row).collect())
    }

    /// When the phone should next wake to give a notice, as local date and time
    /// (`YYYY-MM-DDTHH:MM`); none when nothing waits. The phone places it with its own time zone
    /// rules: the offset now may not be the offset then (a DST change, a flight).
    pub fn next_alarm(&self, at: Moment) -> Outcome<Option<String>> {
        let inner = self.lock();
        let next = notify::next_due(&inner.store, &inner.notices(), at.local())?;
        Ok(next.map(|local| local.format("%Y-%m-%dT%H:%M").to_string()))
    }

    /// The notices due now, each given once (marked as given).
    pub fn ring(&self, at: Moment) -> Outcome<Vec<NoticeView>> {
        let inner = self.lock();
        let notices = inner.notices();
        let views = inner.store.in_write_tx(|| {
            let due = notify::due(&inner.store, &notices, at.local())?;
            let mut views = Vec::with_capacity(due.len());
            for notice in due {
                notify::mark_sent(&inner.store, notice.sent, at.today())?;
                let id = match notice.sent {
                    notify::Sent::Reminder(id) => Some(id),
                    notify::Sent::Deadlines => None,
                };
                views.push(NoticeView { title: notice.title, body: notice.body, id });
            }
            Ok(views)
        })?;
        Ok(views)
    }
}

/// Why a new passphrase can't be used (the core's rule, said as the computer says it).
#[uniffi::export]
pub fn passphrase_problem(passphrase: String) -> Option<String> {
    omatodo_core::sync::setup::passphrase_problem(&passphrase)
}

fn failed(reason: impl Into<String>) -> OmatodoError {
    OmatodoError::Failed { reason: phone_words(&reason.into()) }
}

fn number(text: &str) -> Outcome<i64> {
    text.parse().map_err(|_| failed("no such place"))
}

/// Structure, checklists, repeats, settings, the Trash and export: step 3's calls.
#[uniffi::export]
impl Omatodo {
    /// The phone's own settings.
    pub fn settings(&self) -> PhoneSettings {
        self.lock().settings()
    }

    pub fn set_settings(&self, settings: PhoneSettings) -> Outcome<()> {
        chrono::NaiveTime::parse_from_str(&settings.deadline_time, "%H:%M").map_err(|_| failed("a time is HH:MM"))?;
        let inner = self.lock();
        let order = match settings.date_order {
            DayOrder::YearMonthDay => "ymd",
            DayOrder::DayMonthYear => "dmy",
            DayOrder::MonthDayYear => "mdy",
        };
        let on = |b: bool| if b { "on" } else { "off" };
        inner.store.in_write_tx(|| {
            for (key, value) in [
                ("logbook", if settings.logbook == LogbookChoice::Daily { "daily" } else { "soon" }),
                ("date_order", order),
                ("reminders", on(settings.reminders)),
                ("deadlines", on(settings.deadlines)),
                ("deadline_time", settings.deadline_time.as_str()),
            ] {
                inner.store.set_setting(&format!("phone_{key}"), value)?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// A new area, at the end; returns its id.
    pub fn add_area(&self, title: String, at: Moment) -> Outcome<i64> {
        let _ = at;
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let id = inner.store.insert_area(title.trim())?;
        inner.keep(snapshot);
        Ok(id)
    }

    /// A new project at the end of its area (or of the projects without one); returns its id.
    pub fn add_project(&self, title: String, area: Option<i64>, at: Moment) -> Outcome<i64> {
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let last = inner.store.all_tasks()?.iter().filter(|t| t.kind == Kind::Project && t.area == area).map(|t| t.index).max();
        let id = inner.store.insert(NewTask {
            kind: Kind::Project,
            title: title.trim().to_string(),
            area,
            start: Start::Anytime,
            index: last.map_or(0, |i| i.saturating_add(INDEX_STEP)),
            now: at.seconds(),
            ..NewTask::default()
        })?;
        inner.keep(snapshot);
        Ok(id)
    }

    /// Puts a project dragged on home where it was dropped: in `area` (none: without one), just
    /// after the project `after` (none: first). One undo step.
    pub fn place_project(&self, id: i64, area: Option<i64>, after: Option<i64>, at: Moment) -> Outcome<()> {
        self.change(
            |store, world, ctx| {
                if world.task(id).is_some_and(|p| p.area != area) {
                    store.move_task(id, area.map_or(Destination::NoArea, Destination::Area), at.seconds())?;
                }
                let mut ids: Vec<i64> =
                    omatodo_core::domain::sidebar::sidebar_projects(world, ctx, area).into_iter().map(|p| p.id).filter(|p| *p != id).collect();
                let at_index = after.and_then(|a| ids.iter().position(|p| *p == a)).map_or(0, |p| p + 1);
                ids.insert(at_index.min(ids.len()), id);
                store.reorder(&ids, omatodo_core::store::OrderField::Index)
            },
            at,
        )
    }

    /// Renames a project, an area or a heading (`project:<id>`, `area:<id>`, `heading:<id>`).
    pub fn rename(&self, place: String, title: String, at: Moment) -> Outcome<()> {
        let title = title.trim().to_string();
        if title.is_empty() {
            return Err(failed("a name can't be empty"));
        }
        let (kind, id) = place.split_once(':').ok_or_else(|| failed("no such place"))?;
        let id = number(id)?;
        match kind {
            "project" | "heading" => self.change(|store, _, _| store.update_title(id, &title, at.seconds()), at),
            "area" => self.change(|store, _, _| store.rename_area(id, &title), at),
            _ => Err(failed("no such place")),
        }
    }

    /// Removes an area (its projects and to-dos go to the Trash, as on the computer) or a heading
    /// (its to-dos stay in the project); a project goes to the Trash.
    pub fn delete_place(&self, place: String, at: Moment) -> Outcome<()> {
        let (kind, id) = place.split_once(':').ok_or_else(|| failed("no such place"))?;
        let id = number(id)?;
        let now = at.seconds();
        match kind {
            "area" => self.change(|store, _, _| store.delete_area(id, now), at),
            "heading" => self.change(|store, _, _| store.delete_heading(id, now), at),
            "project" => self.change(|store, _, _| store.set_trashed(id, true, now), at),
            _ => Err(failed("no such place")),
        }
    }

    /// Completes (or cancels) a project; with open to-dos it asks first (`confirmed` answers).
    pub fn close_project(&self, id: i64, cancel: bool, confirmed: bool, at: Moment) -> Outcome<DoneResult> {
        let mut inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let task = world.task(id).filter(|t| t.kind == Kind::Project).cloned().ok_or_else(|| failed("that project is gone"))?;
        let status = if cancel { Status::Canceled } else { Status::Completed };
        let snapshot = inner.store.snapshot()?;
        match actions::set_status(&inner.store, &world, &task, status, ctx.today, at.seconds(), confirmed)? {
            Some(question) => Ok(DoneResult::Ask { question }),
            None => {
                inner.keep(snapshot);
                Ok(DoneResult::Done)
            }
        }
    }

    /// A new checklist item, at the end or just after `after`; returns its id.
    pub fn add_check(&self, task: i64, title: String, after: Option<i64>, at: Moment) -> Outcome<i64> {
        let _ = at;
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let id = inner.store.add_checklist_item(task, title.trim())?;
        if let Some(after) = after {
            let mut ids: Vec<i64> = load_world(&inner.store)?.checklist(task).iter().map(|c| c.id).filter(|c| *c != id).collect();
            let at_index = ids.iter().position(|c| *c == after).map_or(ids.len(), |p| p + 1);
            ids.insert(at_index, id);
            inner.store.reorder_checklist(&ids)?;
        }
        inner.keep(snapshot);
        Ok(id)
    }

    pub fn set_check(&self, id: i64, done: bool, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| store.set_checklist_done(id, done), at)
    }

    pub fn rename_check(&self, id: i64, title: String, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| store.rename_checklist_item(id, title.trim()), at)
    }

    pub fn remove_check(&self, id: i64, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| store.delete_checklist_item(id), at)
    }

    /// Puts a to-do's checklist in this order.
    pub fn reorder_checks(&self, task: i64, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        let _ = task;
        self.change(|store, _, _| store.reorder_checklist(&ids), at)
    }

    /// What typed repeat words mean ("every 2 weeks" → "Every 2 weeks"); none when they can't be read.
    pub fn repeat_preview(&self, rule: String) -> Option<String> {
        repeat::parse_rule(rule.trim()).ok().flatten().map(|r| repeat::describe(&r))
    }

    /// Repeats a to-do as the computer's repeat takes it ("every monday", "every 2 weeks", "3 days
    /// after"); empty stops it repeating.
    pub fn set_repeat(&self, id: i64, rule: String, at: Moment) -> Outcome<()> {
        let rule = repeat::parse_rule(rule.trim()).map_err(failed)?;
        self.change(|store, _, ctx| store.set_repeat(id, rule.as_ref(), ctx.today, at.seconds()), at)
    }

    /// Takes to-dos out of the Trash, back where they were.
    pub fn put_back(&self, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        self.change(|store, world, _| actions::put_back_all(store, world, &ids, at.seconds()), at)
    }

    /// How many to-dos are in the Trash.
    pub fn trash_count(&self, at: Moment) -> Outcome<u32> {
        let inner = self.lock();
        let (world, _) = inner.now(at)?;
        Ok(world.tasks.iter().filter(|t| t.trashed && !t.is_template()).count() as u32)
    }

    /// Deletes what is in the Trash for good (undo still brings it back while omatodo is open);
    /// returns how many.
    pub fn empty_trash(&self, at: Moment) -> Outcome<u32> {
        let _ = at;
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let deleted = inner.store.empty_trash()?;
        inner.keep(snapshot);
        Ok(deleted as u32)
    }

    /// Everything, as the computer's `omatodo export` writes it.
    pub fn export(&self, format: ExportFormat, at: Moment) -> Outcome<String> {
        let inner = self.lock();
        Ok(match format {
            ExportFormat::Markdown => omatodo_core::export::export_markdown(&inner.store, at.today())?,
            ExportFormat::Json => omatodo_core::export::export_json(&inner.store)?,
        })
    }

    /// A whole copy of the database (as the computer's daily backups), to share; returns its path.
    pub fn backup(&self, at: Moment) -> Outcome<String> {
        let inner = self.lock();
        let dir = inner.data_dir.join("share");
        std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
        let target = dir.join(format!("omatodo-{}.db", day::to_text(at.today())));
        let _ = std::fs::remove_file(&target);
        inner.store.vacuum_into(&target)?;
        Ok(target.to_string_lossy().into_owned())
    }
}

impl Omatodo {
    /// Runs a change with the lists as they are now, keeping the list as it was for undo.
    /// What a typed line means: its colored parts, the line under it, and names to tap.
    /// `cursor` is a UTF-16 index (hints follow the word being typed).
    fn line_preview(inner: &Inner, world: &World, line: &str, cursor: u32, at: Moment, meaning: impl Fn(&title::ParsedTitle, &World) -> Option<String>) -> LinePreview {
        let places = Places::from_world(world);
        let parsed = title::parse(line, &places, at.today(), inner.date_order());
        let utf16 = |byte: usize| line[..byte.min(line.len())].encode_utf16().count() as u32;
        let spans = parsed
            .spans
            .iter()
            .map(|(range, kind)| SpanView {
                start: utf16(range.start),
                end: utf16(range.end),
                kind: match kind {
                    SpanKind::Project => "project",
                    SpanKind::Area => "area",
                    SpanKind::Tag => "tag",
                    SpanKind::Schedule => "schedule",
                }
                .to_string(),
            })
            .collect();
        let mut u16_pos: u32 = 0;
        let mut byte = line.len();
        for (i, ch) in line.char_indices() {
            if u16_pos >= cursor {
                byte = i;
                break;
            }
            u16_pos = u16_pos.saturating_add(ch.len_utf16() as u32);
        }
        let before = &line[..byte];
        // The word at the cursor completes to these names (the computer's Tab), each a tap; they
        // replace the line's hint. Else a likely typo's name, a tap away.
        let start = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
        let names = if before.ends_with(char::is_whitespace) { Vec::new() } else { title::completions(&before[start..], &places) };
        let mut choices: Vec<LineChoice> = names
            .iter()
            .take(6)
            .map(|name| LineChoice { label: name.clone(), start: utf16(start), end: utf16(byte), text: format!("{name} ") })
            .collect();
        if names.is_empty() {
            choices.extend(parsed.new_names.iter().filter_map(|new| {
                let (name, range) = new.suggestion.as_ref()?;
                let sigil = match new.kind {
                    SpanKind::Area => '%',
                    SpanKind::Tag => '#',
                    _ => '+',
                };
                Some(LineChoice { label: format!("did you mean {name}?"), start: utf16(range.start), end: utf16(range.end), text: format!("{sigil}{name}") })
            }));
        }
        let help = if names.is_empty() {
            phone_words(title::Help::pick(before, &places, meaning(&parsed, world)).text())
        } else if names.len() > choices.len() {
            format!("…and {} more: type on to narrow them", names.len() - choices.len())
        } else {
            String::new()
        };
        LinePreview { spans, help, choices }
    }

    fn change(&self, work: impl FnOnce(&Store, &World, &Ctx) -> anyhow::Result<()>, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let snapshot = inner.store.snapshot()?;
        work(&inner.store, &world, &ctx)?;
        inner.keep(snapshot);
        Ok(())
    }
}

/// The palettes `choice` names among the computers' theme files (`themes`: device, when it was last
/// active, its file), newest computer first, falling back to built-in palettes.
fn resolve_palettes(mut themes: Vec<(String, i64, omatodo_core::sync::format::ThemeFile)>, choice: &PaletteChoice) -> Palettes {
    themes.sort_by_key(|(_, active_ms, _)| std::cmp::Reverse(*active_ms));
    let find = |name: &str| {
        let colors = themes
            .iter()
            .find_map(|(_, _, t)| t.palettes.get(name).cloned())
            .or_else(|| omatodo_core::theme::find(name).map(|t| t.color_map()))?;
        Some(PaletteView { name: name.to_string(), colors: colors.into_iter().collect() })
    };
    let one = |name: Option<String>| {
        let palette = name.and_then(|n| find(&n));
        Palettes { light: palette.clone(), dark: palette }
    };
    match choice {
        PaletteChoice::Follow => one(themes.iter().find_map(|(_, _, t)| t.current.clone())),
        PaletteChoice::One { name } => one(Some(name.clone())),
        PaletteChoice::Pair { light, dark } => Palettes { light: find(light), dark: find(dark) },
    }
}

/// A first light and dark pair among the computers' palettes (newest computer first) and built-in
/// palettes: the first palette with a light background, and the computer's current one when it is
/// dark, else the first dark one.
fn default_pair(themes: &[(String, i64, omatodo_core::sync::format::ThemeFile)]) -> Option<(String, String)> {
    let mut themes = themes.to_vec();
    themes.sort_by_key(|(_, active_ms, _)| std::cmp::Reverse(*active_ms));
    let light_background = |colors: &std::collections::BTreeMap<String, String>| {
        let hex = colors.get("background")?.strip_prefix('#')?;
        let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok().map(|c| f64::from(c) / 255.0);
        Some(0.2126 * channel(0)? + 0.7152 * channel(2)? + 0.0722 * channel(4)? > 0.5)
    };
    let mut all: Vec<(String, bool)> = themes
        .iter()
        .flat_map(|(_, _, t)| t.palettes.iter().filter_map(|(n, c)| Some((n.clone(), light_background(c)?))))
        .collect();
    for builtin in omatodo_core::theme::builtins() {
        if !all.iter().any(|(n, _)| n == builtin.name) {
            all.push((builtin.name.to_string(), builtin.light));
        }
    }
    let light = all.iter().find(|(_, l)| *l).map(|(n, _)| n.clone())?;
    let current = themes.iter().find_map(|(_, _, t)| t.current.clone()).filter(|c| all.iter().any(|(n, l)| n == c && !l));
    let dark = current.or_else(|| all.iter().find(|(_, l)| !l).map(|(n, _)| n.clone()))?;
    Some((light, dark))
}

#[cfg(test)]
mod palette_tests {
    use super::*;
    use omatodo_core::sync::format::{ThemeFile, VERSION};

    fn computer(current: &str, names: &[&str]) -> ThemeFile {
        let palettes = names.iter().map(|n| (n.to_string(), [("background".to_string(), format!("#{:0>6}", n.len()))].into_iter().collect())).collect();
        ThemeFile { version: VERSION, current: Some(current.into()), palettes }
    }

    fn names(p: &Palettes) -> (Option<String>, Option<String>) {
        (p.light.as_ref().map(|v| v.name.clone()), p.dark.as_ref().map(|v| v.name.clone()))
    }

    #[test]
    fn palettes_follow_one_and_pair() {
        let themes = vec![("old".to_string(), 1, computer("nord", &["nord"])), ("mac".to_string(), 9, computer("tokyo-night", &["tokyo-night", "catppuccin-latte"]))];
        let follow = resolve_palettes(themes.clone(), &PaletteChoice::Follow);
        assert_eq!(names(&follow), (Some("tokyo-night".into()), Some("tokyo-night".into())), "the most recently active computer's");
        let one = resolve_palettes(themes.clone(), &PaletteChoice::One { name: "nord".into() });
        assert_eq!(names(&one), (Some("nord".into()), Some("nord".into())));
        let pair = resolve_palettes(themes, &PaletteChoice::Pair { light: "catppuccin-latte".into(), dark: "tokyo-night".into() });
        assert_eq!(names(&pair), (Some("catppuccin-latte".into()), Some("tokyo-night".into())));
    }

    fn colored(current: &str, palettes: &[(&str, &str)]) -> ThemeFile {
        let palettes = palettes.iter().map(|(n, bg)| (n.to_string(), [("background".to_string(), bg.to_string())].into_iter().collect())).collect();
        ThemeFile { version: VERSION, current: Some(current.into()), palettes }
    }

    #[test]
    fn first_pair_by_background() {
        let night = [("catppuccin-latte", "#eff1f5"), ("nord", "#2e3440"), ("tokyo-night", "#1a1b26")];
        let themes = vec![("mac".to_string(), 1, colored("tokyo-night", &night))];
        assert_eq!(default_pair(&themes), Some(("catppuccin-latte".into(), "tokyo-night".into())), "the computer's current one when dark");
        let themes = vec![("mac".to_string(), 1, colored("catppuccin-latte", &night))];
        assert_eq!(default_pair(&themes), Some(("catppuccin-latte".into(), "nord".into())), "else the first dark one");
        assert_eq!(default_pair(&[]), Some(("arcticons-light".into(), "arcticons-dark".into())), "falls back to built-in pair");
    }

    #[test]
    fn computer_palette_overrides_builtin_of_same_name() {
        let themes = vec![("mac".to_string(), 1, colored("arcticons-dark", &[("arcticons-dark", "#101010")]))];
        let resolved = resolve_palettes(themes, &PaletteChoice::One { name: "arcticons-dark".into() });
        assert_eq!(resolved.dark.unwrap().colors["background"], "#101010");
    }
}
