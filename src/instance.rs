//! A single player for each user: a second program gives what it was asked to the first one.
//!
//! The first one holds a lock, which the system frees whatever its end, and listens on a local socket.
//! When something goes wrong there, the player starts as if it was alone.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use interprocess::local_socket::{GenericFilePath, ListenerOptions, Name, Stream, prelude::*};
use serde::{Deserialize, Serialize};

/// How long the first one may take to listen, once it has the lock.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the version before an update may take to end.
const END: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_millis(50);
/// Of a request, in bytes. Far more than the system lets a command line have.
const LONGEST: u64 = 16 << 20;
/// What the first one answers once it has a whole request.
const RECEIVED: u8 = b'+';

/// What the outside can ask the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Goes on when it is paused, and does nothing when it already plays.
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    /// Shows the player in front of the other programs.
    Raise,
}

/// The options of the command line.
pub const OPTIONS: [(&str, Action); 6] = [
    ("--play", Action::Play),
    ("--pause", Action::Pause),
    ("--play-pause", Action::PlayPause),
    ("--stop", Action::Stop),
    ("--next", Action::Next),
    ("--previous", Action::Previous),
];
pub const ADD: &str = "--add";

/// What a command line asks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Request {
    pub files: Vec<OsString>,
    /// The files go to the end of the playlist, instead of taking its place.
    pub add: bool,
    /// After the files.
    pub actions: Vec<Action>,
}

impl Request {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(PathBuf::from).collect()
    }

    /// Only makes sense for a player that is already there.
    pub fn needs_a_player(&self) -> bool {
        let starts = |action: &Action| matches!(action, Action::Play | Action::PlayPause);
        self.files.is_empty() && !self.actions.is_empty() && !self.actions.iter().any(starts)
    }

    /// The command line that asks the same.
    pub fn arguments(&self) -> Vec<OsString> {
        let add = self.add.then(|| ADD.into());
        let options = OPTIONS.iter();
        let options = self
            .actions
            .iter()
            .filter_map(|action| Some(options.clone().find(|(_, a)| a == action)?.0.into()));
        add.into_iter()
            .chain(options)
            .chain(self.files.iter().cloned())
            .collect()
    }
}

type Wake = Box<dyn Fn() + Send + Sync>;

/// The first player.
pub struct Instance {
    requests: Receiver<Request>,
    wake: Arc<OnceLock<Wake>>,
    /// Freed when the program ends.
    _lock: Option<File>,
}

pub enum Start {
    /// This program is the first one.
    First(Instance),
    /// Another one has the request.
    Given,
}

impl Instance {
    /// `restarted`: takes the place of a program that ends, instead of giving it the request.
    pub fn start(folder: &Path, request: &Request, restarted: bool) -> Start {
        let lock = match lock(folder, if restarted { END } else { Duration::ZERO }) {
            Ok(Some(lock)) => lock,
            Ok(None) if give(folder, request).is_ok() => return Start::Given,
            _ => return Start::First(Self::alone()),
        };
        let mut first = Self::alone();
        let (sender, requests) = channel();
        if listen(folder, sender, first.wake.clone()).is_ok() {
            first.requests = requests;
        }
        first._lock = Some(lock);
        Start::First(first)
    }

    /// Whether another player would receive a request.
    pub fn exists(folder: &Path) -> bool {
        matches!(lock(folder, Duration::ZERO), Ok(None))
    }

    /// Nobody can reach it.
    fn alone() -> Self {
        Self {
            requests: channel().1,
            wake: Arc::default(),
            _lock: None,
        }
    }

    /// Called after each request, from another thread.
    pub fn on_request(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.wake.set(Box::new(wake));
    }

    pub fn next(&self) -> Option<Request> {
        self.requests.try_recv().ok()
    }
}

/// `None`: another program has it.
fn lock(folder: &Path, patience: Duration) -> io::Result<Option<File>> {
    fs::create_dir_all(folder)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("instance.lock"))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) if start.elapsed() < patience => {
                std::thread::sleep(RETRY);
            }
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

fn socket(folder: &Path) -> PathBuf {
    if cfg!(windows) {
        use sha2::{Digest as _, Sha256};
        // Pipes have no folders. That of the data tells users apart.
        let digest = Sha256::digest(folder.as_os_str().as_encoded_bytes());
        let id: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        PathBuf::from(format!(r"\\.\pipe\power-llama-{id}"))
    } else {
        folder.join("instance.sock")
    }
}

fn name(path: &Path) -> io::Result<Name<'_>> {
    path.to_fs_name::<GenericFilePath>()
}

fn listen(folder: &Path, sender: Sender<Request>, wake: Arc<OnceLock<Wake>>) -> io::Result<()> {
    let path = socket(folder);
    // Left by a program that was killed. Nobody listens there: this one has the lock.
    if cfg!(unix) {
        let _ = fs::remove_file(&path);
    }
    let listener = ListenerOptions::new().name(name(&path)?).create_sync()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (sender, wake) = (sender.clone(), wake.clone());
            // Its own thread: a program that says nothing does not stop the others.
            std::thread::spawn(move || {
                if let Ok(request) = receive(stream)
                    && sender.send(request).is_ok()
                    && let Some(wake) = wake.get()
                {
                    wake();
                }
            });
        }
    });
    Ok(())
}

fn receive(mut stream: Stream) -> io::Result<Request> {
    let mut length = [0; 8];
    stream.read_exact(&mut length)?;
    let mut text = Vec::new();
    let length = u64::from_le_bytes(length).min(LONGEST);
    (&mut stream).take(length).read_to_end(&mut text)?;
    let request = serde_json::from_slice(&text)?;
    stream.write_all(&[RECEIVED])?;
    Ok(request)
}

fn give(folder: &Path, request: &Request) -> io::Result<()> {
    let path = socket(folder);
    let start = Instant::now();
    let mut stream = loop {
        match Stream::connect(name(&path)?) {
            Ok(stream) => break stream,
            Err(error) if start.elapsed() > PATIENCE => return Err(error),
            Err(_) => std::thread::sleep(RETRY),
        }
    };
    let text = serde_json::to_vec(request)?;
    stream.write_all(&(text.len() as u64).to_le_bytes())?;
    stream.write_all(&text)?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;
    if answer == [RECEIVED] {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_one_receives_what_the_others_are_asked() {
        let folder = std::env::temp_dir().join(format!("power-llama-one-{}", std::process::id()));
        assert!(!Instance::exists(&folder));
        // Left by a program that was killed.
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("instance.sock"), "").unwrap();
        let start = |request: &Request| Instance::start(&folder, request, false);
        let Start::First(first) = start(&Request::default()) else {
            panic!("there is no other");
        };
        assert!(Instance::exists(&folder));
        let (woken, wakes) = channel();
        first.on_request(move || woken.send(()).unwrap());

        let request = Request {
            files: vec!["/music/é \"1\".mp3".into(), "http://a/b".into()],
            add: true,
            actions: vec![Action::Next, Action::Raise],
        };
        assert!(matches!(start(&request), Start::Given));
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first.next(), Some(request));
        assert_eq!(first.next(), None);

        // The new version waits for the end of the old one.
        let ending = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        let new = Instance::start(&folder, &Request::default(), true);
        assert!(ending.is_finished());
        let Start::First(new) = new else {
            panic!("the old one ended");
        };
        assert!(new._lock.is_some());
        drop(new);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_request_goes_through_a_command_line() {
        let request = Request {
            files: vec!["a.mp3".into()],
            add: true,
            actions: vec![Action::Play],
        };
        assert_eq!(request.arguments(), ["--add", "--play", "a.mp3"]);
        assert!(!request.needs_a_player());
        let only = |action| Request {
            actions: vec![action],
            ..Request::default()
        };
        assert!(only(Action::Next).needs_a_player());
        assert!(!only(Action::PlayPause).needs_a_player());
        assert!(!Request::default().needs_a_player());
    }
}
