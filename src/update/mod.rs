//! Looks for new versions in the releases of the repository, and installs them.

pub mod install;
pub mod release;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use release::{Latest, Release};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Network(String),
    Status(u16),
    Answer,
    Damaged,
    /// The release is not signed, or not by us.
    Signature,
    Write(String),
}

impl Error {
    /// Key of the text, and its detail.
    pub fn message(&self) -> (&'static str, String) {
        match self {
            Self::Network(detail) => ("error-network", detail.clone()),
            Self::Status(code) => ("error-status", code.to_string()),
            Self::Answer => ("error-answer", String::new()),
            Self::Signature => ("error-signature", String::new()),
            Self::Damaged => ("error-damaged", String::new()),
            Self::Write(detail) => ("error-write", detail.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    NoRelease,
    Available(Release),
    Downloading(String, u8),
    /// The new version takes over at the next launch.
    Installed(String),
    Failed(Error),
}

pub struct Updater {
    state: Arc<Mutex<State>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// What an update replaces, if this program can be replaced.
    pub program: Option<PathBuf>,
}

impl Updater {
    /// `wake` is called after each change, from another thread.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::default(),
            wake: Arc::new(wake),
            program: install::program(),
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn is_busy(&self) -> bool {
        matches!(
            self.state(),
            State::Checking | State::Downloading(..) | State::Installed(_)
        )
    }

    /// Looks for a newer version. `install`: also installs it when possible.
    pub fn check(&self, install: bool) {
        if self.is_busy() {
            return;
        }
        let program = self.program.clone();
        self.run(State::Checking, move |set| {
            let name: Option<&dyn Fn(&str) -> String> =
                program.is_some().then_some(&install::package_name);
            match release::latest(name)? {
                Latest::UpToDate => Ok(State::UpToDate),
                Latest::NoRelease => Ok(State::NoRelease),
                Latest::Newer(release) if install => download(program, release, set),
                Latest::Newer(release) => Ok(State::Available(release)),
            }
        });
    }

    pub fn install(&self, release: Release) {
        if self.is_busy() {
            return;
        }
        let program = self.program.clone();
        let start = State::Downloading(release.version.clone(), 0);
        self.run(start, move |set| download(program, release, set));
    }

    fn run(
        &self,
        start: State,
        work: impl FnOnce(&dyn Fn(State)) -> Result<State, Error> + Send + 'static,
    ) {
        let (state, wake) = (self.state.clone(), self.wake.clone());
        let set = move |new| {
            *state.lock().unwrap() = new;
            wake();
        };
        set(start);
        std::thread::spawn(move || set(work(&set).unwrap_or_else(State::Failed)));
    }
}

fn download(
    program: Option<PathBuf>,
    release: Release,
    set: &dyn Fn(State),
) -> Result<State, Error> {
    let (Some(program), Some(package)) = (program, &release.package) else {
        return Ok(State::Available(release));
    };
    let version = &release.version;
    set(State::Downloading(version.clone(), 0));
    let shown = std::cell::Cell::new(0);
    let sha256 = release::digest(package)?;
    let from = release::download(package)?;
    install::install(&program, package.size, &sha256, from, |percent| {
        if shown.replace(percent) != percent {
            set(State::Downloading(version.clone(), percent));
        }
    })?;
    Ok(State::Installed(release.version))
}
