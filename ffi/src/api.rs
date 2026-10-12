//! The phone's calls. One `Omagtd` per process owns the database; calls are serialized (the app
//! makes them from one worker thread, and a lock keeps any other caller in line).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{FixedOffset, TimeZone};
use omagtd_core::actions;
use omagtd_core::capture::{add_in, day_words, describe, meaning, Added};
use omagtd_core::domain::day;
use omagtd_core::domain::sidebar::place_title;
use omagtd_core::domain::task::{Kind, Start};
use omagtd_core::domain::title::Schedule;
use omagtd_core::domain::when::When;
use omagtd_core::find;
use omagtd_core::fuzzy;
use omagtd_core::notify::{self, NoticeSettings};
use omagtd_core::store::{Destination, NewTask, INDEX_STEP};
use omagtd_core::view::{order_field, order_group};
use omagtd_core::domain::day::Day;
use omagtd_core::domain::parse::DateOrder;
use omagtd_core::domain::rules::{Ctx, LogbookMode};
use omagtd_core::domain::sidebar::Place;
use omagtd_core::domain::task::Status;
use omagtd_core::domain::title::{self, Places, SpanKind};
use omagtd_core::domain::world::World;
use omagtd_core::store::{Snapshot, Store};
use omagtd_core::sync::engine::{Engine, Pause, ReturnReason};
use omagtd_core::sync::setup::{Here, JoinChoice, Joined, ReturnChoice, DIR};
use omagtd_core::sync::storage::{KeySafe as CoreKeySafe, Storage};
use omagtd_core::view::{ctx_at, load_world};

use crate::foreign::{FolderStorage, ForeignKeySafe, ForeignStorage, KeySafe};
use crate::rows::{self, Insert, ListScreen, PlaceRow};

/// Undo keeps this many steps, as on the computer.
const UNDO_LEVELS: usize = 50;
/// How long a completed to-do stays in its list on the phone before it leaves for the Logbook.
pub const LINGER_SECONDS: i64 = 3;

/// Settings › Theme's choice on the phone (none: follow the computer).
const PALETTE_KEY: &str = "phone_palette";

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum OmagtdError {
    Failed { reason: String },
}

impl std::fmt::Display for OmagtdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OmagtdError::Failed { reason } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for OmagtdError {}

impl From<anyhow::Error> for OmagtdError {
    fn from(e: anyhow::Error) -> OmagtdError {
        OmagtdError::Failed { reason: format!("{e:#}") }
    }
}

type Outcome<T> = Result<T, OmagtdError>;

/// The phone's clock: Unix milliseconds and the local offset from UTC, as Android says them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Moment {
    pub ms: i64,
    pub offset_minutes: i32,
}

impl Moment {
    fn offset(&self) -> FixedOffset {
        FixedOffset::east_opt(self.offset_minutes * 60).unwrap_or(FixedOffset::east_opt(0).expect("zero offset"))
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
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AddResult {
    Added { id: i64, destination: String },
    /// The line names something new: ask, then add again with the answer.
    Ask { question: String },
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum DoneResult {
    Done,
    /// Closing a project closes its open to-dos too: ask, then call again confirmed.
    Ask { question: String },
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
    undo: Vec<Snapshot>,
}

impl Inner {
    /// Puts a to-do where it was dropped in `place`: after a to-do (joining its heading in a
    /// project, its day in Upcoming), first under a heading or on a day, or at the top or end.
    fn place_at(&self, place: Place, id: i64, position: &Insert, at: Moment) -> Outcome<()> {
        let (store, now) = (&self.store, at.seconds());
        let task = |id: i64| -> Outcome<Option<omagtd_core::domain::task::Task>> { Ok(store.all_tasks()?.into_iter().find(|t| t.id == id)) };
        let Some(moving) = task(id)? else { return Ok(()) };
        if matches!(position, Insert::After { id: anchor } if *anchor == id) {
            return Ok(());
        }
        // Where it goes: a heading (in a project) and a day (in Upcoming).
        let (heading, day) = match (position, place) {
            (Insert::Heading { id: heading }, _) => (Some(Some(*heading)), None),
            (Insert::Day { day }, _) => (None, Some(day::from_text(day).ok_or_else(|| failed("not a day"))?)),
            (Insert::After { id: anchor }, Place::Project(_)) => (task(*anchor)?.map(|a| a.heading), None),
            (Insert::After { id: anchor }, Place::List(omagtd_core::domain::task::ListId::Upcoming)) => (None, task(*anchor)?.and_then(|a| a.start_date)),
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

    fn here(&self) -> Here<'_> {
        Here::new(&self.store, &self.data_dir, &self.fingerprint).with_storage(self.storage.clone(), self.key_safe.clone())
    }

    /// Brings the lists up to `at` (repeats made, scheduled to-dos into Today) and loads them.
    fn now(&self, at: Moment) -> Outcome<(World, Ctx)> {
        let (today, now) = (at.today(), at.seconds());
        self.store.run_repeats(today, now)?;
        self.store.promote_due(today, now)?;
        let world = load_world(&self.store)?;
        // On the phone a completed to-do stays a moment, then leaves for the Logbook.
        let ctx = ctx_at(&self.store, today, now - LINGER_SECONDS, at.midnight(), LogbookMode::Immediately)?;
        Ok((world, Ctx { now, ..ctx }))
    }

    /// Keeps the list as it was before an action, for undo.
    fn keep(&mut self, before: Snapshot) {
        self.undo.push(before);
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
            Pause::Returning(reason) => Some(Question {
                text: match reason {
                    ReturnReason::Removed { by, .. } => format!("This phone was removed from sync on {}.", self.device_name(by)),
                    ReturnReason::NewHistory => "Another device made its own list the shared one.".to_string(),
                    ReturnReason::Gap { .. } => "Some changes this phone never got are no longer in the folder.".to_string(),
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
pub struct Omagtd {
    inner: Mutex<Inner>,
}

fn ago(now_ms: i64, then_ms: i64) -> String {
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    match minutes {
        0 => "just now".to_string(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

impl Omagtd {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[uniffi::export]
impl Omagtd {
    /// Opens (or creates) the phone's database. `storage` is the picked sync folder (it may be
    /// empty until sync is set up); `fingerprint` notices a database copied from another phone.
    #[uniffi::constructor]
    pub fn open(db_path: String, data_dir: String, fingerprint: String, storage: Arc<dyn FolderStorage>, key_safe: Arc<dyn KeySafe>) -> Outcome<Arc<Omagtd>> {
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
        };
        inner.copied = inner.here().is_copied()?;
        if !inner.copied {
            // A lost or damaged key never keeps the list from opening: sync asks to be set up again.
            match inner.here().open() {
                Ok(engine) => inner.engine = engine,
                Err(_) => inner.key_lost = true,
            }
        }
        Ok(Arc::new(Omagtd { inner: Mutex::new(inner) }))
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
        let place = rows::parse_place(&place).ok_or_else(|| OmagtdError::Failed { reason: format!("no place {place}") })?;
        Ok(rows::screen(place, tag, &world, &ctx, at.offset()))
    }

    /// What a line typed in the capture bar means: its colored parts and the line under it.
    /// `cursor` is a UTF-16 index (hints follow the word being typed).
    pub fn preview(&self, line: String, cursor: u32, place: String, at: Moment) -> Outcome<LinePreview> {
        let inner = self.lock();
        let world = load_world(&inner.store)?;
        let places = Places::from_world(&world);
        let place = rows::parse_place(&place).unwrap_or(Place::List(omagtd_core::domain::task::ListId::Inbox));
        let parsed = title::parse(&line, &places, at.today(), DateOrder::default());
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
        let byte = line.char_indices().map(|(i, _)| i).chain([line.len()]).find(|i| line[..*i].encode_utf16().count() as u32 >= cursor).unwrap_or(line.len());
        let help = title::Help::pick(&line[..byte], &places, meaning(&parsed, place, &world, at.today())).text().to_string();
        Ok(LinePreview { spans, help })
    }

    /// Adds the to-do a line describes, typed in `place` (see `capture::add_in`).
    pub fn add(&self, line: String, place: String, create_new: Option<bool>, at: Moment) -> Outcome<AddResult> {
        let mut inner = self.lock();
        let place = rows::parse_place(&place).ok_or_else(|| OmagtdError::Failed { reason: format!("no place {place}") })?;
        let snapshot = inner.store.snapshot()?;
        let added = add_in(&inner.store, place, &line, create_new, at.today(), at.seconds(), DateOrder::default())?;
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
        let task = world.task(id).cloned().ok_or_else(|| OmagtdError::Failed { reason: "that to-do is gone".into() })?;
        let status = if done { Status::Completed } else { Status::Open };
        let snapshot = inner.store.snapshot()?;
        match omagtd_core::actions::set_status(&inner.store, &world, &task, status, ctx.today, at.seconds(), confirmed)? {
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
        let Some(snapshot) = inner.undo.pop() else { return Ok(false) };
        inner.store.restore(&snapshot)?;
        Ok(true)
    }

    pub fn sync_setup(&self) -> SyncSetup {
        let inner = self.lock();
        match (&inner.engine, inner.copied) {
            (_, true) => SyncSetup::Copied,
            (None, false) if inner.key_lost => SyncSetup::KeyLost,
            (Some(engine), false) => SyncSetup::On { name: engine.name.clone() },
            (None, false) => SyncSetup::Off,
        }
    }

    /// Whether the picked folder already holds omagtd sync (join it) or not (start it).
    pub fn folder_has_sync(&self) -> bool {
        let inner = self.lock();
        inner.storage.read(&Path::new(DIR).join("key.age")).is_ok()
    }

    /// Starts sync in the picked folder (it has none yet).
    pub fn sync_start(&self, passphrase: String, name: String, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let engine = inner.here().start(Path::new(""), &passphrase, &name, at.ms)?;
        (inner.engine, inner.copied, inner.key_lost) = (Some(engine), false, false);
        Ok(())
    }

    /// Joins the sync in the picked folder; asks when this phone has to-dos of its own.
    pub fn sync_join(&self, passphrase: String, name: String, at: Moment) -> Outcome<JoinOutcome> {
        let mut inner = self.lock();
        let joined = inner.here().join(Path::new(""), &passphrase, &name, at.ms)?;
        Ok(match joined {
            Joined::Ready(engine) => {
                (inner.engine, inner.copied, inner.key_lost) = (Some(engine), false, false);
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
        let mut problems: Vec<String> = Vec::new();
        match &report.paused {
            Some(Pause::FolderMissing) => problems.push("Folder not found: changes wait here".to_string()),
            Some(Pause::NewerFormat { device }) => problems.push(format!("{} runs a newer omagtd: update omagtd here", inner.device_name(device))),
            Some(Pause::Returning(_) | Pause::MassChange { .. }) => problems.push("Sync paused: it has a question".to_string()),
            Some(Pause::CopiedDatabase) | None => {}
        }
        if !report.unreadable.is_empty() {
            let n = report.unreadable.len();
            problems.push(format!("{n} file{} couldn't be read yet", if n == 1 { "" } else { "s" }));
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
                let engine = inner.here().resolve_return(engine, choice, at.ms)?;
                inner.engine = Some(engine);
                inner.undo.clear();
            }
            (Some(Pause::MassChange { device, .. }), "a") => {
                if let Some(engine) = &inner.engine {
                    engine.approve_mass_change(&inner.store, &device)?;
                }
            }
            _ => return Ok(()),
        }
        inner.paused = None;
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
        if let Some(engine) = inner.engine.take() {
            inner.here().leave(engine)?;
        }
        Ok(())
    }

    pub fn sync_change_passphrase(&self, passphrase: String) -> Outcome<()> {
        let inner = self.lock();
        if let Some(engine) = &inner.engine {
            inner.here().change_passphrase(engine, &passphrase)?;
        }
        Ok(())
    }

    /// The colors to draw with: the chosen palette, else the most recently active computer's
    /// current one; none until a computer has put its theme in the folder.
    pub fn palette(&self) -> Option<PaletteView> {
        let inner = self.lock();
        let engine = inner.engine.as_ref()?;
        let mut themes = engine.themes();
        themes.sort_by_key(|(_, active_ms, _)| std::cmp::Reverse(*active_ms));
        let chosen = inner.store.get_setting(PALETTE_KEY).ok().flatten().filter(|n| !n.is_empty());
        let name = chosen.or_else(|| themes.iter().find_map(|(_, _, t)| t.current.clone()))?;
        let colors = themes.iter().find_map(|(_, _, t)| t.palettes.get(&name).cloned())?;
        Some(PaletteView { name, colors: colors.into_iter().collect() })
    }

    /// Every palette the computers put in the folder (to choose from).
    pub fn palette_names(&self) -> Vec<String> {
        let inner = self.lock();
        let Some(engine) = &inner.engine else { return Vec::new() };
        let mut names: Vec<String> = engine.themes().into_iter().flat_map(|(_, _, t)| t.palettes.into_keys()).collect();
        names.sort();
        names.dedup();
        names
    }

    /// Chooses a palette by name, or follows the computer again (`None`).
    pub fn choose_palette(&self, name: Option<String>) -> Outcome<()> {
        let inner = self.lock();
        inner.store.set_setting(PALETTE_KEY, name.as_deref().unwrap_or(""))?;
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
            checklist: world.checklist(id).into_iter().map(|c| ChecklistRow { id: c.id, title: c.title.clone(), done: c.done }).collect(),
            place: rows::place_id(home),
            place_title: place_title(&world, home),
            is_project: task.kind == Kind::Project,
            done: task.status != Status::Open,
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
        let schedule = title::schedule(&text, at.today(), DateOrder::default()).ok()?;
        let words = describe(&schedule, at.today());
        (!words.is_empty()).then_some(words)
    }

    /// Schedules with anything the computer's When takes ("fri 9am", "every monday", "by fri").
    pub fn set_when(&self, ids: Vec<i64>, text: String, at: Moment) -> Outcome<()> {
        let schedule = title::schedule(&text, at.today(), DateOrder::default()).map_err(failed)?;
        self.change(|store, world, ctx| ids.iter().try_for_each(|id| actions::apply_schedule(store, world, ctx, *id, &schedule, at.seconds())), at)
    }

    pub fn set_when_choice(&self, ids: Vec<i64>, choice: WhenChoice, at: Moment) -> Outcome<()> {
        let when = match choice {
            WhenChoice::Today => When::Today,
            WhenChoice::Tomorrow => When::Date(at.today() + chrono::Duration::days(1)),
            WhenChoice::Anytime => When::Anytime,
            WhenChoice::Someday => When::Someday,
            WhenChoice::Date { day } => When::Date(day::from_text(&day).ok_or_else(|| failed("not a day"))?),
        };
        self.change(|store, world, ctx| ids.iter().try_for_each(|id| actions::apply_when(store, world, ctx, *id, when, at.seconds())), at)
    }

    /// Sets a deadline typed as on the computer ("fri", "oct 20"), or clears it (`None`).
    pub fn set_deadline(&self, ids: Vec<i64>, text: Option<String>, at: Moment) -> Outcome<()> {
        let day = actions::deadline_day(text.as_deref().unwrap_or(""), at.today(), DateOrder::default()).map_err(failed)?;
        self.change(|store, _, _| ids.iter().try_for_each(|id| store.set_deadline(*id, day, at.seconds())), at)
    }

    /// Every tag's name.
    pub fn tags(&self) -> Outcome<Vec<String>> {
        Ok(self.lock().store.all_tags()?.into_iter().map(|t| t.title).collect())
    }

    /// Gives these to-dos exactly these tags (new names become tags).
    pub fn set_tags(&self, ids: Vec<i64>, tags: Vec<String>, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| ids.iter().try_for_each(|id| store.set_task_tags(*id, &tags)), at)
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
        self.change(|store, _, _| ids.iter().try_for_each(|id| store.move_task(*id, destination, at.seconds())), at)
    }

    /// Completes several to-dos at once (projects with their contents), or reopens them when all
    /// were done: the selection bar's Complete, one undo step.
    pub fn complete(&self, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        self.change(|store, world, ctx| actions::set_status_all(store, world, &ids, Status::Completed, ctx.today, at.seconds()), at)
    }

    pub fn trash(&self, ids: Vec<i64>, at: Moment) -> Outcome<()> {
        self.change(|store, _, _| ids.iter().try_for_each(|id| store.set_trashed(*id, true, at.seconds())), at)
    }

    /// Adds a to-do from a line where the + button was dropped (see `add` for the line).
    pub fn insert(&self, line: String, place: String, position: Insert, create_new: Option<bool>, at: Moment) -> Outcome<AddResult> {
        let place = rows::parse_place(&place).ok_or_else(|| failed("no such place"))?;
        let mut inner = self.lock();
        let snapshot = inner.store.snapshot()?;
        let added = add_in(&inner.store, place, &line, create_new, at.today(), at.seconds(), DateOrder::default())?;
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
            index: last.map_or(0, |i| i + INDEX_STEP),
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
                let utf16 = |n: usize| item.label.chars().take(n).map(char::len_utf16).sum::<usize>() as u32;
                let (target, select) = match item.target {
                    find::Target::Place(place, select) => (rows::place_id(place), select),
                    find::Target::Tag(tag) => (format!("tag:{tag}"), None),
                };
                Some((score, FindRow { lit: lit.into_iter().map(utf16).collect(), label: item.label, hint: item.hint, target, select }))
            })
            .collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Ok(found.into_iter().take(50).map(|(_, row)| row).collect())
    }

    /// When the phone should next wake to give a notice (Unix ms); none when nothing waits.
    pub fn next_alarm(&self, at: Moment) -> Outcome<Option<i64>> {
        let inner = self.lock();
        let next = notify::next_due(&inner.store, &notices(), at.local())?;
        Ok(next.and_then(|local| at.offset().from_local_datetime(&local).single()).map(|t| t.timestamp_millis()))
    }

    /// The notices due now, each given once (marked as given).
    pub fn ring(&self, at: Moment) -> Outcome<Vec<NoticeView>> {
        let inner = self.lock();
        let due = notify::due(&inner.store, &notices(), at.local())?;
        let mut views = Vec::new();
        for notice in due {
            notify::mark_sent(&inner.store, notice.sent, at.today())?;
            let id = match notice.sent {
                notify::Sent::Reminder(id) => Some(id),
                notify::Sent::Deadlines => None,
            };
            views.push(NoticeView { title: notice.title, body: notice.body, id });
        }
        Ok(views)
    }
}

/// The phone's notices: reminders, and the day's deadline notice at 09:00 (as the computer's
/// defaults) until settings reach the phone.
fn notices() -> NoticeSettings {
    NoticeSettings { reminders: true, deadlines: true, deadline_time: chrono::NaiveTime::from_hms_opt(9, 0, 0).expect("09:00") }
}

fn failed(reason: impl Into<String>) -> OmagtdError {
    OmagtdError::Failed { reason: reason.into() }
}

fn number(text: &str) -> Outcome<i64> {
    text.parse().map_err(|_| failed("no such place"))
}

impl Omagtd {
    /// Runs a change with the lists as they are now, keeping the list as it was for undo.
    fn change(&self, work: impl FnOnce(&Store, &World, &Ctx) -> anyhow::Result<()>, at: Moment) -> Outcome<()> {
        let mut inner = self.lock();
        let (world, ctx) = inner.now(at)?;
        let snapshot = inner.store.snapshot()?;
        work(&inner.store, &world, &ctx)?;
        inner.keep(snapshot);
        Ok(())
    }
}
