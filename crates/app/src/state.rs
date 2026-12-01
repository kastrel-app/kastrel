//! App-level types: navigation, background messages, jobs and undo actions.
use crate::i18n::tr;
use kastrel_core::deps::Combo;
use kastrel_core::ecosystem::{Ecosystem, Game};
use kastrel_core::manifest::InstalledMod;
use kastrel_core::thunderstore::PackageList;
use kastrel_core::Error;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Installed,
    Browse,
    Configs,
    ConfigEdit(PathBuf),
    Downloads,
    Settings,
    Help,
}

impl Page {
    /// Pages that live inside a game (shown below the game header).
    pub fn is_game_page(&self) -> bool {
        matches!(self, Page::Installed | Page::Browse | Page::Configs | Page::ConfigEdit(_))
    }
}

/// A history entry: which game (settings identifier) and which page.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub game: Option<String>,
    pub page: Page,
}

#[derive(Default)]
pub struct History {
    pub entries: Vec<Location>,
    pub index: usize,
}

impl History {
    pub fn current(&self) -> Option<&Location> {
        self.entries.get(self.index)
    }
    pub fn push(&mut self, loc: Location) {
        if self.current() == Some(&loc) {
            return;
        }
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(loc);
        self.index = self.entries.len() - 1;
    }
    pub fn can_back(&self) -> bool {
        self.index > 0
    }
    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }
}

#[derive(Clone, Debug)]
pub enum JobState {
    Queued,
    Downloading { name: String, pct: f32, total: u64, extracting: bool },
    Installing { i: usize, n: usize, name: String },
    Done,
    Failed(Error),
}

pub struct Job {
    pub id: usize,
    pub title: String,
    pub game: String,
    pub profile: String,
    pub combos: Vec<Combo>,
    pub state: JobState,
}

impl Job {
    pub fn active(&self) -> bool {
        !matches!(self.state, JobState::Done | JobState::Failed(_))
    }
}

impl JobState {
    /// How far along, 0 to 100: downloading is the first 80 %, installing the rest.
    pub fn progress(&self) -> f32 {
        match self {
            JobState::Queued => 0.,
            JobState::Downloading { pct, .. } => pct * 0.8,
            JobState::Installing { i, n, .. } => 80. + 20. * (*i as f32 / (*n).max(1) as f32),
            JobState::Done | JobState::Failed(_) => 100.,
        }
    }

    /// A short line for small places: "Downloading 42 %", "Installing 3/12".
    pub fn short(&self) -> String {
        match self {
            JobState::Queued => tr("Waiting…").into(),
            JobState::Downloading { pct, extracting, .. } => format!("{} {:.0} %", if *extracting { tr("Extracting") } else { tr("Downloading") }, pct),
            JobState::Installing { i, n, .. } => format!("{} {}/{n}", tr("Installing"), (i + 1).min(*n)),
            JobState::Done => tr("Download complete").into(),
            JobState::Failed(_) => tr("Failed").into(),
        }
    }
}

/// The active jobs of a game (and profile) taken together: progress 0 to 100 and a line.
pub fn jobs_progress<'a>(jobs: impl Iterator<Item = &'a Job>) -> Option<(f32, String)> {
    let active: Vec<&Job> = jobs.filter(|j| j.active()).collect();
    if active.is_empty() {
        return None;
    }
    let pct = active.iter().map(|j| j.state.progress()).sum::<f32>() / active.len() as f32;
    let line = if active.len() == 1 { active[0].state.short() } else { format!("{} · {:.0} %", plural(active.len(), "download"), pct) };
    Some((pct, line))
}

/// Reversible user actions (Ctrl+Z / Ctrl+Y).
#[derive(Clone, Debug)]
pub enum UndoAction {
    Toggle { game: String, profile: String, names: Vec<String>, enabled: bool },
    Reorder { game: String, profile: String, before: Vec<String>, after: Vec<String> },
    Uninstall { game: String, profile: String, mods: Vec<(usize, InstalledMod)> },
    ProfileDelete { game: String, name: String, trashed: PathBuf },
    ProfileRename { game: String, old: String, new: String },
    ProfileCreate { game: String, name: String },
}

impl UndoAction {
    pub fn label(&self) -> String {
        match self {
            UndoAction::Toggle { names, enabled, .. } => {
                format!("{} {}", if *enabled { tr("Enable") } else { tr("Disable") }, plural(names.len(), "mod"))
            }
            UndoAction::Reorder { .. } => tr("Reorder mods").into(),
            UndoAction::Uninstall { mods, .. } => format!("{} {}", tr("Uninstall"), plural(mods.len(), "mod")),
            UndoAction::ProfileDelete { name, .. } => format!("{} \"{name}\"", tr("Delete profile")),
            UndoAction::ProfileRename { old, new, .. } => format!("{}: \"{old}\" → \"{new}\"", tr("Rename")),
            UndoAction::ProfileCreate { name, .. } => format!("{} \"{name}\"", tr("Create a profile")),
        }
    }
}

pub fn plural(n: usize, word: &str) -> String {
    if crate::i18n::locale() == "de" {
        let (one, many) = match word {
            "mod" => ("Mod", "Mods"),
            "game" => ("Spiel", "Spiele"),
            "file" => ("Datei", "Dateien"),
            "setting" => ("Einstellung", "Einstellungen"),
            "package" => ("Paket", "Pakete"),
            "profile" => ("Profil", "Profile"),
            "download" => ("Download", "Downloads"),
            other => (other, other),
        };
        return if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    }
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// Time played, short: "45 min", "3 h 20 min" ("45 Min.", "3 Std. 20 Min.").
pub fn played_text(seconds: u64) -> String {
    let de = crate::i18n::locale() == "de";
    let (h, m) = (seconds / 3600, seconds % 3600 / 60);
    let (hu, mu) = if de { ("Std.", "Min.") } else { ("h", "min") };
    match (h, m) {
        (0, 0) => if de { "unter 1 Min.".into() } else { "under 1 min".into() },
        (0, m) => format!("{m} {mu}"),
        (h, 0) => format!("{h} {hu}"),
        (h, m) => format!("{h} {hu} {m} {mu}"),
    }
}

/// Messages from background threads to the UI.
pub enum Msg {
    PackagesLoaded { sid: String, list: Arc<PackageList> },
    SyncStatus { sid: String, label: Option<String> },
    SyncFailed { sid: String, error: Error },
    JobState { id: usize, state: JobState },
    JobFinished { id: usize, game: String, profile: String, result: Result<Vec<InstalledMod>, Error> },
    Mods { game: String, profile: String, mods: Vec<InstalledMod>, undo: Option<UndoAction> },
    Error(Error),
    Toast(String),
    Ecosystem(Arc<Ecosystem>),
    Readme { key: String, text: Result<String, Error> },
    CodeExported(Result<String, Error>),
    ImportLoaded(Result<(PathBuf, kastrel_core::export::ExportFormat), Error>),
    ImportDone { game: String, profile: String, result: Result<(), Error> },
    ProfilesChanged { game: String, select: Option<String> },
    GameLaunched { game: Arc<Game> },
    Cdn(Option<String>),
    Storage { folder: String, usage: kastrel_core::misc::StorageUsage, drives: Vec<kastrel_core::misc::DriveInfo> },
    MoveProgress { done: u64, total: u64 },
    MoveDone { folder: String, target: PathBuf, result: Result<(), Error> },
    Installed(std::sync::Arc<kastrel_core::detect::Installed>),
    UpdateChecked { manual: bool, result: Result<Option<kastrel_core::update::Release>, Error> },
    UpdateProgress { done: u64, total: u64 },
    UpdateInstalled(Result<(), Error>),
    /// "Check connection" in the Archipelago dialog finished.
    ApChecked(Result<crate::archipelago::CheckOutcome, Error>),
    /// A newer Archipelago recipe list was downloaded.
    ApRecipes,
}

/// Self-update progress shown in the status bar.
#[derive(Clone, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    Available(kastrel_core::update::Release),
    Downloading { release: kastrel_core::update::Release, done: u64, total: u64 },
    /// Installed, takes effect after a restart.
    Ready(kastrel_core::update::Release),
}

/// Serial worker for profile-modifying operations.
#[derive(Clone)]
pub struct Worker {
    tx: Sender<Box<dyn FnOnce() + Send>>,
}

impl Worker {
    pub fn new() -> Self {
        let (tx, rx) = channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new()
            .name("kastrel-worker".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job();
                }
            })
            .unwrap();
        Self { tx }
    }
    pub fn run(&self, f: impl FnOnce() + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
    }
}
