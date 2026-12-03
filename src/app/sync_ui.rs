//! Settings › Sync: turning sync on (folder, passphrase twice, this device's name), the device list
//! (remove a device, change the passphrase, stop syncing here), and the questions sync asks
//! (joining with a list of one's own, coming back, a mass change, a copied database).

use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::editor::LineEditor;
use super::{App, Mode, PromptKind};
use crate::sync::crypto::CryptoError;
use crate::sync::engine::{Pause, ReturnReason};
use crate::sync::setup::{Here, JoinChoice, Joined, ReturnChoice, DIR};

/// A question sync asks; its choices are single keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncQuestion {
    /// This computer has its own to-dos and the folder has a list.
    Join { local: usize, shared: usize },
    /// This device can't just catch up (`by`: the name of the device that removed it).
    Return { reason: ReturnReason, by: Option<String> },
    /// Another device's changes would remove a lot at once.
    MassChange { device: String, name: String, removed: usize },
    /// This database was copied from another device.
    Copied,
    RemoveDevice { id: String, name: String },
    Leave,
    /// Change the folder's key (asked before the new passphrase).
    NewKey,
}

/// A row of the Sync pop-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncRow {
    Folder,
    ThisDevice,
    Device { id: String, name: String, detail: String },
    ChangePassphrase,
    NewKey,
    Stop,
}

/// Turning sync on, between its prompts. Redacted in `Debug` and zeroized on drop.
#[derive(PartialEq, Eq, Default)]
pub struct SyncFlow {
    folder: PathBuf,
    passphrase: String,
    joining: bool,
}

impl std::fmt::Debug for SyncFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncFlow")
            .field("folder", &self.folder)
            .field("passphrase", &"[redacted]")
            .field("joining", &self.joining)
            .finish()
    }
}

impl Drop for SyncFlow {
    fn drop(&mut self) {
        // SAFETY: overwriting UTF-8 buffer bytes with zeros preserves valid UTF-8 before drop.
        let bytes = unsafe { self.passphrase.as_bytes_mut() };
        for b in bytes {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        self.passphrase.clear();
    }
}

/// Folders sync tools usually keep, offered when they exist.
fn suggested_folders() -> Vec<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    ["Sync", "Nextcloud", "Dropbox"].iter().filter(|d| home.join(d).is_dir()).map(|d| format!("~/{d}")).collect()
}

fn expand(text: &str) -> PathBuf {
    match text.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest),
        None => PathBuf::from(text),
    }
}

/// `path` with the home folder as `~`.
pub fn short_path(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.and_then(|h| path.strip_prefix(&h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// "just now", "5 min ago", "3 h ago", "Oct 2".
pub fn ago(now_ms: i64, then_ms: i64) -> String {
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    match minutes {
        0 => "just now".to_string(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => DateTime::from_timestamp_millis(then_ms).map_or_else(String::new, |t| t.with_timezone(&Local).format("%b %-d").to_string()),
    }
}

/// Tab in the folder prompt: the folder name completed as far as the folders there agree.
pub fn complete_folder(editor: &mut LineEditor) {
    let typed = editor.text().to_string();
    let path = expand(&typed);
    let (dir, partial) = if typed.ends_with('/') {
        (path.clone(), String::new())
    } else {
        (path.parent().map(Path::to_path_buf).unwrap_or_default(), path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
    };
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&partial) && !n.starts_with('.'))
        .collect();
    let Some(first) = names.first() else { return };
    let common: String = first
        .chars()
        .enumerate()
        .take_while(|(i, c)| names.iter().all(|n| n.chars().nth(*i) == Some(*c)))
        .map(|(_, c)| c)
        .collect();
    let base = typed.rfind('/').map_or("", |i| &typed[..=i]);
    let completed = if names.len() == 1 { format!("{base}{common}/") } else { format!("{base}{common}") };
    let end = editor.text().len();
    editor.replace_range(0..end, &completed);
}

impl App {
    /// Where this device keeps its sync key, and its fingerprint (set by `main`).
    pub fn set_sync_context(&mut self, data_dir: PathBuf, fingerprint: String) {
        self.sync_context = Some((data_dir, fingerprint));
    }

    /// A folder `main` should start watching (sync was just turned on).
    pub fn take_watch_request(&mut self) -> Option<PathBuf> {
        self.watch_request.take()
    }

    /// The database was copied from another device: ask before anything syncs.
    pub fn ask_copied(&mut self) {
        self.mode = Mode::SyncQuestion(SyncQuestion::Copied);
    }

    fn here(&self) -> Option<Here<'_>> {
        let (dir, fingerprint) = self.sync_context.as_ref()?;
        Some(Here::new(&self.store, dir, fingerprint))
    }

    /// The rows of the Sync pop-up.
    pub fn sync_rows(&self) -> Vec<SyncRow> {
        let Some(engine) = &self.sync else { return vec![SyncRow::Folder] };
        let now_ms = self.ctx.now * 1000;
        let mut rows = vec![SyncRow::Folder, SyncRow::ThisDevice];
        for device in engine.devices().unwrap_or_default() {
            let when = device.active_ms.map_or_else(|| "not synced yet".to_string(), |ms| format!("synced {}", ago(now_ms, ms)));
            let waiting = if device.waiting > 0 { format!(" · {} updates waiting for it", device.waiting) } else { String::new() };
            rows.push(SyncRow::Device { id: device.id, name: device.name, detail: format!("{when}{waiting}") });
        }
        rows.push(SyncRow::ChangePassphrase);
        rows.push(SyncRow::NewKey);
        rows.push(SyncRow::Stop);
        rows
    }

    /// What sync is doing, in a line (`None`: all is well, or sync is off).
    pub fn sync_problem(&self) -> Option<String> {
        self.sync.as_ref()?;
        let name = |id: &str| self.device_name(id);
        let mut problems: Vec<String> = Vec::new();
        if let Some(error) = &self.sync_error {
            problems.push(format!("Sync failed: {error}"));
        }
        if let Some((_, started)) = self.sync_running
            && self.ctx.now * 1000 - started >= 30_000
        {
            problems.push("Waiting for the sync folder: it isn't answering".to_string());
        }
        let Some(report) = &self.sync_report else { return (!problems.is_empty()).then(|| problems.join(" · ")) };
        match &report.paused {
            None => {}
            Some(Pause::Returning(_) | Pause::MassChange { .. } | Pause::CopiedDatabase) => {
                problems.push("Sync paused: press r to answer its question".to_string())
            }
            Some(Pause::FolderMissing) => problems.push("Folder not found: changes wait here".to_string()),
            Some(Pause::NewerFormat { device }) => problems.push(format!("{} runs a newer omatodo: update omatodo here", name(device))),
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
            problems.push(format!("{}'s clock is ahead: set it right", name(device)));
        }
        (!problems.is_empty()).then(|| problems.join(" · "))
    }

    fn device_name(&self, id: &str) -> String {
        let Some(engine) = &self.sync else { return id.to_string() };
        engine.devices().unwrap_or_default().into_iter().find(|d| d.id == id).map_or_else(|| id.to_string(), |d| d.name)
    }

    pub(super) fn open_sync(&mut self) {
        self.mode = Mode::Sync(0);
    }

    /// After a sync round: a pause that needs the person opens its question (once).
    pub(super) fn ask_about(&mut self, pause: Option<&Pause>) -> bool {
        let question = match pause {
            Some(Pause::Returning(reason)) => {
                let by = match reason {
                    ReturnReason::Removed { by, .. } => Some(self.device_name(by)),
                    _ => None,
                };
                SyncQuestion::Return { reason: reason.clone(), by }
            }
            Some(Pause::MassChange { device, removed }) => {
                SyncQuestion::MassChange { device: device.clone(), name: self.device_name(device), removed: *removed }
            }
            Some(Pause::CopiedDatabase) => SyncQuestion::Copied,
            _ => return false,
        };
        if self.asked.as_ref() == Some(&question) || self.mode != Mode::Normal {
            return false;
        }
        self.asked = Some(question.clone());
        self.mode = Mode::SyncQuestion(question);
        true
    }

    pub(super) fn on_sync_key(&mut self, cursor: usize, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        let rows = self.sync_rows();
        let last = rows.len().saturating_sub(1);
        let cursor = cursor.min(last);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | ',') => {}
            KeyCode::Char('j') | KeyCode::Down => self.mode = Mode::Sync((cursor + 1).min(last)),
            KeyCode::Char('k') | KeyCode::Up => self.mode = Mode::Sync(cursor.saturating_sub(1)),
            KeyCode::Char('r') => {
                // The question put off with "later", asked again.
                let paused = self.sync_report.as_ref().and_then(|r| r.paused.clone());
                self.asked = None;
                if !self.ask_about(paused.as_ref()) {
                    self.mode = Mode::Sync(cursor);
                }
            }
            KeyCode::Char('d') => match &rows[cursor] {
                SyncRow::Device { id, name, .. } => self.mode = Mode::SyncQuestion(SyncQuestion::RemoveDevice { id: id.clone(), name: name.clone() }),
                SyncRow::ThisDevice | SyncRow::Stop => self.mode = Mode::SyncQuestion(SyncQuestion::Leave),
                _ => self.mode = Mode::Sync(cursor),
            },
            KeyCode::Enter | KeyCode::Char('l' | ' ') => match &rows[cursor] {
                SyncRow::Folder if self.sync.is_none() => {
                    if self.sync_context.is_none() {
                        self.status = Some("Sync can't be set up here".to_string());
                        return Ok(());
                    }
                    self.sync_flow = Some(SyncFlow::default());
                    let first = suggested_folders().into_iter().next().unwrap_or_default();
                    self.mode = Mode::Prompt(PromptKind::SyncFolder, LineEditor::new(&first));
                }
                SyncRow::ChangePassphrase => self.mode = Mode::Prompt(PromptKind::SyncNewPassphrase, LineEditor::new("")),
                SyncRow::NewKey => self.mode = Mode::SyncQuestion(SyncQuestion::NewKey),
                SyncRow::Stop => self.mode = Mode::SyncQuestion(SyncQuestion::Leave),
                SyncRow::Device { id, name, .. } => {
                    self.mode = Mode::SyncQuestion(SyncQuestion::RemoveDevice { id: id.clone(), name: name.clone() })
                }
                _ => self.mode = Mode::Sync(cursor),
            },
            _ => self.mode = Mode::Sync(cursor),
        }
        let _ = now;
        Ok(())
    }

    pub(super) fn on_sync_question_key(&mut self, question: SyncQuestion, key: KeyEvent, now: DateTime<Local>) -> Result<()> {
        let now_ms = now.timestamp_millis();
        let pressed = match key.code {
            KeyCode::Char(c) => c,
            KeyCode::Enter => '\n',
            KeyCode::Esc => '\x1b',
            _ => '\0',
        };
        match (&question, pressed) {
            (SyncQuestion::Join { .. }, 'm' | 's' | 'k') => {
                let choice = match pressed {
                    'm' => JoinChoice::Merge,
                    's' => JoinChoice::UseShared,
                    _ => JoinChoice::KeepMine,
                };
                let flow = self.sync_flow.take().unwrap_or_default();
                let name = self.sync_name.take().unwrap_or_else(crate::sync::device_name);
                let engine = match self.here() {
                    Some(here) => here.resolve_join(&flow.folder, &flow.passphrase, &name, choice, now_ms)?,
                    None => return Ok(()),
                };
                self.turned_on(engine);
            }
            (SyncQuestion::Return { reason: ReturnReason::NewKey, .. }, 'p' | '\n') => {
                self.mode = Mode::Prompt(PromptKind::SyncRejoin, LineEditor::new(""));
            }
            (SyncQuestion::Return { reason: ReturnReason::NewKey, .. }, 'u' | 'm') => self.mode = Mode::SyncQuestion(question),
            (SyncQuestion::NewKey, 'y') => self.mode = Mode::Prompt(PromptKind::SyncNewKey, LineEditor::new("")),
            (SyncQuestion::NewKey, _) => self.mode = Mode::Sync(0),
            (SyncQuestion::Return { .. }, 'u' | 'm') => {
                let choice = if pressed == 'u' { ReturnChoice::CatchUp } else { ReturnChoice::Merge };
                if self.here().is_none() {
                    return Ok(());
                }
                let Some(engine) = self.sync.take() else { return Ok(()) };
                let res = self.here().expect("checked").resolve_return(engine, choice, now_ms);
                match res {
                    Ok(engine) => {
                        self.asked = None;
                        self.turned_on(engine);
                    }
                    Err(e) => {
                        self.sync = self.here().and_then(|h| h.open().ok().flatten());
                        return Err(e);
                    }
                }
            }
            (SyncQuestion::MassChange { device, .. }, 'a') => {
                if let Some(engine) = &self.sync {
                    engine.approve_mass_change(&self.store, device)?;
                }
                self.asked = None;
                self.sync_due = true;
            }
            (SyncQuestion::Copied, '\n' | 's') => {
                // Set up again as a new device: the folder is asked for (prefilled), then the rest.
                self.sync_flow = Some(SyncFlow::default());
                let folder = self.store.sync_state("folder")?.map(PathBuf::from).and_then(|f| f.parent().map(Path::to_path_buf));
                let shown = folder.as_deref().map(short_path).unwrap_or_default();
                self.mode = Mode::Prompt(PromptKind::SyncFolder, LineEditor::new(&shown));
            }
            (SyncQuestion::RemoveDevice { id, name }, 'y') => {
                if let (Some(here), Some(engine)) = (self.here(), self.sync.as_ref()) {
                    here.remove(engine, id, now_ms)?;
                }
                self.status = Some(format!("Removed {name}: its changes are no longer waited for"));
                self.mode = Mode::Sync(0);
            }
            (SyncQuestion::Leave, 'y') => {
                if self.here().is_none() {
                    return Ok(());
                }
                if let Some(engine) = self.sync.take()
                    && let Err(e) = self.here().expect("checked").leave(engine)
                {
                    self.sync = self.here().and_then(|h| h.open().ok().flatten());
                    return Err(e);
                }
                self.sync_report = None;
                self.status = Some("Sync is off on this device".to_string());
                self.mode = Mode::Sync(0);
            }
            (SyncQuestion::RemoveDevice { .. } | SyncQuestion::Leave, _) => self.mode = Mode::Sync(0),
            (SyncQuestion::Join { .. }, '\x1b' | 'n') => {
                self.sync_flow = None;
                self.sync_name = None;
            }
            (_, '\x1b' | 'n') => {}
            _ => self.mode = Mode::SyncQuestion(question),
        }
        Ok(())
    }

    /// Sync is on (again): watch its folder, show the device list.
    fn turned_on(&mut self, engine: crate::sync::engine::Engine) {
        self.watch_request = Some(engine.layout.root.clone());
        self.set_sync(Some(engine));
        self.undo.clear();
        self.redo.clear();
        self.status = Some("Sync is on".to_string());
        self.mode = Mode::Sync(0);
    }

    pub(super) fn submit_sync_prompt(&mut self, kind: PromptKind, text: &str, now: DateTime<Local>) -> Result<()> {
        let now_ms = now.timestamp_millis();
        match kind {
            PromptKind::SyncFolder => {
                let folder = expand(text);
                if !folder.is_dir() {
                    self.status = Some("That folder doesn't exist: pick the folder your sync tool keeps".to_string());
                    self.mode = Mode::Prompt(PromptKind::SyncFolder, LineEditor::new(text));
                    return Ok(());
                }
                let mut flow = self.sync_flow.take().unwrap_or_default();
                flow.joining = folder.join(DIR).join("key.age").exists();
                flow.folder = folder;
                self.sync_flow = Some(flow);
                self.mode = Mode::Prompt(PromptKind::SyncPassphrase, LineEditor::new(""));
            }
            PromptKind::SyncPassphrase => {
                if text.is_empty() {
                    self.mode = Mode::Prompt(PromptKind::SyncPassphrase, LineEditor::new(""));
                    return Ok(());
                }
                let mut flow = self.sync_flow.take().unwrap_or_default();
                if !flow.joining
                    && let Some(problem) = crate::sync::setup::passphrase_problem(text)
                {
                    self.sync_flow = Some(flow);
                    self.status = Some(problem);
                    self.mode = Mode::Prompt(PromptKind::SyncPassphrase, LineEditor::new(""));
                    return Ok(());
                }
                flow.passphrase = text.to_string();
                let next = if flow.joining { PromptKind::SyncName } else { PromptKind::SyncPassphraseAgain };
                self.sync_flow = Some(flow);
                let prefill = if next == PromptKind::SyncName { crate::sync::device_name() } else { String::new() };
                self.mode = Mode::Prompt(next, LineEditor::new(&prefill));
            }
            PromptKind::SyncPassphraseAgain => {
                let matches = self.sync_flow.as_ref().is_some_and(|f| text == f.passphrase);
                if !matches {
                    if let Some(flow) = &mut self.sync_flow {
                        flow.passphrase.clear();
                    }
                    self.status = Some("The two passphrases differ: type it again".to_string());
                    self.mode = Mode::Prompt(PromptKind::SyncPassphrase, LineEditor::new(""));
                    return Ok(());
                }
                self.mode = Mode::Prompt(PromptKind::SyncName, LineEditor::new(&crate::sync::device_name()));
            }
            PromptKind::SyncName => {
                let name = if text.is_empty() { crate::sync::device_name() } else { text.to_string() };
                let Some(flow) = self.sync_flow.take() else { return Ok(()) };
                let Some(here) = self.here() else { return Ok(()) };
                if !flow.joining {
                    let engine = here.start(&flow.folder, &flow.passphrase, &name, now_ms)?;
                    self.turned_on(engine);
                    return Ok(());
                }
                match here.join(&flow.folder, &flow.passphrase, &name, now_ms) {
                    Ok(Joined::Ready(engine)) => {
                        self.turned_on(engine);
                    }
                    Ok(Joined::Ask { local, shared }) => {
                        self.sync_flow = Some(flow);
                        self.sync_name = Some(name);
                        self.mode = Mode::SyncQuestion(SyncQuestion::Join { local, shared });
                    }
                    Err(e) if e.downcast_ref::<CryptoError>() == Some(&CryptoError::WrongPassphrase) => {
                        // Keep folder/joining for retry, drop the wrong passphrase.
                        self.sync_flow = Some(SyncFlow { folder: flow.folder.clone(), passphrase: String::new(), joining: flow.joining });
                        self.status = Some("That passphrase doesn't unlock this folder".to_string());
                        self.mode = Mode::Prompt(PromptKind::SyncPassphrase, LineEditor::new(""));
                    }
                    Err(e) => return Err(e),
                }
            }
            PromptKind::SyncNewPassphrase => {
                if text.is_empty() {
                    self.sync_flow = None;
                    self.mode = Mode::Sync(0);
                    return Ok(());
                }
                if let Some(problem) = crate::sync::setup::passphrase_problem(text) {
                    self.status = Some(problem);
                    self.mode = Mode::Prompt(PromptKind::SyncNewPassphrase, LineEditor::new(""));
                    return Ok(());
                }
                let mut flow = SyncFlow::default();
                flow.passphrase = text.to_string();
                self.sync_flow = Some(flow);
                self.mode = Mode::Prompt(PromptKind::SyncNewPassphraseAgain, LineEditor::new(""));
            }
            PromptKind::SyncRejoin => {
                if self.here().is_none() {
                    return Ok(());
                }
                let Some(engine) = self.sync.take() else { return Ok(()) };
                // The engine goes back if the passphrase is wrong (rejoin takes it).
                let layout_engine = self.here().and_then(|h| h.open().ok().flatten());
                match self.here().expect("checked").rejoin(engine, text, now_ms) {
                    Ok(engine) => {
                        self.asked = None;
                        self.turned_on(engine);
                    }
                    Err(e) if e.downcast_ref::<CryptoError>() == Some(&CryptoError::WrongPassphrase) => {
                        self.sync = layout_engine;
                        self.status = Some("That passphrase doesn't unlock this folder".to_string());
                        self.mode = Mode::Prompt(PromptKind::SyncRejoin, LineEditor::new(""));
                    }
                    Err(e) => {
                        self.sync = layout_engine;
                        return Err(e);
                    }
                }
            }
            PromptKind::SyncNewKey => {
                if let Some(problem) = crate::sync::setup::passphrase_problem(text) {
                    self.status = Some(problem);
                    self.mode = Mode::Prompt(PromptKind::SyncNewKey, LineEditor::new(""));
                    return Ok(());
                }
                let mut flow = SyncFlow::default();
                flow.passphrase = text.to_string();
                self.sync_flow = Some(flow);
                self.mode = Mode::Prompt(PromptKind::SyncNewKeyAgain, LineEditor::new(""));
            }
            PromptKind::SyncNewKeyAgain => {
                let flow = self.sync_flow.take().unwrap_or_default();
                if text != flow.passphrase {
                    self.status = Some("The two passphrases differ: type it again".to_string());
                    self.mode = Mode::Prompt(PromptKind::SyncNewKey, LineEditor::new(""));
                    return Ok(());
                }
                if self.here().is_none() {
                    return Ok(());
                }
                let Some(engine) = self.sync.take() else { return Ok(()) };
                let res = self.here().expect("checked").new_key(engine, text, now_ms);
                match res {
                    Ok(engine) => {
                        self.turned_on(engine);
                        self.status = Some("New key: every other device asks for the new passphrase once".to_string());
                    }
                    Err(e) => {
                        self.sync = self.here().and_then(|h| h.open().ok().flatten());
                        return Err(e);
                    }
                }
            }
            PromptKind::SyncNewPassphraseAgain => {
                let flow = self.sync_flow.take().unwrap_or_default();
                if text != flow.passphrase {
                    self.status = Some("The two passphrases differ: type it again".to_string());
                    self.mode = Mode::Prompt(PromptKind::SyncNewPassphrase, LineEditor::new(""));
                    return Ok(());
                }
                if let (Some(here), Some(engine)) = (self.here(), self.sync.as_ref()) {
                    here.change_passphrase(engine, text)?;
                    self.status = Some(
                        "Passphrase changed for devices that join from now on; devices already set up keep their key".to_string(),
                    );
                }
                self.mode = Mode::Sync(0);
            }
            _ => {}
        }
        Ok(())
    }
}
