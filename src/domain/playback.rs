//! A music player as the app sees it: what it plays, and what it can be told to do.

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    /// Jump to this second of the current song.
    Seek(f64),
    /// Play a record from one of its songs (only players with [`Playing::remote`]).
    PlayAt(PlayAt),
}

/// Where to start playing a record.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayAt {
    /// The album or playlist to play from, or `None` to play `uris` as a queue.
    pub context: Option<String>,
    pub uris: Vec<String>,
    /// The song to start from, if known: safer than `index` when the context's songs don't
    /// line up with the record's.
    pub offset_uri: Option<String>,
    /// The song, counted from the start of the context (or of `uris`).
    pub index: usize,
    /// Seconds into it.
    pub position: f64,
}

/// A song coming up in the player's queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub title: String,
    pub artist: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    /// Which player it is, to send it commands (unique among the open players).
    pub id: String,
    /// The player, as shown to the user ("Spotify").
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Seconds into the song, if the player says.
    pub position: Option<f64>,
    /// Length of the song in seconds, if the player says.
    pub duration: Option<f64>,
    /// The song's Spotify URI, and the album or playlist it plays from.
    pub track_uri: Option<String>,
    pub context_uri: Option<String>,
    /// Controlled through the service's API rather than the system's media controls: it
    /// can be told to play any record from any song ([`Command::PlayAt`]).
    pub remote: bool,
}

/// What went wrong talking to a [`Remote`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    target_arch = "wasm32",
    expect(dead_code, reason = "the web reaches no service's player")
)]
pub enum RemoteError {
    /// The login is no longer valid: the remote is dropped until the user logs in again.
    LoggedOut,
    /// Too many calls: wait this long.
    RateLimited(std::time::Duration),
    Other(String),
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoggedOut => write!(f, "logged out"),
            Self::RateLimited(wait) => write!(f, "too many calls, wait {} s", wait.as_secs()),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

/// A player reached through a service's API instead of the system's media controls (Spotify,
/// on any of the user's devices): it can be told to play any record ([`Command::PlayAt`]).
/// Its calls block: they're made on the player sync's own thread.
#[cfg_attr(
    target_arch = "wasm32",
    expect(dead_code, reason = "the web reaches no service's player")
)]
pub trait Remote: Send {
    /// The app it stands for: the media controls' player of that name is left out.
    fn app(&self) -> &'static str;

    /// The [`Playing::id`] it reports itself with, and takes commands at.
    fn id(&self) -> &'static str;

    /// What it plays now, if anything.
    fn playing(&self) -> Result<Option<Playing>, RemoteError>;

    /// The songs coming up next.
    fn queue(&self) -> Result<Vec<Queued>, RemoteError>;

    fn send(&self, command: &Command) -> Result<(), RemoteError>;
}
