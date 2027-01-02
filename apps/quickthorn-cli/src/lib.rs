//! Quickthorn headless CLI — the P2 proof that every headless-core capability is
//! reachable and assertable from the command line (`docs/ARCHITECTURE.md`
//! founding principle P2).
//!
//! `ls`/`sort`/`filter`/`watch` (Task 6.1-6.3) open a real local directory
//! through a genuine [`quickthorn_core::Workspace`] and drive it exclusively via
//! [`quickthorn_core::dispatch::handle_command`]/[`handle_query`] — the same
//! surface a real frontend uses (Task 8's debt repayment: group 7 had
//! temporarily moved these onto a bare `ListingSession` to keep the
//! workspace compiling while `Workspace` didn't exist as a dispatch context
//! yet; see [`open_workspace_at`]'s doc comment). `ls --provider fake`
//! (behind `dev-fixtures`) is the one deliberate exception — it predates
//! `Workspace`/`TabId` addressing entirely and stays on the one-shot
//! [`list_window`] free function; see [`run_ls_fake`]'s doc comment.
//!
//! `workspace --root <DIR>` (Task 8.1-8.3) is the stateful counterpart: it
//! opens one real [`quickthorn_core::Workspace`] and reads newline-delimited
//! `exec`/`query` directives from stdin against it, so multi-step scenarios
//! (navigate, open a second tab, select, re-sort) are scriptable from a
//! shell — see [`run_workspace`].
//!
//! `keymap resolve` (Task 8.4) and `commands list` (Task 8.5) prove the
//! keymap and registry layers headless; `drives` proves platform drive
//! enumeration headless; `discover` proves one bounded composite LAN browse
//! (eight DNS-SD types plus WS-Discovery) via an injectable discovery fixture.
//! It exits after that one snapshot; only desktop repeats discovery. Neither
//! has a wire-level `Query`/
//! `Command` representation at all (chord resolution and fuzzy registry
//! search are both absent from `quickthorn-api`'s `Query` enum, and drive /
//! discovery enumeration predate or sit beside the wire API) — see their
//! `run_*` functions' doc comments for exactly what they call instead and
//! why.
//!
//! `keymap list|set|unset|reset|preset` (tasks 8.1-8.3) close the deferral
//! registered against task 3.3: `Command::RebindKey`/`UnbindKey`/
//! `ResetKeymap` existed and were unit-tested, but no production caller ever
//! attached a `UserKeymapStore` via `Workspace::set_user_keymap_store`, so
//! dispatching them against a real workspace always answered the typed
//! `KeymapIo` "no store configured" refusal — reachable only from tests,
//! never from a terminal. [`open_keymap_workspace`] is what attaches it now.
//! `keymap list` shares its renderer with `commands list` (see
//! [`render_commands_query`]) rather than duplicating the table format; the
//! two differ only in whether the keymap is composed from the platform
//! defaults or from caller-injected `--settings-store`/`--keymap-store`
//! paths, which the override lifecycle needs to prove a listing tracks a
//! rebind rather than reading the developer's own live config.
//!
//! `copy`/`move`/`trash` and the `queue` subcommands (Tasks 10.5-10.8, Phase
//! 3C trash) are this phase's only driver for the operation queue: the
//! desktop shell refuses every file operation until the queue UI lands in
//! Phase 3B, so anything not drivable from here is not drivable at all (P2).
//! They construct an engine — sanctioned, and the only sanctioned half —
//! attach it to a [`Workspace`], and then drive it exclusively through
//! `handle_command`/`handle_query`. See [`QueueSession`] for what that costs
//! and why nothing cheaper is honest, and its `wait_for_settled` for why the
//! foreground wait blocks on the event stream and re-queries rather than
//! calling `quickthorn_ops::Engine::wait`.
//!
//! `bench` measures enumeration, re-sort and filter work on a bare
//! `ListingSession` against a generated stress tree. `--check` also
//! measures the first window and completed enumeration through a workspace
//! with Git enabled. It reports the fastest of `BENCH_CHECK_SAMPLES` samples
//! per metric and fails if any exceeds its §3 budget scaled by
//! `QUICKTHORN_BENCH_MULTIPLIER`.
//!
//! `soak` (`dev-fixtures` only, `phase-7-soak-release-gate`) is `bench`'s
//! release-gate sibling: long-running scenarios (`copy-tree`/`watch-storm`/
//! `nav-leak`/`remote-transfer`/`all`) each evaluated at `smoke` or `full`
//! scale, with PASS/FAIL/SKIPPED outcomes on distinct process exit codes
//! (see [`CliError::exit_code`]), a JSONL `--report` with host provenance,
//! and a guarded fixture root with a disk/inode preflight. See the
//! [`soak`] module for the outcome model and its own doc comment for what
//! is, and is not, wired yet.

use std::fmt;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod alias_paths;
mod attributes_split;
pub use attributes_split::{
    run_attributes, run_combine, run_split, AttributesArgs, CliSplitManifestKind, CombineArgs,
    SplitArgs,
};
mod archive_cli;
mod cmdline;
mod colors;
mod directory_sync;
#[cfg(feature = "dev-fixtures")]
mod dynamic_bench;
mod dynamic_cli;
mod edit_sessions_cli;
mod elevation;
#[cfg(feature = "dev-fixtures")]
mod file_colors_bench;
mod file_diff;
mod find_index_cli;
mod folder_tree_bench;
#[cfg(feature = "dev-fixtures")]
mod history_bench;
mod hotlist;
mod managed;
mod ops_matrix_bench;
mod project_places;
mod read_only_cli;
mod settings_cli;
mod shell_menu_cli;
#[cfg(feature = "dev-fixtures")]
mod small_file_bench;
mod space_usage_bench;
mod suggestions;
mod transfer_cli;
mod trash_bin;
#[cfg(feature = "dev-fixtures")]
mod trash_inventory_bench;
mod undo_cli;
mod updates_cli;
mod user_commands_cli;
mod vcs_cli;
pub use suggestions::SuggestionsAction;
pub use trash_bin::{
    run_trash_bin, run_trash_bin_with_trash, TrashBinAction, TrashConflictArg, TrashDirectionArg,
    TrashSortArg,
};
pub use undo_cli::{run_redo, run_undo, run_undo_list, UndoArgs};

/// Named subcommands under `quickthorn-cli bench` (for example `bench trash-inventory`).
#[derive(Subcommand, Debug)]
pub enum BenchTarget {
    /// Open, sort, filter, and page a 150,000-item deterministic FakeTrash inventory.
    TrashInventory {
        /// Number of FakeTrash items to seed (default 150,000).
        #[arg(long, default_value_t = 150_000)]
        items: usize,
        /// Deterministic seed for the stress fixture.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Emit JSON instead of plain text.
        #[arg(long)]
        json: bool,
    },
}
#[cfg(test)]
mod suggestions_cli_tests;

use clap::{Args, Parser, Subcommand, ValueEnum};
use quickthorn_api::{
    ApiError, ApiErrorKind, ChordResolution, Command, ConflictDecision, ConflictPolicy,
    ConnectionInfo, ElapsedTime, EnumerationPhase, Event, HistoryFilter, JobId, JobInfo, JobState,
    JobSubmission, Observation, OpKind, PaneSide, Query, QueryResult, QueueView, QueueWindow,
    RetryAvailability, RetryOutcome, RetryRefusal, RevealWhich, SortDirection as ApiSortDirection,
    SortKey as ApiSortKey, StatusGroup, TabId, UndoState, VPathRepr, ViewHexWindow,
    ViewImageFormat, ViewImageInfo, ViewPayload, ViewResult, ViewSearchDirection, ViewSearchPhase,
    ViewSearchState, ViewTextWindow, WindowResult, WorkTotal,
};
#[cfg(feature = "dev-fixtures")]
use quickthorn_core::list_window;
#[cfg(feature = "dev-fixtures")]
use quickthorn_core::ListingSession;
use quickthorn_core::{
    build_registry, candidates_from_services, default_keymap_with_user_overrides, handle_command,
    handle_query, locations_from_snapshot, normalize_discovered_result, to_api_event,
    AutoReconnectOptions, ConnectionKind, ConnectionStore, DiscoverServicesResult, DiscoveredKind,
    EventSubscription, HotlistStore, Keymap, LocationKind, Registry, SavedConnection,
    SavedSearchStore, Workspace,
};
use quickthorn_platform::credentials::{
    sftp_account, CredentialError, CredentialStore, FakeCredentialStore, SFTP_SERVICE,
};
use quickthorn_platform::discovery::{DiscoveryProbe, FakeDiscovery, LanDiscoveryProbe};
use quickthorn_platform::drives::{
    DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
};
use quickthorn_platform::opener::{OpenerError, OsSystemOpener, SystemOpener};
use quickthorn_platform::smb_mount::{plan_smb_mount, SmbMountError};
use quickthorn_vfs::{MountTable, VPath, VfsError, VfsName, VfsProvider, WriteOptions};
use thiserror::Error;

#[cfg(feature = "dev-fixtures")]
mod soak;
#[cfg(feature = "dev-fixtures")]
pub use soak::{run_soak, SoakAction};

/// Errors from CLI argument handling and the ls stack.
#[derive(Debug, Error)]
pub enum CliError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("fixture error: {0}")]
    Fixture(String),
    #[error("invalid path: {0}")]
    Path(String),
    #[error(transparent)]
    Core(#[from] quickthorn_core::CoreError),
    #[error("{0}")]
    SmbMount(String),
    #[error(transparent)]
    Opener(#[from] OpenerError),
    #[error("{0}")]
    Msg(String),
    /// A typed refusal returned by the shared frontend API.
    #[error("{0}")]
    Api(#[from] CliApiError),
    #[error("{0}")]
    Json(String),
    #[error("{payload}")]
    JsonApi { payload: String, exit_code: i32 },
    /// The retry was submitted, but its job did not settle cleanly.
    #[error("{error}")]
    RetryJob {
        submitted: String,
        #[source]
        error: Box<CliError>,
    },
    #[error(transparent)]
    FavoritesInterchange(#[from] hotlist::Failure),
    /// A soak scenario (or `soak all`) reported SKIPPED: an unmet
    /// precondition (insufficient disk/inode headroom, an unavailable
    /// platform probe), never an assertion or budget violation — see
    /// `soak-suite` spec's "FAIL and SKIPPED are distinct outcomes". Its
    /// own [`EXIT_SOAK_SKIPPED`] exit code, not gated behind
    /// `dev-fixtures`: `CliError` is core CLI infrastructure every
    /// command's `main.rs` error path goes through, so the variant and
    /// its exit code stay available in every build even though only the
    /// (feature-gated) `soak` module ever constructs one.
    #[error("{0}")]
    Skipped(String),
}

impl From<SmbMountError> for CliError {
    fn from(error: SmbMountError) -> Self {
        Self::SmbMount(escape_cli_controls(&error.to_string()))
    }
}

fn escape_cli_controls(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_control() {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

/// [`ApiError`] kept typed while using Quickthorn's normal CLI rendering.
#[derive(Debug)]
pub struct CliApiError {
    pub kind: ApiErrorKind,
    pub target: Option<String>,
    pub reason: String,
    pub action: Option<String>,
}

impl fmt::Display for CliApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let api = ApiError {
            kind: self.kind.clone(),
            target: self.target.clone(),
            reason: self.reason.clone(),
            action: self.action.clone(),
        };
        f.write_str(&describe_api_error(&api))
    }
}

impl std::error::Error for CliApiError {}

impl From<ApiError> for CliApiError {
    fn from(error: ApiError) -> Self {
        Self {
            kind: error.kind,
            target: error.target,
            reason: error.reason,
            action: error.action,
        }
    }
}

/// Exit code for a skipped soak run. Available to the CLI in every build.
pub const EXIT_SOAK_SKIPPED: i32 = 3;

impl CliError {
    fn api_output(error: ApiError, json: bool) -> Self {
        if json {
            return match serde_json::to_string(&error) {
                Ok(payload) => Self::JsonApi {
                    payload,
                    exit_code: api_exit_code(&error.kind),
                },
                Err(error) => Self::Msg(error.to_string()),
            };
        }
        Self::Api(error.into())
    }

    /// The process exit code `main.rs` should use for this error.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Skipped(_) => EXIT_SOAK_SKIPPED,
            Self::Api(error) => api_exit_code(&error.kind),
            Self::JsonApi { exit_code, .. } => *exit_code,
            _ => 1,
        }
    }
}

fn api_exit_code(kind: &ApiErrorKind) -> i32 {
    match kind {
        ApiErrorKind::ArchivePasswordRequired { .. } => 4,
        ApiErrorKind::ArchivePasswordRejected { .. } => 5,
        ApiErrorKind::ArchiveIndexLimit { .. } => 6,
        ApiErrorKind::ArchiveNeedsLocalFile { .. } => 7,
        ApiErrorKind::ArchiveEncryptionUnsupported { .. } => 8,
        _ => 1,
    }
}

/// Password (or other secret) that never prints its value via [`Debug`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RedactedString(String);

impl fmt::Debug for RedactedString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl FromStr for RedactedString {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(s.to_owned()))
    }
}

impl From<RedactedString> for String {
    fn from(value: RedactedString) -> Self {
        value.0
    }
}

impl AsRef<str> for RedactedString {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Default SFTP connect parameters from `--sftp-*` flags / `QUICKTHORN_SFTP_*` env.
///
/// Merged into `exec locations.connect` when the directive omits fields
/// (including a bare `exec locations.connect` with no JSON).
#[derive(Clone, Default)]
pub struct SftpConnectDefaults {
    /// Hostname or IP (`QUICKTHORN_SFTP_HOST` / `--sftp-host`).
    pub host: Option<String>,
    /// TCP port (`QUICKTHORN_SFTP_PORT` / `--sftp-port`).
    pub port: Option<u16>,
    /// SSH username (`QUICKTHORN_SFTP_USER` / `--sftp-user`).
    pub username: Option<String>,
    /// Password, or the key's passphrase with `--sftp-auth key`
    /// (`QUICKTHORN_SFTP_PASSWORD` / `--sftp-password`).
    pub password: Option<RedactedString>,
    /// Sign-in method (`QUICKTHORN_SFTP_AUTH` / `--sftp-auth`). `None` → password.
    pub auth: Option<CliSftpAuth>,
    /// Private key file (`QUICKTHORN_SFTP_KEY_FILE` / `--sftp-key-file`).
    pub key_file: Option<PathBuf>,
    /// Absolute remote start path (`QUICKTHORN_SFTP_REMOTE_ROOT` / `--sftp-remote-root`).
    pub remote_root: Option<String>,
    /// Accept any SSH host key (`QUICKTHORN_SFTP_INSECURE_ACCEPT_ANY_HOST_KEY`).
    ///
    /// For fixture/e2e only — production connect verifies known_hosts.
    pub insecure_accept_any_host_key: bool,
    /// Learn unknown host key (`QUICKTHORN_SFTP_ACCEPT_NEW_HOST_KEY`).
    pub accept_new_host_key: bool,
    /// Store password in keychain after successful connect.
    pub store_password: bool,
    /// OpenSSH-format known_hosts path (`QUICKTHORN_SFTP_KNOWN_HOSTS` / `--sftp-known-hosts`).
    pub known_hosts_path: Option<PathBuf>,
}

impl fmt::Debug for SftpConnectDefaults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SftpConnectDefaults")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password)
            .field("auth", &self.auth)
            .field("key_file", &self.key_file)
            .field("remote_root", &self.remote_root)
            .field(
                "insecure_accept_any_host_key",
                &self.insecure_accept_any_host_key,
            )
            .field("accept_new_host_key", &self.accept_new_host_key)
            .field("store_password", &self.store_password)
            .field("known_hosts_path", &self.known_hosts_path)
            .finish()
    }
}

/// Merge CLI/env SFTP defaults into `locations.connect` JSON args.
///
/// Directive JSON wins over defaults for any key already present. `Null` or
/// an empty object means "use defaults only".
fn merge_locations_connect_args(
    args: serde_json::Value,
    defaults: &SftpConnectDefaults,
) -> Result<serde_json::Value, CliError> {
    let mut obj = match args {
        serde_json::Value::Null => serde_json::Map::new(),
        serde_json::Value::Object(map) => map,
        other => {
            return Err(CliError::Msg(format!(
                "locations.connect args must be a JSON object (got {other})"
            )));
        }
    };

    // Never inherit an SSH password from the environment on another transport.
    if obj
        .get("kind")
        .and_then(|v| v.as_str())
        .is_some_and(|k| k != "sftp")
    {
        return Ok(serde_json::Value::Object(obj));
    }
    if let Some(host) = defaults.host.as_ref() {
        obj.entry("host")
            .or_insert_with(|| serde_json::Value::String(host.clone()));
    }
    if let Some(port) = defaults.port {
        obj.entry("port")
            .or_insert_with(|| serde_json::Value::Number(port.into()));
    }
    if let Some(user) = defaults.username.as_ref() {
        obj.entry("username")
            .or_insert_with(|| serde_json::Value::String(user.clone()));
    }
    if let Some(pass) = defaults.password.as_ref() {
        obj.entry("password")
            .or_insert_with(|| serde_json::Value::String(pass.as_ref().to_owned()));
    }
    if let Some(auth) = defaults.auth {
        obj.entry("auth")
            .or_insert_with(|| serde_json::json!(quickthorn_api::SftpAuthMethod::from(auth)));
    }
    if let Some(key_file) = defaults.key_file.as_ref() {
        obj.entry("key_file")
            .or_insert_with(|| serde_json::Value::String(key_file.to_string_lossy().into_owned()));
    }
    if let Some(root) = defaults.remote_root.as_ref() {
        obj.entry("remote_root")
            .or_insert_with(|| serde_json::Value::String(root.clone()));
    }
    if defaults.insecure_accept_any_host_key {
        obj.entry("insecure_accept_any_host_key")
            .or_insert(serde_json::Value::Bool(true));
    }
    if defaults.accept_new_host_key {
        obj.entry("accept_new_host_key")
            .or_insert(serde_json::Value::Bool(true));
    }
    if defaults.store_password {
        obj.entry("store_password")
            .or_insert(serde_json::Value::Bool(true));
    }
    if let Some(path) = defaults.known_hosts_path.as_ref() {
        obj.entry("known_hosts_path")
            .or_insert_with(|| serde_json::Value::String(path.to_string_lossy().into_owned()));
    }

    Ok(serde_json::Value::Object(obj))
}

/// Merge workspace SFTP host-key defaults into `connections.connect` JSON.
fn merge_connections_connect_args(
    args: serde_json::Value,
    defaults: &SftpConnectDefaults,
) -> Result<serde_json::Value, CliError> {
    let mut obj = match args {
        serde_json::Value::Null => serde_json::Map::new(),
        serde_json::Value::Object(map) => map,
        other => {
            return Err(CliError::Msg(format!(
                "connections.connect args must be a JSON object (got {other})"
            )));
        }
    };

    if defaults.insecure_accept_any_host_key {
        obj.entry("insecure_accept_any_host_key")
            .or_insert(serde_json::Value::Bool(true));
    }
    if defaults.accept_new_host_key {
        obj.entry("accept_new_host_key")
            .or_insert(serde_json::Value::Bool(true));
    }
    if let Some(path) = defaults.known_hosts_path.as_ref() {
        obj.entry("known_hosts_path")
            .or_insert_with(|| serde_json::Value::String(path.to_string_lossy().into_owned()));
    }

    Ok(serde_json::Value::Object(obj))
}

/// Workspace open options for connections store + credential fixture injection.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceConnectionsOptions {
    /// Override connections TOML path (`--connections-store`). When `None`,
    /// workspace opens [`ConnectionStore::open_default`] (`data_dir()/connections.toml`).
    pub connections_store: Option<PathBuf>,
    /// Override settings TOML path (`--settings-store`). When `None`,
    /// workspace opens [`quickthorn_core::SettingsStore::open_default`]
    /// (`data_dir()/settings.toml`).
    pub settings_store: Option<PathBuf>,
    /// Override session TOML path (`--session-store`). When `None`,
    /// workspace opens [`quickthorn_core::SessionStore::open_default`]
    /// (`data_dir()/session.toml`).
    pub session_store: Option<PathBuf>,
    /// Override hotlist TOML path (`--hotlist-store`). When `None`, workspace
    /// opens [`HotlistStore::open_default`] (`data_dir()/hotlist.toml`).
    pub hotlist_store: Option<PathBuf>,
    /// Override the saved-searches JSON path (`--saved-searches-store`).
    /// When `None`, workspace opens [`SavedSearchStore::open_default`]
    /// (`data_dir()/saved-searches.json`).
    pub saved_searches_store: Option<PathBuf>,
    /// Skip auto-reconnect on workspace open (`--no-auto-reconnect`).
    pub no_auto_reconnect: bool,
    /// Use in-memory [`FakeCredentialStore`] (fixture / CI; no OS keychain).
    pub fake_credentials: bool,
}

/// Bounded cap on how long `ls`'s real-directory mode waits for the
/// [`ListingSession`] to finish enumerating before printing whatever window
/// was requested — real disks (unlike the in-memory `FakeVfs`) can genuinely
/// take a while, but a CLI invocation must never hang indefinitely.
const SESSION_COMPLETE_TIMEOUT: Duration = Duration::from_secs(30);

/// Quickthorn CLI.
#[derive(Debug, Parser)]
#[command(
    name = "quickthorn-cli",
    version,
    about = "Quickthorn headless CLI client"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

/// Sort key accepted by `quickthorn-cli sort --key`.
///
/// A CLI-local mirror of [`quickthorn_api::SortKey`] (see [`ApiSortKey`]) so `clap`
/// gets a proper `ValueEnum` (typed parsing, `--help` lists valid values,
/// invalid input is a clap-level error) without quickthorn-api taking on a `clap`
/// dependency. `clap::ValueEnum`'s default rendering lowercases each variant
/// name, giving exactly the `name|ext|size|mtime` CLI surface the task brief
/// specifies.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliSortKey {
    Name,
    Ext,
    Size,
    Mtime,
}

/// Viewer mode accepted by `quickthorn-cli view --mode`.
///
/// Mirrors [`quickthorn_core::ViewerMode`] / wire `ViewModeArg` lowercase strings
/// without pulling clap into quickthorn-core.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CliViewMode {
    Text,
    Hex,
    Image,
    Markdown,
    Table,
    Pdf,
    KeyValue,
    FormattedText,
    #[default]
    Auto,
}

/// Connection kind accepted by `quickthorn-cli connections save --kind`.
///
/// Mirrors [`quickthorn_core::ConnectionKind`] lowercase strings without pulling
/// clap into quickthorn-core.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CliConnectionKind {
    #[default]
    Sftp,
    Smb,
    Ftp,
    Ftps,
    #[value(name = "webdav")]
    WebDav,
}

impl From<CliConnectionKind> for ConnectionKind {
    fn from(kind: CliConnectionKind) -> Self {
        match kind {
            CliConnectionKind::Ftp => Self::Transfer(quickthorn_api::TransferProtocol::Ftp),
            CliConnectionKind::Ftps => Self::Transfer(quickthorn_api::TransferProtocol::Ftps),
            CliConnectionKind::WebDav => Self::Transfer(quickthorn_api::TransferProtocol::WebDav {
                unencrypted: false,
                bearer: false,
            }),
            CliConnectionKind::Sftp => Self::Sftp,
            CliConnectionKind::Smb => Self::Smb,
        }
    }
}

/// SFTP sign-in method accepted by `--sftp-auth` and `connections save --auth`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CliSftpAuth {
    #[default]
    Password,
    /// Private key file (`--sftp-key-file` / `--key-file`).
    Key,
    /// The running SSH agent (`SSH_AUTH_SOCK`; on Windows also the OpenSSH
    /// agent pipe or Pageant).
    Agent,
}

impl From<CliSftpAuth> for quickthorn_api::SftpAuthMethod {
    fn from(auth: CliSftpAuth) -> Self {
        match auth {
            CliSftpAuth::Password => Self::Password,
            CliSftpAuth::Key => Self::Key,
            CliSftpAuth::Agent => Self::Agent,
        }
    }
}

/// Case transform accepted by `quickthorn-cli multi-rename --case`.
///
/// Mirrors [`quickthorn_core::command::CaseArg`] lowercase wire strings without
/// pulling clap into quickthorn-core.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CliCaseTransform {
    #[default]
    None,
    Upper,
    Lower,
    Title,
}

/// Entry-kind restriction accepted by `quickthorn-cli find --target`.
///
/// Mirrors [`quickthorn_core::command::FindTargetArg`] lowercase wire strings
/// without pulling clap into quickthorn-core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindTarget {
    All,
    Files,
    Dirs,
}

/// Map a parsed `--target` onto the `find.start` wire value.
fn cli_find_target_wire(target: CliFindTarget) -> &'static str {
    match target {
        CliFindTarget::All => "all",
        CliFindTarget::Files => "files",
        CliFindTarget::Dirs => "dirs",
    }
}

/// Optional power-search filters for [`run_find`]. `false` / `None` entries
/// stay off the wire so `find.start` serde defaults apply.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindFilterFlags {
    pub match_case: bool,
    pub regex: bool,
    pub whole_words: bool,
    pub target: Option<CliFindTarget>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub modified_within_days: Option<u32>,
    pub max_depth: Option<u32>,
    pub index: Option<CliFindIndexMode>,
}

/// Search method for this Find. Omit it to use the configured default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindIndexMode {
    Off,
    Auto,
    Require,
}

/// `quickthorn-cli find --name-mode` (wire: `find.start` `name_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindNameMode {
    /// Substring, or `*`/`?` wildcard over the whole name (default).
    Text,
    /// Every part is a whole-name wildcard.
    Wildcard,
    /// Every part must equal the whole name.
    Exact,
    /// Every part is a regular expression.
    Regex,
}

/// `quickthorn-cli find --name-target` (wire: `name_target`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindNameTarget {
    /// The entry's own name (default).
    Name,
    /// The path relative to the searched root.
    RelativePath,
}

/// `quickthorn-cli find --content-mode` (wire: `content_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindContentMode {
    /// The file contains the text (default).
    Contains,
    /// The file was read completely without a match.
    NotContains,
    /// The text is a regular expression.
    Regex,
}

/// `quickthorn-cli find --hidden` (wire: `hidden`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFindHidden {
    /// Search hidden entries too (default).
    Include,
    /// Skip hidden entries.
    Exclude,
}

/// A relative age `<amount><unit>`: `h` hours, `d` days, `w` weeks, `mo`
/// months, `y` years (e.g. `30d`, `6mo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliFindAge {
    pub amount: u32,
    /// `find.start` wire unit (`hours`, `days`, …).
    pub unit: &'static str,
}

fn parse_find_age(text: &str) -> Result<CliFindAge, String> {
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| format!("`{text}` needs a unit: h, d, w, mo or y"))?;
    let (digits, suffix) = text.split_at(split);
    let amount = digits
        .parse::<u32>()
        .map_err(|_| format!("`{text}` must start with a whole number"))?;
    let unit = match suffix {
        "h" => "hours",
        "d" => "days",
        "w" => "weeks",
        "mo" => "months",
        "y" => "years",
        other => return Err(format!("unknown age unit `{other}` (h, d, w, mo, y)")),
    };
    Ok(CliFindAge { amount, unit })
}

/// Expanded find criteria flags (`find.start`'s typed criteria model). Each
/// is put on the wire only when given, so omitted flags keep core defaults;
/// core validates them (malformed values, limits and contradictions fail
/// naming the field). Pane scopes (`both_panes`, `selected_folders`) have no
/// one-shot flag: use workspace `exec find.start` with `scope`.
#[derive(Debug, Clone, Default, Args)]
pub struct CliFindCriteria {
    /// Skip entries ignored by Git in local worktrees.
    #[arg(long)]
    pub skip_ignored: bool,
    /// Use this settings TOML file for Find.
    #[arg(long, env = "QUICKTHORN_SETTINGS_FILE", value_name = "PATH")]
    pub settings_file: Option<PathBuf>,
    /// How `--name` parts match.
    #[arg(long, value_enum)]
    pub name_mode: Option<CliFindNameMode>,
    /// What `--name` matches: the entry name or its relative path.
    #[arg(long, value_enum)]
    pub name_target: Option<CliFindNameTarget>,
    /// Case-sensitive name matching only (see `--match-case` for both).
    #[arg(long)]
    pub name_match_case: bool,
    /// How `--content` matches.
    #[arg(long, value_enum)]
    pub content_mode: Option<CliFindContentMode>,
    /// Case-sensitive content matching only.
    #[arg(long)]
    pub content_match_case: bool,
    /// Content matches must be whole words.
    #[arg(long)]
    pub content_whole_word: bool,
    /// Extension group id a file must belong to (repeatable; any of them).
    /// The table — images, documents, spreadsheets, presentations, archives,
    /// audio, video, code — is listed by workspace `query-api
    /// "FindExtensionGroups"`.
    #[arg(long = "extension-group")]
    pub extension_groups: Vec<String>,
    /// Modified within this age, e.g. `30d`, `12h`, `6mo`.
    #[arg(long, value_parser = parse_find_age)]
    pub modified_within: Option<CliFindAge>,
    /// Modified longer ago than this age, e.g. `1y`.
    #[arg(long, value_parser = parse_find_age)]
    pub modified_older_than: Option<CliFindAge>,
    /// First included modification day, `YYYY-MM-DD`, in this machine's
    /// local time zone.
    #[arg(long)]
    pub modified_from: Option<String>,
    /// Last included modification day, `YYYY-MM-DD` — the whole day, up to
    /// the next local midnight.
    #[arg(long)]
    pub modified_to: Option<String>,
    /// Zone of a date range's day boundaries: `local` (default) or this
    /// machine's zone identifier as a submitted query records it. Other
    /// zones are refused.
    #[arg(long)]
    pub timezone: Option<String>,
    /// Hidden-entry handling.
    #[arg(long, value_enum)]
    pub hidden: Option<CliFindHidden>,
    /// File basename wildcard that is never a hit (repeatable).
    #[arg(long = "exclude-file")]
    pub exclude_files: Vec<String>,
    /// Folder basename wildcard that is neither a hit nor searched (repeatable).
    #[arg(long = "exclude-folder")]
    pub exclude_folders: Vec<String>,
    /// Add the common project exclusions (`.git`, `node_modules`, `target`)
    /// to the folder exclusions; the submitted query lists them.
    #[arg(long)]
    pub exclude_common_project: bool,
    /// Search inside supported archives (zip, tar, tar.gz, 7z, and rar when enabled).
    #[arg(long)]
    pub search_archives: bool,
    /// Maximum nested archive inspection depth (1..=8, default 2).
    #[arg(long)]
    pub max_archive_depth: Option<u8>,
}

impl CliFindCriteria {
    /// Put every given criterion on the `find.start` wire.
    fn apply(&self, args: &mut serde_json::Value) -> Result<(), CliError> {
        use serde_json::{json, Value};
        if self.skip_ignored {
            args["skip_git_ignored"] = json!(true);
        }
        if let Some(mode) = self.name_mode {
            args["name_mode"] = json!(match mode {
                CliFindNameMode::Text => "text",
                CliFindNameMode::Wildcard => "wildcard",
                CliFindNameMode::Exact => "exact",
                CliFindNameMode::Regex => "regex",
            });
        }
        if let Some(target) = self.name_target {
            args["name_target"] = json!(match target {
                CliFindNameTarget::Name => "name",
                CliFindNameTarget::RelativePath => "relative_path",
            });
        }
        if self.name_match_case {
            args["name_match_case"] = Value::Bool(true);
        }
        if let Some(mode) = self.content_mode {
            args["content_mode"] = json!(match mode {
                CliFindContentMode::Contains => "contains",
                CliFindContentMode::NotContains => "not_contains",
                CliFindContentMode::Regex => "regex",
            });
        }
        if self.content_match_case {
            args["content_match_case"] = Value::Bool(true);
        }
        if self.content_whole_word {
            args["content_whole_word"] = Value::Bool(true);
        }
        if !self.extension_groups.is_empty() {
            args["extension_groups"] = json!(self.extension_groups);
        }
        let range = self.modified_from.is_some() || self.modified_to.is_some();
        if self.timezone.is_some() && !range {
            return Err(CliError::Msg(
                "--timezone only applies to --modified-from/--modified-to".into(),
            ));
        }
        let modified = match (self.modified_within, self.modified_older_than, range) {
            (None, None, false) => None,
            (Some(age), None, false) => {
                Some(json!({ "kind": "within", "amount": age.amount, "unit": age.unit }))
            }
            (None, Some(age), false) => {
                Some(json!({ "kind": "older_than", "amount": age.amount, "unit": age.unit }))
            }
            (None, None, true) => {
                let mut range = json!({
                    "kind": "range",
                    "timezone": self
                        .timezone
                        .clone()
                        .unwrap_or_else(|| quickthorn_core::LOCAL_TIMEZONE.to_owned()),
                });
                if let Some(from) = &self.modified_from {
                    range["from"] = json!(from);
                }
                if let Some(to) = &self.modified_to {
                    range["to"] = json!(to);
                }
                Some(range)
            }
            _ => {
                return Err(CliError::Msg(
                    "use only one of --modified-within, --modified-older-than and \
                     --modified-from/--modified-to"
                        .into(),
                ))
            }
        };
        if let Some(modified) = modified {
            args["modified"] = modified;
        }
        if let Some(hidden) = self.hidden {
            args["hidden"] = json!(match hidden {
                CliFindHidden::Include => "include",
                CliFindHidden::Exclude => "exclude",
            });
        }
        if !self.exclude_files.is_empty() {
            args["exclude_files"] = json!(self.exclude_files);
        }
        let mut exclude_folders = self.exclude_folders.clone();
        if self.exclude_common_project {
            for preset in quickthorn_api::FIND_COMMON_PROJECT_EXCLUDED_FOLDERS {
                if !exclude_folders.iter().any(|pattern| pattern == preset) {
                    exclude_folders.push(preset.to_owned());
                }
            }
        }
        if !exclude_folders.is_empty() {
            args["exclude_folders"] = json!(exclude_folders);
        }
        if self.search_archives {
            args["search_archives"] = Value::Bool(true);
        }
        if let Some(depth) = self.max_archive_depth {
            args["max_archive_depth"] = json!(depth);
        }
        Ok(())
    }
}

/// Rename rule flags shared by `multi-rename` and `multi-rename presets save`.
#[derive(Debug, Clone, Args)]
pub struct CliRenameRules {
    /// Rename mask: `[N]` name without extension, `[E]` extension,
    /// `[C]` counter, other text literal (e.g. `[N]_[C].[E]`). Empty
    /// keeps the old name.
    #[arg(long, default_value = "")]
    mask: String,
    /// Substring to find in each masked name (a regular expression
    /// with `--regex`).
    #[arg(long, default_value = "")]
    search: String,
    /// Replacement template; may contain `[C]` for the counter, and
    /// `$1` / `${name}` capture references with `--regex`.
    #[arg(long, default_value = "")]
    replace: String,
    /// Treat `--search` as a regular expression.
    #[arg(long)]
    regex: bool,
    /// Counter start value.
    #[arg(long, default_value_t = 1)]
    counter_start: u64,
    /// Counter step per selected row.
    #[arg(long, default_value_t = 1)]
    counter_step: u64,
    /// Zero-pad width for `[C]`.
    #[arg(long, default_value_t = 1)]
    counter_width: usize,
    /// Case transform after search/replace + counter.
    #[arg(long, value_enum, default_value_t = CliCaseTransform::None)]
    case: CliCaseTransform,
}

impl CliRenameRules {
    /// Whether no rule flag was given (or only ones that change nothing).
    fn is_default(&self) -> bool {
        #[derive(Parser)]
        struct NoFlags {
            #[command(flatten)]
            rules: CliRenameRules,
        }
        self.to_json() == NoFlags::parse_from(["quickthorn-cli"]).rules.to_json()
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "mask": self.mask,
            "search": self.search,
            "replace": self.replace,
            "regex": self.regex,
            "counter_start": self.counter_start,
            "counter_step": self.counter_step,
            "counter_width": self.counter_width,
            "case": self.case.as_wire(),
        })
    }
}

/// `quickthorn-cli multi-rename presets …`: the named rule sets next to settings.
#[derive(Debug, Subcommand)]
pub enum MultiRenamePresetsCommand {
    /// Create a preset or replace the rules saved under its name.
    Save {
        /// Preset name (plain text, no surrounding whitespace).
        name: String,
        #[command(flatten)]
        rules: CliRenameRules,
    },
    /// Print the saved preset names, one per line.
    List,
    /// Print a preset's rules as JSON.
    Load {
        /// Preset name.
        name: String,
    },
    /// Delete a preset.
    Delete {
        /// Preset name.
        name: String,
    },
}

impl CliCaseTransform {
    fn as_wire(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Title => "title",
        }
    }
}

impl From<CliSortKey> for ApiSortKey {
    fn from(key: CliSortKey) -> Self {
        match key {
            CliSortKey::Name => ApiSortKey::Name,
            CliSortKey::Ext => ApiSortKey::Ext,
            CliSortKey::Size => ApiSortKey::Size,
            CliSortKey::Mtime => ApiSortKey::Mtime,
        }
    }
}

/// VFS provider accepted by `quickthorn-cli ls --provider`.
///
/// A `ValueEnum` (fix-round brief finding 7), not a free `String`: an
/// invalid `--key` was already a clap-level error listing valid choices in
/// `--help` ([`CliSortKey`]), while an invalid `--provider` was only a
/// runtime [`CliError::Msg`] documented in prose and never tested —
/// inconsistent surface for two flags with the same "typed choice" shape.
///
/// Both variants exist unconditionally (not `#[cfg]`-gated), regardless of
/// the `dev-fixtures` feature: [`run_ls`] is what enforces "`--provider
/// fake` requires the `dev-fixtures` feature", not this enum. That keeps a
/// build without the feature parsing `--provider fake` as valid clap input
/// and reporting the exact same typed runtime error as before, rather than
/// clap rejecting it earlier with a generic "invalid value" message that
/// would silently change behavior across feature configurations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliProvider {
    Local,
    Fake,
}

/// Conflict policy accepted by `--on-conflict`.
///
/// A CLI-local mirror of [`quickthorn_api::ConflictPolicy`], for the same reason
/// [`CliSortKey`] mirrors `quickthorn_api::SortKey`: `clap` gets a `ValueEnum`
/// (typed parsing, `--help` lists the choices, an invalid value is a
/// parse-level error) without `quickthorn-api` taking a `clap` dependency.
///
/// [`Self::Fail`] is the [`Default`], and that default is the whole of task
/// 10.7. `quickthorn-api`'s own type deliberately has **no** `Default` — a job must
/// never silently overwrite (`docs/ARCHITECTURE.md` §5.4) — so the choice is
/// made here, where a human typed a command and left the flag off, and it is
/// made in the only direction that cannot quietly do something other than what
/// was meant: `ask` would park a non-interactive caller forever, `skip` would
/// silently do less than it was told, `overwrite` would destroy data nobody
/// mentioned. Failing loudly leaves the destination untouched and the exit
/// status non-zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum CliConflictPolicy {
    /// Park the job and wait for `queue resolve`.
    Ask,
    /// Replace the existing destination.
    Overwrite,
    /// Replace only regular files whose destination timestamp is older.
    OverwriteOlder,
    /// Leave it alone and record the item as skipped.
    Skip,
    /// Write beside it under a derived name (`a.txt` → `a (2).txt`).
    Rename,
    /// Record the item as failed and touch nothing.
    #[default]
    Fail,
}

impl From<CliConflictPolicy> for ConflictPolicy {
    fn from(policy: CliConflictPolicy) -> Self {
        match policy {
            CliConflictPolicy::Ask => ConflictPolicy::Ask,
            CliConflictPolicy::Overwrite => ConflictPolicy::Overwrite,
            CliConflictPolicy::OverwriteOlder => ConflictPolicy::OverwriteOlder,
            CliConflictPolicy::Skip => ConflictPolicy::Skip,
            CliConflictPolicy::Rename => ConflictPolicy::Rename,
            CliConflictPolicy::Fail => ConflictPolicy::Fail,
        }
    }
}

/// Decision accepted by `queue resolve --decision`.
///
/// Mirrors [`quickthorn_api::ConflictDecision`], which is deliberately *not*
/// [`ConflictPolicy`]: `ask` is not an answer, and a type that could carry it
/// would let a caller resolve a parked job by parking it again. There is no
/// default — a resolution nobody stated is a resolution nobody made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliConflictDecision {
    Overwrite,
    OverwriteOlder,
    Skip,
    Rename,
    Fail,
}

impl From<CliConflictDecision> for ConflictDecision {
    fn from(decision: CliConflictDecision) -> Self {
        match decision {
            CliConflictDecision::Overwrite => ConflictDecision::Overwrite,
            CliConflictDecision::OverwriteOlder => ConflictDecision::OverwriteOlder,
            CliConflictDecision::Skip => ConflictDecision::Skip,
            CliConflictDecision::Rename => ConflictDecision::Rename,
            CliConflictDecision::Fail => ConflictDecision::Fail,
        }
    }
}

/// Answers to a parked item failure; `skip-all` affects this job only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFailureDecision {
    RetryElevated,
    Retry,
    Skip,
    SkipAll,
    Abort,
}

impl From<CliFailureDecision> for quickthorn_api::FailureDecision {
    fn from(decision: CliFailureDecision) -> Self {
        match decision {
            CliFailureDecision::RetryElevated => Self::RetryElevated,
            CliFailureDecision::Retry => Self::Retry,
            CliFailureDecision::Skip => Self::Skip,
            CliFailureDecision::SkipAll => Self::SkipAll,
            CliFailureDecision::Abort => Self::Abort,
        }
    }
}

/// The two flags every job-submitting subcommand carries (task 10.8).
///
/// Both are optional, and that is what keeps `mkdir`/`delete`/`rename`'s
/// surface unchanged (task 10.1's promise): every invocation that worked
/// before still parses to the same behaviour, because omitting `--queue` still
/// means "a queue that lives only for this command".
#[derive(Debug, Clone, Args)]
pub struct QueueArgs {
    /// Directory holding the queue's journal, so the queue outlives this
    /// invocation. Must already exist. Omitted, the job runs on a queue that
    /// is discarded when the command ends.
    #[arg(long, value_name = "DIR")]
    pub queue: Option<PathBuf>,
    /// Wait for the job to stop moving and exit non-zero unless it completed
    /// cleanly. Implied when no `--queue` is given, since a queue that ends
    /// with the process has nobody left to run the job afterwards.
    #[arg(long)]
    pub wait: bool,
}

impl QueueArgs {
    fn options(&self) -> QueueOptions<'_> {
        QueueOptions {
            location: self.queue.as_deref(),
            wait: self.wait,
        }
    }
}

/// The queue a `queue` subcommand acts on.
///
/// Required, unlike [`QueueArgs::queue`]: there is deliberately no default
/// user-level location yet (the first frontend that needs one is the desktop
/// shell in Phase 3B, and choosing one here would put a platform
/// data-directory dependency in place before its consumer exists), and a
/// `queue list` with nowhere to look would answer about a queue nobody has.
#[derive(Debug, Clone, Args)]
pub struct QueueLocation {
    /// Directory holding the queue's journal.
    #[arg(long, value_name = "DIR")]
    pub queue: PathBuf,
}

/// Top-level subcommands.
// Parsed once per process; boxing `Workspace` (larger on Windows) buys nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Manage rules that colour file names in directory listings.
    Colors(colors::ColorsArgs),
    /// Import or export favorite folders through the shared core commands.
    Hotlist {
        #[command(subcommand)]
        action: hotlist::HotlistAction,
    },
    /// Local folder-suggestions tools.
    Suggestions {
        #[command(subcommand)]
        action: SuggestionsAction,
    },
    /// Discover or check a local `.quickthorn/places.toml` file.
    #[command(name = "project-places")]
    ProjectPlaces {
        #[command(subcommand)]
        action: project_places::ProjectPlacesAction,
    },
    /// Report on and create folders in managed locations.
    Managed(managed::ManagedArgs),
    /// Copy paths into a destination directory, as a queued job.
    Copy {
        /// Sources first, then the destination directory last — the shape
        /// `cp` has. One `Vec` rather than two positionals because `clap`
        /// cannot place a required positional after a variadic one.
        #[arg(required = true, num_args = 2.., value_name = "PATH")]
        paths: Vec<PathBuf>,
        /// What to do when a destination already exists.
        #[arg(long, value_enum, default_value_t = CliConflictPolicy::default())]
        on_conflict: CliConflictPolicy,
        #[command(flatten)]
        queue: QueueArgs,
        #[command(flatten)]
        transfer: transfer_cli::TransferArgs,
    },
    /// Move paths into a destination directory, as a queued job.
    #[command(name = "move")]
    MoveCmd {
        /// Sources first, then the destination directory last.
        #[arg(required = true, num_args = 2.., value_name = "PATH")]
        paths: Vec<PathBuf>,
        /// What to do when a destination already exists.
        #[arg(long, value_enum, default_value_t = CliConflictPolicy::default())]
        on_conflict: CliConflictPolicy,
        #[command(flatten)]
        queue: QueueArgs,
        #[command(flatten)]
        transfer: transfer_cli::TransferArgs,
    },
    /// Operation-queue inspection and control.
    Queue {
        #[command(subcommand)]
        action: QueueAction,
    },
    /// Inspect failed items or adjust a transfer's speed limit.
    Jobs {
        #[command(subcommand)]
        action: transfer_cli::JobsAction,
    },
    /// Undo the latest reversible file job in a durable queue and wait.
    // Newtype variants: clap builds and reads their arguments in the args
    // type's own functions, not in this enum's large parse frame, which the
    // CLI's tests run on a 2 MB test-thread stack.
    Undo(undo_cli::UndoArgs),
    /// Redo the latest undone file job in a durable queue and wait.
    Redo(QueueLocation),
    /// Extract one or more archives into a directory and wait.
    Unpack(archive_cli::UnpackArgs),
    /// Create an archive from files or directories.
    Pack(archive_cli::PackArgs),
    /// Check archive integrity without extracting files.
    ArchiveTest(archive_cli::ArchiveArgs),
    /// Run one shell line or navigate the headless pane.
    Run {
        /// Starting folder (defaults to the current directory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Confirm a destructive shell line.
        #[arg(long)]
        yes: bool,
        /// Open the line in the external terminal.
        #[arg(long)]
        terminal: bool,
        /// Settings TOML path (defaults to `data_dir()/settings.toml`).
        #[arg(long)]
        settings_store: Option<PathBuf>,
        /// Pass the entire line as one argument after --.
        #[arg(last = true, value_name = "LINE")]
        line: String,
    },
    /// List a bounded window of directory rows via the real core stack.
    Ls {
        /// OS path to list (real local-disk mode). Ignored for `--provider fake`.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// VFS provider: `local` (default, a real local directory) or `fake`
        /// (requires the `dev-fixtures` feature and `--fixture`).
        #[arg(long, default_value = "local")]
        provider: CliProvider,
        /// Path to a FakeVfs TOML fixture (required for `--provider fake`).
        #[arg(long)]
        fixture: Option<PathBuf>,
        /// Window offset into the stable listing.
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Maximum number of rows to return.
        #[arg(long, default_value_t = 50)]
        len: u32,
        /// Output the window and its file colours as JSON.
        #[arg(long)]
        json: bool,
        /// Rules file to use. Defaults to file-colors.toml in Quickthorn's data directory.
        #[arg(long)]
        file_colors_store: Option<PathBuf>,
    },
    /// Re-sort a real local directory (`SetSort` + `ListWindow`) and print
    /// the resulting bounded window of rows.
    Sort {
        /// OS path to list.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Sort key.
        #[arg(long)]
        key: CliSortKey,
        /// Sort descending instead of the default ascending.
        #[arg(long)]
        desc: bool,
        /// Window offset into the stable listing.
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Maximum number of rows to return.
        #[arg(long, default_value_t = 50)]
        len: u32,
    },
    /// Filter a real local directory (`SetFilter` + `ListWindow`) and print
    /// the resulting bounded window of rows.
    Filter {
        /// OS path to list (required — see the note below).
        // Deliberately NO `#[arg(default_value = ".")]` here, unlike
        // `Ls`/`Sort`/`Watch`: `Filter` has a second positional (`pattern`,
        // required, no default), and clap rejects an optional positional at a
        // lower index than a required one at parse-build time — a hard
        // `debug_assert!` panic on every invocation, not a graceful clap
        // error. Making `path` consistent with the others would require
        // either reordering the positionals (`filter <pattern> [path]`) or
        // giving `pattern` a default too, which would change its semantics
        // since an empty pattern already means "clear filter" at the engine
        // layer. Kept as a plain comment, not a doc comment: clap renders doc
        // comments into `--help`, and this rationale is for maintainers.
        path: PathBuf,
        /// Filter pattern: case-insensitive substring match, or a whole-name
        /// glob (`*`/`?`) if the pattern contains either wildcard character.
        pattern: String,
        /// Window offset into the stable listing.
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Maximum number of rows to return.
        #[arg(long, default_value_t = 50)]
        len: u32,
    },
    /// Recursive find under a path (`find.start` + results window).
    ///
    /// Name pattern uses the same quick-filter semantics as panel filter
    /// (substring or `*`/`?` glob). Empty `--name` with `--content` scans
    /// all regular files for the UTF-8 substring; binary files (a NUL byte
    /// in the first 8 KiB) never match content.
    Find {
        /// Search root (OS path). Defaults to `.`. Repeat for several folders
        /// (at most 16; the first is also where the workspace opens).
        #[arg(long, default_value = ".")]
        root: Vec<PathBuf>,
        /// Name pattern (substring or glob). Empty + `--content` = all files.
        #[arg(long, default_value = "")]
        name: String,
        /// Optional UTF-8 content substring.
        #[arg(long)]
        content: Option<String>,
        /// Case-sensitive name and content matching.
        #[arg(long)]
        match_case: bool,
        /// Treat every `;`-separated `--name` part as a regular expression.
        #[arg(long)]
        regex: bool,
        /// Content matches must be whole words (ASCII word bytes).
        #[arg(long)]
        whole_words: bool,
        /// Entry-kind restriction. Omitted → all entries.
        #[arg(long, value_enum)]
        target: Option<CliFindTarget>,
        /// Minimum entry size in bytes.
        #[arg(long)]
        min_size: Option<u64>,
        /// Maximum entry size in bytes.
        #[arg(long)]
        max_size: Option<u64>,
        /// Only entries modified within the last N days.
        #[arg(long)]
        modified_within_days: Option<u32>,
        /// Walk depth cap: `0` = root entries only. Omitted = unlimited.
        #[arg(long)]
        max_depth: Option<u32>,
        /// Search folders, prefer the system index, or require the index.
        #[arg(long, value_enum)]
        index: Option<CliFindIndexMode>,
        #[command(flatten)]
        output: find_index_cli::FindOutput,
        #[command(subcommand)]
        action: Option<find_index_cli::FindAction>,
        #[command(flatten)]
        criteria: CliFindCriteria,
        /// Window offset into find hits.
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Maximum number of hit rows to print.
        #[arg(long, default_value_t = 50)]
        len: u32,
    },
    /// Compare two files and print a bounded text or binary window.
    Diff(file_diff::DiffArgs),
    /// Compare folders and apply an explicitly reviewed synchronization plan.
    #[command(subcommand)]
    Sync(directory_sync::SyncCommand),
    /// Open a file in the internal viewer and print a bounded window
    /// (text lines, hex dump rows, or image metadata).
    #[command(visible_alias = "viewer")]
    View {
        /// OS path of the file to view.
        path: PathBuf,
        /// Display mode (`auto` sniffs image / hex / text). Omitted → the
        /// configured `[viewer] default_mode` when a settings store is
        /// attached, falling back to auto-detection otherwise. An explicit
        /// `--mode auto` always wins over the configuration, same as any
        /// other explicit mode — so it is a distinct choice from omitting
        /// the flag, not a synonym for clap's prior default.
        #[arg(long, value_enum)]
        mode: Option<CliViewMode>,
        /// Window offset (text line index or hex row index).
        #[arg(long, default_value_t = 0)]
        offset: u64,
        /// Maximum number of text lines or hex rows to print.
        #[arg(long, default_value_t = 50)]
        len: u32,
        /// First table column (zero-based).
        #[arg(long, default_value_t = 0)]
        column_offset: u32,
        /// Maximum number of table columns to return.
        #[arg(long, default_value_t = 16)]
        columns: u32,
        /// PDF page number, starting at one.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        page: Option<u32>,
        /// Find text starting at the window offset and display the match.
        #[arg(long)]
        search: Option<String>,
        /// Interpret --search as a single-line regular expression.
        #[arg(long, requires = "search")]
        regex: bool,
        /// Match letter case in --search.
        #[arg(long, requires = "search")]
        case_sensitive: bool,
    },
    /// Open a local file using VISUAL, then EDITOR, then the platform default.
    ///
    /// Dispatches the same `file.edit` command as the F4 keymap. Exits zero
    /// once the editor process is started (does not wait for editor exit).
    Edit {
        /// OS path of the file to edit.
        path: PathBuf,
        /// Optional external editor command override (wins over rules/settings/env).
        #[arg(long)]
        editor: Option<String>,
    },
    /// Inspect installed external editors and validate an editor command via
    /// `Query::EditorDiagnostics` (no process is spawned).
    Editors {
        /// Optional draft command to validate instead of the stored `tools.editor`.
        #[arg(long)]
        command: Option<String>,
        /// Optional settings store path (defaults to `data_dir()/settings.toml`).
        #[arg(long)]
        store: Option<PathBuf>,
        /// Emit the raw `EditorDiagnosticsSnapshot` JSON.
        #[arg(long)]
        json: bool,
    },
    /// Open the configured external terminal in a local directory.
    ///
    /// Dispatches the same `shell.open_terminal` command as the F9 keymap.
    /// Exits zero once the terminal process is started (does not wait for
    /// terminal exit). Local directories only — non-OS-mapped panes refuse.
    #[command(visible_alias = "open-terminal")]
    Terminal {
        /// OS path of the directory to open as the terminal cwd.
        path: PathBuf,
        /// Settings TOML path (defaults to `data_dir()/settings.toml`).
        #[arg(long)]
        settings_store: Option<PathBuf>,
    },
    /// Apply multi-rename rules to the given paths (`file.multi_rename.apply`).
    ///
    /// Opens a mini workspace on the shared parent directory, selects the
    /// named files, submits one MultiRename job, and waits for clean
    /// completion. Paths must share a parent. Prints each destination
    /// basename on success.
    #[command(name = "multi-rename", subcommand_precedence_over_arg = true)]
    MultiRename {
        /// Paths to rename (one or more; must share a parent directory).
        /// Required unless a `presets` subcommand is given.
        #[arg(num_args = 1.., value_name = "PATH")]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        rules: CliRenameRules,
        /// Settings TOML path (defaults to `data_dir()/settings.toml`); the
        /// named presets live in the file beside it.
        #[arg(long)]
        store: Option<PathBuf>,
        /// Apply the named saved preset's rules instead of the rule flags.
        #[arg(
            long,
            conflicts_with_all = ["names_file", "mask", "search", "replace", "regex",
                "counter_start", "counter_step", "counter_width", "case"]
        )]
        preset: Option<String>,
        /// UTF-8 file with one new name per line; line N renames the Nth PATH
        /// as given on the command line. Replaces the rule flags.
        #[arg(
            long,
            conflicts_with_all = ["mask", "search", "replace", "regex",
                "counter_start", "counter_step", "counter_width", "case"]
        )]
        names_file: Option<PathBuf>,
        #[command(subcommand)]
        presets: Option<MultiRenamePresetsCommand>,
    },
    /// Watch a real local directory, printing each `ListingUpdated`
    /// (`generation`/`total`) event on its own line as it arrives.
    Watch {
        /// OS path to watch.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Exit 0 after printing this many events. Omit to run until killed.
        #[arg(long)]
        take: Option<u64>,
    },
    /// Run the Phase-1 budget-enforcement bench suite (enumerate/re-sort/
    /// filter-keystroke, docs/ARCHITECTURE.md §3) against a generated
    /// stress tree and print measured times; `--check` fails the process if
    /// any measurement exceeds its budget (scaled by `QUICKTHORN_BENCH_MULTIPLIER`).
    Bench {
        /// Exit non-zero, naming every violated budget, if any measurement
        /// exceeds its (multiplier-scaled) budget. Also takes several
        /// samples per metric and judges the fastest, so one noisy run
        /// cannot redden the gate. Without this flag, `bench` takes a single
        /// sample, always exits 0, and just prints.
        #[arg(long)]
        check: bool,
        /// Stress-tree entry count. Default `100_000` is the canonical
        /// Phase-1 scale CI enforces — this flag is a testing/exploration
        /// knob for fast iteration on a small tree, not a way to weaken the
        /// budget gate; CI always runs the default.
        #[arg(long, default_value_t = 100_000)]
        entries: usize,
        /// Measure the favorite-places `newest-file` landing instead of the
        /// three P1 budgets: one pass over a settled `--entries`-row listing
        /// with distinct mtimes, folders and mtime-less rows, timed
        /// `--iterations` times. A measurement against a 30 ms target, not a
        /// gate: it never fails the process on a slow number.
        #[arg(long, conflicts_with = "check", group = "bench_measurement")]
        newest_file: bool,
        /// Measure native {newest:*} resolution and cached dynamic-favorite
        /// picker queries. Reports individual samples, work counters and
        /// comparisons with 150/100/50 ms targets; never gates slow numbers.
        #[arg(long, conflicts_with = "check", group = "bench_measurement")]
        dynamic_targets: bool,
        /// Measure durable native copies of 5KB files, verifying every output.
        #[arg(long, group = "bench_measurement")]
        small_files: bool,
        /// Measure space-usage scan time and peak retained records on a wide
        /// (10 000 subfolders) and a deep (1 deep branch) local tree.
        #[arg(long, conflicts_with = "check", group = "bench_measurement")]
        space_usage: bool,
        /// Measure folder-tree expand, reveal and window queries, and compare
        /// pane listing with the shared tree off and on.
        #[arg(long, conflicts_with = "check", group = "bench_measurement")]
        folder_tree: bool,
        /// Measure multi-subdir durable tree copy, recursive permanent delete,
        /// and multi-file same-volume move on local temp storage.
        #[arg(long, conflicts_with = "check", group = "bench_measurement")]
        ops_matrix: bool,
        /// Existing parent for an owned temporary small-file fixture.
        #[arg(long, requires = "small_files")]
        small_files_root: Option<PathBuf>,
        /// Existing parent for an owned temporary ops-matrix fixture.
        #[arg(long, requires = "ops_matrix")]
        ops_matrix_root: Option<PathBuf>,
        /// Distinct stored dynamic favorites for `--dynamic-targets`.
        #[arg(long, default_value_t = 1000, requires = "dynamic_targets")]
        favorites: usize,
        /// Timed passes for `--newest-file` or `--dynamic-targets`.
        #[arg(
            long,
            default_value_t = 20,
            default_value_if("small_files", "true", "3"),
            requires = "bench_measurement"
        )]
        iterations: usize,
        /// Optional named benchmark subcommand (`bench trash-inventory`).
        #[command(subcommand)]
        target: Option<BenchTarget>,
    },
    /// Release-gate soak scenarios (`copy-tree`/`watch-storm`/`nav-leak`/
    /// `remote-transfer`/`all`) — `bench`'s long-running sibling. See the
    /// [`soak`] module for the outcome model and what is wired yet.
    #[cfg(feature = "dev-fixtures")]
    Soak {
        #[command(subcommand)]
        action: SoakAction,
    },
    /// Open one real [`quickthorn_core::Workspace`] rooted at `--root` (both
    /// panes) and drive it with newline-delimited directives read from stdin.
    #[command(
        long_about = "Open one real workspace rooted at --root and drive it with newline-delimited directives from stdin.

Stdin grammar:
  exec <command-id>
  exec <command-id> <JSON argument object>
  compare-dirs [JSON argument object]   # mark unique and newer files in both loaded panes
  match-other-pane                      # open active pane route in inactive pane (Ctrl+Equal)
  select-same-extension                 # add regular files matching cursor extension (Alt+Num +)
  deselect-same-extension               # remove regular files matching cursor extension (Alt+Num -)
  exec-nowait <command-id> [<JSON argument object>]
  exec-refused <command-id> [<JSON argument object>]   # must be refused; prints a refused: record and continues
  input-add <JSON HotlistAddArgs>   # entered template text: core canonical target + undefined warnings BEFORE Save
  input-edit <JSON FavoriteMutationArgs>   # Edit only; changed targets; native_variables: convert (default) or literal
  navigate <JSON-encoded VPathRepr string>
  wait                         # listings and viewer searches
  wait-tree                    # wait for folder-tree loads to settle
  wait-git-markers <tab> <generation>   # block (30 s max) for a GitMarkersChanged on that tab newer than the generation
  wait-enrichment <left|right>          # block (30 s max) until that pane's column cells and thumbnails are no longer pending
  git-stage [<JSON GitStageArgs>]       # stage selected pane files or explicit repo-relative paths
  git-stage-confirm <true|false>        # confirm or decline staging files with both staged and unstaged edits
  git-unstage [<JSON GitUnstageArgs>]   # unstage selected pane files or explicit repo-relative paths
  git-open-worktree <PATH|JSON>         # open a sibling Git worktree in the opposite pane (same relative folder)
  flush-session
  query window <left|right>
  query git-stage-prompt                # inspect any pending Git stage overwrite confirmation prompt
  query git-worktrees                   # list worktrees of the active pane's Git repository
  query tree <shared|left|right|tab:ID> [--offset N] [--len N]
  query project-places <left|right>
  query pane-chrome <left|right>
  query favorites-quick-menu <left|right>
  query selection-summary <left|right>
  query selection|cursor|path|listing-status <left|right>
  query archive-index <path>   # status for a mounted archive VPath
  exec archive.unlock {\"archive\":\"VPATH\",\"password\":\"...\"}   # stdin only
  exec archive.forget_passwords
  query locations
  query location-capabilities [VPath]
  query network-shares
  query network-catalogue <saved|nearby> [--filter S] [--offset N] [--len N] [--generation G]
  query discovery-status [--subscriber N]
  query connections
  query connection-record <id>
  query connection-attempt <attempt> [--generation G]
  query connection-attempts [--offset N] [--len N] [--generation G]
  query connection-attempt-subscribe <attempt>
  query hotlist [JSON paging fields]
  query folders [JSON text/source/paging fields]
  query folder-suggestions [offset] [len]
  query folder-context [left|right]
  query dynamic-resolve <JSON DynamicResolveArgs>   # explicit preview; allow_filesystem defaults false
  query dynamic-status <JSON {intent,generation}>   # exact retained resolution
  query creation-status <JSON {intent}>   # real created segments/jobs and activation status
  query group-status <JSON {intent,generation}>   # exact group preparation/progress/cancel result
  query place-availability [GROUP_ID]   # Add both panes / Open group (GROUP_ID) / Undo open: available or the reasons
  query find|view|quick-view|tab-history|session
  query saved-searches            # saved find searches (name, scope)
  query saved-search <JSON name>  # load one as a draft; starts nothing
  query recent-searches           # recent find criteria history (newest first)
  query recent-search <index>     # load one recent entry as a draft; starts nothing
  query find-status [--session N]   # find counts/outcome/criteria, no hit rows
  query find-skipped [--session N] [--offset N] [--len N]   # skipped entries + reasons
  query find-results [--session N] [--view G] [--offset N] [--len N]   # refined hits (find.refine)
  query find-preview --session N --hit H   # one hit's bounded text context (F3 preview)
  query-api <JSON-encoded Query>   # any Query variant, e.g. RecoverySnapshot/RestoreSnapshot
  command <JSON-encoded Command>   # any Command variant, e.g. StopRecoveryAttempt
  command-nowait <JSON-encoded Command>   # typed dispatch without settling background jobs
  command-refused <JSON-encoded Command>   # must refuse; prints the typed ApiError and continues

Pane directives require the literal side `left` or `right`.
Raw exec/query-api/command payloads keep their typed API semantics, including Draft preview conversion.
input-add/input-edit show canonical targets and warnings before Save, including one leading-slash
removal for entered remote text. Canonical Add/Edit still refuse that slash. Templates remain explicit;
ordinary targets and Add current are literal. Resolve context comes from query folder-context.
Activation accepts expected/expected_pair; pick-only and alias callers retain DynamicResolutionRef.
hotlist.create_missing_folder requires the retained intent, capture, expected destination and confirmed:true.
exec/command settle; nowait returns pending honestly. Groups allocate an intent when omitted and
exec-nowait/command-nowait hotlist.open_group return group-open-status before work finishes;
poll query group-status or cancel with folders.cancel using that same intent."
    )]
    Workspace {
        /// OS path both panes' initial tab open at.
        ///
        /// Ignored for mounts when `--hang-list` is set (`dev-fixtures`): that
        /// mode opens an in-memory FakeVfs tree instead.
        #[arg(long)]
        root: PathBuf,
        /// Durable operation queue directory. Omitted, the workspace uses a
        /// temporary queue that is discarded when the process exits.
        #[arg(long, value_name = "DIR")]
        queue: Option<PathBuf>,
        /// JSON drive-fixture file injected as the workspace [`DriveCache`]
        /// probe (CI / product-loop without a real NAS). Omitted → native OS
        /// enumeration. See [`load_drives_fixture`].
        #[arg(long, value_name = "FILE")]
        drives_fixture: Option<PathBuf>,
        /// Injectable stores and network seams — see [`WorkspaceFixtures`]. Boxed so two
        /// more optional paths do not push this already-wide variant past
        /// Clippy's enum-size budget.
        #[command(flatten)]
        fixtures: Box<WorkspaceFixtures>,
        /// `dev-fixtures` only: open a FakeVfs workspace whose subdirectory
        /// `NAME` hangs forever inside `list` (models a dead NAS mount). Parent
        /// listing stays fast; entering `NAME` trips listing deadlines.
        #[arg(long, value_name = "NAME")]
        hang_list: Option<String>,
        /// Default SFTP host for `exec locations.connect` (also `QUICKTHORN_SFTP_HOST`).
        #[arg(long, env = "QUICKTHORN_SFTP_HOST")]
        sftp_host: Option<String>,
        /// Default SFTP port for `exec locations.connect` (also `QUICKTHORN_SFTP_PORT`).
        #[arg(long, env = "QUICKTHORN_SFTP_PORT")]
        sftp_port: Option<u16>,
        /// Default SFTP username for `exec locations.connect` (also `QUICKTHORN_SFTP_USER`).
        #[arg(long, env = "QUICKTHORN_SFTP_USER")]
        sftp_user: Option<String>,
        /// Default SFTP password for `exec locations.connect` (also `QUICKTHORN_SFTP_PASSWORD`).
        #[arg(long, env = "QUICKTHORN_SFTP_PASSWORD")]
        sftp_password: Option<RedactedString>,
        /// Default SFTP sign-in method for `exec locations.connect` (also `QUICKTHORN_SFTP_AUTH`).
        /// With `key`, `--sftp-password` is the key's passphrase.
        #[arg(long, env = "QUICKTHORN_SFTP_AUTH", value_enum)]
        sftp_auth: Option<CliSftpAuth>,
        /// Private key file for `--sftp-auth key` (also `QUICKTHORN_SFTP_KEY_FILE`).
        #[arg(long, env = "QUICKTHORN_SFTP_KEY_FILE", value_name = "PATH")]
        sftp_key_file: Option<PathBuf>,
        /// Default remote start path for `exec locations.connect` (also `QUICKTHORN_SFTP_REMOTE_ROOT`).
        #[arg(long, env = "QUICKTHORN_SFTP_REMOTE_ROOT")]
        sftp_remote_root: Option<String>,
        /// Accept any SSH host key (fixture/e2e only; also `QUICKTHORN_SFTP_INSECURE_ACCEPT_ANY_HOST_KEY`).
        #[arg(
            long,
            env = "QUICKTHORN_SFTP_INSECURE_ACCEPT_ANY_HOST_KEY",
            default_value_t = false
        )]
        sftp_insecure_accept_any_host_key: bool,
        /// Learn unknown host key into known_hosts (also `QUICKTHORN_SFTP_ACCEPT_NEW_HOST_KEY`).
        #[arg(
            long,
            env = "QUICKTHORN_SFTP_ACCEPT_NEW_HOST_KEY",
            default_value_t = false
        )]
        sftp_accept_new_host_key: bool,
        /// Store password in the OS keychain after successful connect (also `QUICKTHORN_SFTP_STORE_PASSWORD`).
        #[arg(long, env = "QUICKTHORN_SFTP_STORE_PASSWORD", default_value_t = false)]
        sftp_store_password: bool,
        /// OpenSSH known_hosts path for SFTP connect / auto-reconnect (also `QUICKTHORN_SFTP_KNOWN_HOSTS`).
        #[arg(long, env = "QUICKTHORN_SFTP_KNOWN_HOSTS")]
        sftp_known_hosts: Option<PathBuf>,
        /// Connections TOML path (default: `data_dir()/connections.toml`).
        #[arg(long, value_name = "PATH")]
        connections_store: Option<PathBuf>,
        /// Settings TOML path (default: `data_dir()/settings.toml`).
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        /// Session TOML path. An existing file reopens its tabs instead of
        /// `--root`, and the tabs are saved there at the end. Omitted, the
        /// workspace starts at `--root` and does not touch the app's own tabs.
        #[arg(long, value_name = "PATH")]
        session_store: Option<PathBuf>,
        /// Hotlist TOML path (default: `data_dir()/hotlist.toml`).
        #[arg(long, value_name = "PATH")]
        hotlist_store: Option<PathBuf>,
        /// Saved find searches JSON path (default:
        /// `data_dir()/saved-searches.json`).
        #[arg(long, value_name = "PATH")]
        saved_searches_store: Option<PathBuf>,
        /// Skip auto-reconnect of saved connections on workspace open.
        #[arg(long, default_value_t = false)]
        no_auto_reconnect: bool,
        /// Use in-memory fake credential store; seed from `--sftp-*` password
        /// when host/user/port are set (fixture / CI; also `QUICKTHORN_FAKE_CREDENTIALS`).
        #[arg(long, env = "QUICKTHORN_FAKE_CREDENTIALS", default_value_t = false)]
        fake_credentials: bool,
    },
    /// Manage saved remote connections (list / save / delete / connect-by-nickname).
    Connections {
        #[command(subcommand)]
        action: ConnectionsAction,
    },
    /// Show current user settings, or set one field (`settings set`).
    ///
    /// Drives the same `Query::Settings` / `Command::UpdateSettings` wire
    /// surface the desktop frontend uses, against `settings.toml`
    /// (`--store`, default `data_dir()/settings.toml`) — no desktop shell
    /// required (P2).
    Settings {
        /// Settings TOML path (default: `data_dir()/settings.toml`).
        #[arg(long, value_name = "PATH")]
        store: Option<PathBuf>,
        /// Saved find searches JSON path whose recent-searches history
        /// `set find.record_recent_searches false` clears (default:
        /// `data_dir()/saved-searches.json`).
        #[arg(long, value_name = "PATH")]
        saved_searches_store: Option<PathBuf>,
        /// Suggestions TOML path affected by setting changes. Omitted uses
        /// QUICKTHORN_FOLDER_SUGGESTIONS_FILE or data_dir()/folder-suggestions.toml.
        #[arg(long, global = true, value_name = "PATH")]
        suggestions_store: Option<PathBuf>,
        #[command(flatten)]
        output: settings_cli::SettingsOutput,
        #[command(subcommand)]
        action: Option<SettingsAction>,
    },
    /// Ask GitHub whether a newer version of Quickthorn has been released.
    Updates {
        #[command(subcommand)]
        action: updates_cli::UpdatesAction,
    },
    /// Start an embedded SFTP fixture server (CI / product loop; no Docker).
    ///
    /// Prints one `SFTP_FIXTURE host=… port=… user=… password=… marker=…
    /// root=… key_file=… agent=…` line (an accepted private key file, and the
    /// endpoint of a test SSH agent holding it), then blocks until SIGINT/SIGTERM. Serves a temp tree containing
    /// `remote-marker.txt` at the remote root.
    #[command(name = "sftp-fixture")]
    SftpFixture,
    /// Keymap operations (Task 8.4).
    Keymap {
        #[command(subcommand)]
        action: KeymapAction,
    },
    /// Command registry operations (Task 8.5).
    #[command(name = "commands")]
    CommandsCmd {
        #[command(subcommand)]
        action: CommandsAction,
    },
    /// Enumerate mounted drives/mount roots via `quickthorn-platform`.
    Drives {
        /// Only print entries of this volume kind (`system` | `local` | `network`).
        #[arg(long, value_parser = parse_drive_kind_arg)]
        kind: Option<VolumeKind>,
        /// Exit non-zero when no network mounts remain (implies `--kind network`
        /// when `--kind` is omitted).
        #[arg(long)]
        require_network: bool,
        /// Injectable drive list for CI / assisted-network product loops
        /// (same JSON shape as `workspace --drives-fixture`).
        #[arg(long, value_name = "FILE")]
        drives_fixture: Option<PathBuf>,
    },
    /// Browse the bounded DNS-SD + WS-Discovery LAN composite once.
    ///
    /// Does **not** register Locations — candidates are connect/mount hints
    /// only. CI / product loops inject `--discovery-fixture` JSON
    /// (`FakeDiscovery`) instead of live multicast.
    Discover {
        /// Injectable discovery fixture (`FakeDiscovery` JSON). Omitted → native
        /// merged LAN browse (`LanDiscoveryProbe`).
        #[arg(long, value_name = "FILE")]
        discovery_fixture: Option<PathBuf>,
        /// Optional drives fixture for SMB ↔ network Location correlation
        /// (same JSON shape as `workspace --drives-fixture`).
        #[arg(long, value_name = "FILE")]
        drives_fixture: Option<PathBuf>,
        /// Browse timeout in milliseconds (default 2000).
        #[arg(long, default_value_t = 2000)]
        timeout_ms: u64,
    },
    /// Preview an OS-owned SMB handoff, or explicitly run the Open sequence.
    #[command(name = "smb-assist")]
    SmbAssist {
        /// SMB server hostname or IP address.
        host: String,
        /// Explicit share name on that server.
        share: String,
        /// Run the Open sequence (OS mount argv, then a matching network Location).
        #[arg(long)]
        open: bool,
        /// JSON drive-fixture file injected as the workspace [`DriveCache`]
        /// probe (CI / product-loop without a real NAS). Omitted → native OS
        /// enumeration. See [`load_drives_fixture`].
        #[arg(long, value_name = "FILE")]
        drives_fixture: Option<PathBuf>,
    },
    /// Write stdin to `path`, replacing it atomically if it exists.
    Write {
        /// Destination. Its parent directory must already exist.
        path: PathBuf,
        /// Stop after `N` bytes have been accepted and abandon the write,
        /// leaving the destination untouched (requires `dev-fixtures`).
        ///
        /// Exists because the atomic-publish invariant cannot otherwise be
        /// proven from a shell: nothing a script can do makes a real write
        /// fail partway. See [`run_write`] for what it does and does not
        /// simulate.
        #[arg(long)]
        fail_after_bytes: Option<u64>,
    },
    /// Print `path`'s contents to stdout, byte for byte.
    Read {
        /// File to read.
        path: PathBuf,
    },
    /// Create one directory. The parent must already exist.
    Mkdir {
        /// Directory to create.
        path: PathBuf,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Create links to existing targets in a destination folder.
    Link {
        #[arg(long,default_value="symlink", value_parser=["symlink","hardlink","junction"])]
        kind: String,
        #[arg(long)]
        relative: bool,
        #[arg(long)]
        name: Option<String>,
        #[arg(long,value_enum,default_value_t=CliConflictPolicy::Fail)]
        on_conflict: CliConflictPolicy,
        #[arg(long)]
        check: bool,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        queue: QueueArgs,
        #[arg(required=true,num_args=2..,value_name="TARGET... DEST-DIR")]
        paths: Vec<PathBuf>,
    },
    /// Create one empty file. The parent must already exist.
    ///
    /// Named `new-file` (with `create` alias, not `touch`): this refuses an
    /// occupied path under Fail rather than updating timestamps or replacing
    /// content.
    #[command(name = "new-file", visible_alias = "create")]
    NewFile {
        /// File to create (zero bytes). Must not already exist.
        path: PathBuf,
        /// Launch the resolved F4 external editor after clean local creation.
        #[arg(long)]
        open_editor: bool,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Delete a file, a symlink, or a directory. Permanent — see `trash` for
    /// the recoverable alternative.
    Delete {
        /// Path to delete.
        path: PathBuf,
        /// Delete a directory and everything beneath it. Without this, a
        /// populated directory is refused rather than emptied.
        #[arg(long)]
        recursive: bool,
        // Flattened: clap then builds these outside this enum's large parse
        // frame, which the CLI's tests run on a 2 MB test-thread stack.
        #[command(flatten)]
        consent: read_only_cli::DeleteConsent,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Move a path to the OS trash / recycle bin (recoverable).
    ///
    /// Thin and non-recursive at the engine: one target, no `--recursive`.
    Trash {
        /// Path to move to trash.
        path: PathBuf,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Browse, restore, permanently delete, or empty items in the OS trash.
    TrashBin {
        #[command(subcommand)]
        action: TrashBinAction,
    },
    /// Move `from` to `to` within the same provider.
    Rename {
        /// Source path, which must exist.
        from: PathBuf,
        /// Destination path, which must not — unless `--overwrite`.
        to: PathBuf,
        /// Replace an existing non-directory destination. A directory
        /// destination is never replaced, even with this flag.
        ///
        /// This IS `rename`'s conflict policy, and it already defaults the way
        /// task 10.7 requires: without it a rename onto an occupied
        /// destination fails the item and touches nothing. A second
        /// `--on-conflict` flag beside it would be two spellings of one
        /// choice, so `copy` and `move` — which have no such flag — are the
        /// two that carry `--on-conflict`.
        #[arg(long)]
        overwrite: bool,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Batch-modify timestamps, Windows attributes, or POSIX permissions.
    #[command(visible_alias = "chmod-attr")]
    Attributes(attributes_split::AttributesArgs),
    /// Split one regular file into fixed-size numbered parts with optional manifest.
    Split(attributes_split::SplitArgs),
    /// Recombine ordered split parts atomically with optional manifest verification.
    Combine(attributes_split::CombineArgs),
    /// Inspect or invoke native OS shell context menu extensions (Windows Explorer).
    ShellMenu {
        #[command(subcommand)]
        action: shell_menu_cli::ShellMenuAction,
    },
    /// Run or dry-run external VCS quick actions (`git` / `svn`).
    Vcs {
        #[command(subcommand)]
        action: vcs_cli::VcsAction,
    },
    /// List, validate, and run user-owned external commands from `commands.toml`.
    UserCommands {
        #[command(subcommand)]
        action: user_commands_cli::UserCommandsAction,
    },
}

/// `quickthorn-cli queue` subcommands (task 10.5).
///
/// Every one of these drives the queue through `quickthorn_core::handle_command` /
/// `handle_query` — the surface a transport carries — never by calling
/// `quickthorn_ops::Engine` methods. See [`QueueSession`] for what that costs and
/// what it buys (including `recover --resume`, which sends
/// [`Command::ResumeRecovered`] per recovered Queued job).
///
/// `--queue` is repeated on each variant rather than living on the `queue`
/// group, so `quickthorn-cli queue list --queue DIR` parses — a global argument on
/// the parent could not be `required`, and a required flag is the right shape
/// when there is no default location to fall back to.
#[derive(Debug, Subcommand)]
pub enum QueueAction {
    /// Review or retry failed local actions with administrator rights.
    RetryElevated {
        job: u64,
        /// Zero-based index in the recorded failure list. Repeat to select more.
        #[arg(long = "item")]
        items: Vec<u32>,
        #[command(flatten)]
        review: elevation::ReviewArgs,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// One line per job, with its state and progress.
    List {
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Show a page of finished jobs, newest first.
    History {
        /// Filter by status: problems, completed, or cancelled.
        #[arg(long, value_parser = parse_history_status)]
        status: Option<StatusGroup>,
        /// Filter by operation kind. Repeat to match any of the given kinds.
        #[arg(long = "type", value_name = "KIND", value_parser = parse_history_kind)]
        kinds: Vec<OpKind>,
        /// Match a substring of a source, destination, or recorded failure path.
        #[arg(long, value_name = "TEXT")]
        path: Option<String>,
        /// Skip this many matching jobs.
        #[arg(long, default_value_t = 0, value_name = "N")]
        offset: u64,
        /// Return up to this many jobs (maximum 128).
        #[arg(long, default_value_t = 50, value_name = "N")]
        limit: u32,
        /// Print the QueueWindow reply as JSON.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Retry a finished job's recorded failed items and wait for the new job.
    Retry {
        /// The original job's numeric id.
        job: u64,
        /// Report what would be retried without submitting a job.
        #[arg(long)]
        dry_run: bool,
        /// Print the RetryOutcome reply as JSON.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Show where a finished job's first source, or its counterpart in the
    /// destination, is: the folder reveal would open and the item the
    /// cursor would land on. A one-shot invocation has no panes to drive;
    /// a `workspace` session drives them with `exec queue.reveal`.
    #[command(group(clap::ArgGroup::new("which").required(true)))]
    Reveal {
        /// The finished job's numeric id.
        job: u64,
        /// Show the job's first source.
        #[arg(long, group = "which")]
        source: bool,
        /// Show the first source's counterpart where the job wrote it.
        #[arg(long, group = "which")]
        destination: bool,
        /// The pane reveal would use: left or right. By default the active
        /// pane for `--source` and the other pane for `--destination`.
        #[arg(long, value_parser = parse_reveal_pane)]
        pane: Option<PaneSide>,
        /// Print the folder, item and any missing path as JSON.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// One job in full: state, progress, its current item and independent
    /// file-outcome counts, the collision it is parked on if any, and a
    /// bounded window of its recorded failures.
    ///
    /// `current_item` is narrower than it sounds: the engine clears it the
    /// moment an item stops moving for *any* reason — settled, skipped,
    /// failed, or **parked on a collision** — so it reads `(none)` at every
    /// boundary this command can ever actually catch a job at, live session
    /// or not. A parked job's blocked path is `conflict target=…`, printed
    /// separately, not `current_item`. What `current_item` names is a file
    /// mid-transfer, which no one-shot command (or scripted CLI test) can
    /// hold still to observe without racing the worker thread.
    ///
    /// Timing (`elapsed_ms`/`rate_bytes_per_sec`/`eta_ms`) is a different
    /// axis: it is a live, in-process fact this process reports only for a
    /// job its own engine is actually running. A queue directory reopened
    /// after an earlier invocation finished with it — including this same
    /// job once it has settled — answers `elapsed_ms=unavailable`, never a
    /// stale or fabricated value; `files_succeeded`/`skipped`/`failed`
    /// likewise fall back to `files_split_known=false` once the per-file
    /// split has not survived into this process. No daemon keeps a queue's
    /// live session state across invocations, and this command does not
    /// pretend one does.
    Show {
        /// The job's numeric id, as `queue list` prints it.
        job: u64,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Ask a running job to stop at the next item boundary.
    Pause {
        job: u64,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Let a paused job continue from where it stopped.
    Resume {
        job: u64,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Stop a job for good. Items already completed stay completed.
    Cancel {
        job: u64,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Settle the collision a job is parked on.
    Resolve {
        job: u64,
        /// What to do with the collision. `ask` is deliberately not an
        /// option: it is a question, not an answer.
        #[arg(long, value_enum)]
        decision: CliConflictDecision,
        /// Apply the decision to every *later* collision in this job too.
        /// Without it, the decision settles this one collision and the job
        /// parks again on the next.
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Answer one collision with an exact destination basename.
    ResolveNamed {
        job: u64,
        #[arg(long)]
        name: String,
        /// Fence an observation from this engine lifetime, not a restart token.
        #[arg(long)]
        generation: Option<u64>,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Answer the failure a job is currently parked on.
    ResolveFailure {
        job: u64,
        #[arg(long, value_enum)]
        decision: CliFailureDecision,
        #[command(flatten)]
        review: elevation::ReviewArgs,
        /// Fence an observation from this engine lifetime, not a restart token.
        #[arg(long)]
        generation: Option<u64>,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Answer the read-only question a permanent delete is parked on.
    ResolveReadOnly(read_only_cli::ResolveReadOnlyArgs),
    /// Report what a killed process left in this queue.
    ///
    /// Opening the queue is itself the rollback: staging artefacts a killed
    /// process left behind are discarded before anything runs. What this
    /// prints is the jobs that came back unfinished. It deliberately does
    /// **not** restart them — a file manager that resumed copying before
    /// anyone could look would be a surprising thing — so resuming is
    /// `--resume`, spelled out.
    Recover {
        /// Start the recovered jobs, rather than only reporting them.
        #[arg(long)]
        resume: bool,
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Remove every finished job from Operations History.
    ///
    /// Active, paused, queued, and parked jobs stay untouched, as do the
    /// global undo and redo lists.
    ClearHistory {
        #[command(flatten)]
        at: QueueLocation,
    },
    /// Remove one finished job from Operations History.
    Dismiss {
        /// Numeric id of the finished job to remove from history.
        job: u64,
        #[command(flatten)]
        at: QueueLocation,
    },
}

fn parse_history_status(value: &str) -> Result<StatusGroup, String> {
    match value {
        "problems" => Ok(StatusGroup::Problems),
        "completed" => Ok(StatusGroup::Completed),
        "cancelled" => Ok(StatusGroup::Cancelled),
        _ => Err("expected problems, completed, or cancelled".to_owned()),
    }
}

fn parse_reveal_pane(value: &str) -> Result<PaneSide, String> {
    parse_pane(value).map_err(|error| error.to_string())
}

fn parse_history_kind(value: &str) -> Result<OpKind, serde_json::Error> {
    serde_json::from_value(serde_json::Value::String(value.to_owned()))
}

/// `quickthorn-cli keymap` subcommands (tasks 8.1-8.4).
///
/// `Set`/`Unset`/`Reset` are the production caller that closes the deferral
/// registered against task 3.3: `Command::RebindKey`/`UnbindKey`/
/// `ResetKeymap` were implemented and unit-tested, but until these variants
/// existed nothing in `quickthorn-cli` (or any other shipping binary) ever called
/// `Workspace::set_user_keymap_store`, so dispatching them against a real
/// workspace always answered the typed `KeymapIo("no user keymap store
/// configured")` refusal — reachable from a test harness, never from a
/// terminal. See `run_keymap_set`/`open_keymap_workspace` in `lib.rs`.
#[derive(Debug, Subcommand)]
pub enum KeymapAction {
    /// Resolve one chord against the full composed keymap — shipped default,
    /// then the selected preset, then `keymap.toml` overrides — and print the
    /// resolved command id. `"no binding"` (exit 0, not an error) if the
    /// chord isn't bound to anything.
    Resolve {
        /// A chord string in [`Chord`]'s grammar, e.g. `"Ctrl+PgUp"`.
        chord: String,
        /// Include the shipped terminal variant before user overrides.
        #[arg(long)]
        terminal: bool,
        /// Settings TOML path — where `[keymap] preset` is read from.
        /// Omitted → platform `data_dir()/settings.toml`.
        ///
        /// Resolution composes the same layer stack the desktop and TUI do,
        /// so the selected preset changes the answer. Without this flag a
        /// preset written with `settings set --settings-store PATH` could
        /// not be checked against the file it was written to.
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        /// User keymap override TOML path. Omitted → platform
        /// `data_dir()/keymap.toml` (missing file → no overrides).
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
    },
    /// List every registered command's id and its LIVE chords — generated
    /// from the keymap actually in effect (shipped default, then the
    /// selected preset, then this store's overrides), so the listing cannot
    /// drift from the bindings it documents (Phase 7's "keymap reference
    /// generated from the command registry" bullet, and the
    /// keymap-customization spec's "The CLI lists commands with their live
    /// bindings" scenario).
    ///
    /// Renders identically to `quickthorn-cli commands list` (same
    /// `Query::Commands` payload, same one renderer — see
    /// `render_commands_query`'s doc comment).
    /// Both commands accept the same optional settings/keymap/favorites paths;
    /// omitted flags retain the platform defaults.
    List {
        /// Fuzzy subsequence query over command ids/titles, same as
        /// `commands list --query`. Omitted (or empty) lists the whole
        /// registry.
        #[arg(long)]
        query: Option<String>,
        /// Include the shipped terminal variant before user overrides.
        #[arg(long)]
        terminal: bool,
        /// Settings TOML path — where `[keymap] preset` is read from.
        /// Omitted → platform `data_dir()/settings.toml`.
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        /// User keymap override TOML path. Omitted → platform
        /// `data_dir()/keymap.toml` (missing file → no overrides).
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
        /// Favorites TOML path used to resolve binding targets.
        #[arg(long, value_name = "PATH")]
        hotlist_store: Option<PathBuf>,
    },
    /// Rebind `chord` to dispatch `command` — `Command::RebindKey`,
    /// persisted to the user keymap overrides store. Refused (a typed core
    /// error, surfaced as actionable text) when: the chord will not parse;
    /// `command` is not a registered id; `command` requires arguments a bare
    /// chord cannot supply; or `chord` is shadowed by an already-bound
    /// shorter prefix and so could never fire.
    Set {
        /// A chord string in [`Chord`]'s grammar, e.g. `"Ctrl+PgUp"`.
        chord: String,
        /// A registered command id, e.g. `"nav.parent"`.
        command: String,
        /// JSON command arguments (omitted or null keeps legacy behavior).
        #[arg(long, value_name = "JSON")]
        args: Option<String>,
        /// Validate rebinds against the terminal variant before user overrides.
        #[arg(long)]
        terminal: bool,
        /// Settings TOML path — the preset layer `RebindKey` composes
        /// against to compute which command(s) this rebind displaces.
        /// Omitted → platform `data_dir()/settings.toml`.
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        /// User keymap override TOML path this rebind is written to.
        /// Omitted → platform `data_dir()/keymap.toml`.
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
        /// Favorites TOML path used to validate a captured favorite ID.
        #[arg(long, value_name = "PATH")]
        hotlist_store: Option<PathBuf>,
    },
    /// Audit a binding in desktop and terminal compositions without writing.
    Preview {
        chord: String,
        command: String,
        #[arg(long, value_name = "JSON")]
        args: Option<String>,
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
        #[arg(long, value_name = "PATH")]
        hotlist_store: Option<PathBuf>,
    },
    /// Unbind `chord` — `Command::UnbindKey`. Masks the chord in the user
    /// overrides store so it resolves to no command regardless of the
    /// shipped default or preset beneath it (unlike `reset`, which restores
    /// that lower layer).
    Unset {
        /// A chord string in [`Chord`]'s grammar, e.g. `"Ctrl+PgUp"`.
        chord: String,
        /// User keymap override TOML path this unbind is written to.
        /// Omitted → platform `data_dir()/keymap.toml`.
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
    },
    /// Reset one chord's override, or every override when `--chord` is
    /// omitted — `Command::ResetKeymap`. A chord goes back to resolving
    /// through whatever lower layer (shipped default, preset) would
    /// otherwise supply it; this is the recovery path for a `keymap.toml`
    /// broken badly enough that it must be repaired without hand-editing it.
    Reset {
        /// The single chord to reset. Omitted resets EVERY override in the
        /// store.
        #[arg(long, value_name = "CHORD")]
        chord: Option<String>,
        /// User keymap override TOML path to reset. Omitted → platform
        /// `data_dir()/keymap.toml`.
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
    },
    /// Select a keymap preset by name (`quickthorn-default` | `vanilla-tc`).
    ///
    /// A thin alias for `quickthorn-cli settings set keymap.preset <PRESET>` — it
    /// dispatches through that exact function (`run_settings_set`), the same
    /// `Command::UpdateSettings` core call and the same typed refusal for an
    /// unrecognized name. "Select a preset" is one of the
    /// keymap-customization spec's own headless-reachable capabilities, so
    /// it gets a `keymap`-namespaced entry point; the mutation itself is
    /// settings state, not a `UserKeymapStore` write, so it reuses the
    /// settings machinery rather than duplicating it.
    Preset {
        /// `quickthorn-default` or `vanilla-tc`.
        preset: String,
        /// Settings TOML path this preset is written to. Omitted → platform
        /// `data_dir()/settings.toml`.
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
    },
}

/// `quickthorn-cli commands` subcommands.
#[derive(Debug, Subcommand)]
pub enum CommandsAction {
    /// List every registered command's id and current binding(s),
    /// optionally narrowed by a fuzzy subsequence query.
    List {
        /// Fuzzy subsequence query over command ids/titles (see
        /// `quickthorn_core::Registry::fuzzy_match`). Omitted (or empty) lists
        /// the whole registry.
        #[arg(long)]
        query: Option<String>,
        /// Include the shipped terminal variant before user overrides.
        #[arg(long)]
        terminal: bool,
        #[arg(long, value_name = "PATH")]
        settings_store: Option<PathBuf>,
        #[arg(long, value_name = "PATH")]
        keymap_store: Option<PathBuf>,
        #[arg(long, value_name = "PATH")]
        hotlist_store: Option<PathBuf>,
    },
}

/// `quickthorn-cli settings` subcommands (phase-7-ux-polish task 3.1). Bare
/// `quickthorn-cli settings` (no subcommand) shows the current settings.
#[derive(Debug, Subcommand)]
pub enum SettingsAction {
    /// Show the current settings.
    Show,
    /// Show the accent colors each theme would use. Saves nothing.
    Accents {
        /// Workspace style to preview, standard or modern. Default: the saved one.
        #[arg(long)]
        background: Option<String>,
        /// Accent to try: brass, teal, green, violet, pink, graphite, or a
        /// color like "#2a9d8f". Default: the saved one.
        #[arg(long)]
        accent: Option<String>,
    },
    /// Read one settings field.
    Get {
        /// Settings field name, such as `ui.folder_tree`.
        field: String,
    },
    /// Set one settings field.
    Set {
        /// Field name — one of `ui.theme`, `ui.first_run_seen`,
        /// `ui.pane_split_percent`, `ui.command_dock`, `ui.folder_tree`, `ui.context_menu` (`quickthorn` or `system`),
        /// `ui.mouse_back_button` (`previous` or `parent`), `ui.right_click_selects`,
        /// `ui.exact_sizes`, `ui.folder_brackets`, `ui.confirm_drop`, `ui.keep_marks`, `ui.rename_selects_extension`,
        /// `ui.date_format` (`standard`, or a pattern like `DD.MM.YYYY`, `MM/DD/YYYY` or `YYYY-MM-DD`),
        /// `ui.time_format` (`24h` or `12h`),
        /// `ui.background` (`standard` or `modern` for Porcelain, Carbon and Harbor),
        /// `ui.accent` (brass, teal, green, violet, pink, graphite, or a color
        /// like "#2a9d8f"; marks the active pane, current file and focus),
        /// `ui.system_dark_theme` (`dark` or `night-quickthorn`; what the
        /// system theme uses when your device is dark), `keymap.preset`,
        /// `tools.editor`, `tools.shell`, `tools.terminal`,
        /// `viewer.default_mode`, `panel.show_hidden`, `panel.sort_key`,
        /// `panel.sort_direction`, `safety.confirm_permanent_delete`,
        /// `find.record_recent_searches` (turning it off clears the
        /// recent-searches history), `find.use_system_index` (off or auto),
        /// `archive.remember_passwords` (while_open or until_exit),
        /// `performance.write_mode` (safe or fast), `performance.ntfs_mft_scan` (true or false),
        /// `clipboard.clear_after` (off, 30s, 1m or 5m), `clipboard.skip_history` (true or false),
        /// `updates.check` (true or false),
        /// `history.keep_days` (0 through 3650), `history.keep_jobs` (10 through 100000),
        /// `ops.undo_max_steps` (undo steps kept, 1 through 1000), or
        /// `ops.undo_backup_max_mb` (MiB of replaced-file backups undo keeps,
        /// 1 through 1048576).
        field: String,
        /// New value: for the enumerated fields (`ui.theme`,
        /// `keymap.preset`, `viewer.default_mode`, `panel.sort_key`,
        /// `panel.sort_direction`) this is passed through unvalidated and
        /// checked by core's typed refusal (`system | dark | light |
        /// night-quickthorn`, `quickthorn-default | vanilla-tc`, `auto | text | hex`,
        /// `name | ext | size | mtime`, `asc | desc` respectively);
        /// `tools.editor` is freeform; `ui.pane_split_percent` is an integer
        /// from 25 through 75; `ui.column_widths` is `<ext>,<size>,<modified>`
        /// in CSS pixels (each 24 through 640); the booleans (`ui.first_run_seen`,
        /// `panel.show_hidden`, `safety.confirm_permanent_delete`) are exactly
        /// `true`/`false`.
        #[arg(allow_negative_numbers = true)]
        value: String,
    },
}

/// `quickthorn-cli connections` subcommands (Phase 5 connection manager).
#[derive(Debug, Subcommand)]
pub enum ConnectionsAction {
    /// List saved connections (one `connection:` line each).
    List {
        /// Connections TOML path. Omitted → platform `data_dir()/connections.toml`.
        #[arg(long, value_name = "PATH")]
        store: Option<PathBuf>,
    },
    /// Upsert a saved connection (no password — secrets stay in keychain).
    Save {
        /// Unique nickname within the store.
        #[arg(long)]
        nickname: String,
        /// Remote protocol. FTPS and WebDAV use TLS by default.
        #[arg(long, value_enum, default_value_t = CliConnectionKind::Sftp)]
        kind: CliConnectionKind,
        /// Hostname or IP.
        #[arg(long)]
        host: String,
        /// Account name for SFTP, FTP, FTPS or WebDAV. Omit for SMB.
        #[arg(long)]
        user: Option<String>,
        /// FTPS negotiation (explicit or implicit). Plain FTP requires --kind ftp.
        #[arg(long,value_parser=["explicit","implicit"])]
        tls_mode: Option<String>,
        /// Allow unencrypted WebDAV over HTTP.
        #[arg(long)]
        unencrypted: bool,
        /// Authenticate WebDAV with a bearer token in the password field.
        #[arg(long)]
        bearer: bool,
        /// TCP port (defaults to the protocol port).
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Remote starting folder or WebDAV base path.
        #[arg(long, visible_alias = "base-path")]
        remote_root: Option<String>,
        /// SMB share name. Required for `--kind smb`.
        #[arg(long)]
        share: Option<String>,
        /// Flag this entry for auto-reconnect on workspace open.
        #[arg(long, default_value_t = false)]
        auto_reconnect: bool,
        /// SFTP sign-in method. A passphrase is never saved here.
        #[arg(long, value_enum, default_value_t = CliSftpAuth::Password)]
        auth: CliSftpAuth,
        /// Private key file. Required for `--auth key`.
        #[arg(long, value_name = "PATH")]
        key_file: Option<PathBuf>,
        /// Connections TOML path. Omitted → platform `data_dir()/connections.toml`.
        #[arg(long, value_name = "PATH")]
        store: Option<PathBuf>,
    },
    /// Delete a saved connection by nickname.
    Delete {
        /// Nickname to remove.
        nickname: String,
        /// Connections TOML path. Omitted → platform `data_dir()/connections.toml`.
        #[arg(long, value_name = "PATH")]
        store: Option<PathBuf>,
    },
    /// Connect by saved nickname (password from keychain, or `--password` for fixtures).
    Connect {
        /// Saved connection nickname.
        nickname: String,
        /// Connections TOML path. Omitted → platform `data_dir()/connections.toml`.
        #[arg(long, value_name = "PATH")]
        store: Option<PathBuf>,
        /// One-shot password for fixture / e2e (empty → keychain / fake store).
        ///
        /// When set, the CLI uses an in-memory fake credential store seeded
        /// with this value so CI does not need Secret Service.
        #[arg(long)]
        password: Option<RedactedString>,
        /// Accept any SSH host key (fixture/e2e only).
        #[arg(long, default_value_t = false)]
        insecure_accept_any_host_key: bool,
        /// Learn unknown host key into known_hosts.
        #[arg(long, default_value_t = false)]
        accept_new_host_key: bool,
        /// OpenSSH-format known_hosts path.
        #[arg(long, value_name = "PATH")]
        known_hosts: Option<PathBuf>,
        /// Local pane root for the short-lived workspace (default: temp dir).
        #[arg(long, value_name = "DIR")]
        root: Option<PathBuf>,
        /// JSON drive-fixture file injected as the workspace [`DriveCache`]
        /// probe (CI / product-loop without a real NAS). Omitted → native OS
        /// enumeration.
        #[arg(long, value_name = "FILE")]
        drives_fixture: Option<PathBuf>,
    },
}

/// Stack reserved for parsing and dispatching every command. Windows gives the
/// process main thread only 1 MiB, and Clap's full command graph plus the
/// dispatch frames overflow it in the debug build before any command runs
/// (even `--help`). Rust-spawned threads take an explicit size, so the whole
/// CLI runs on one worker thread with this much stack on every platform.
const DISPATCH_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Run the CLI with process args and return the process exit code.
pub fn run_main() -> Result<i32, CliError> {
    let worker = std::thread::Builder::new()
        .name("quickthorn-cli".to_owned())
        .stack_size(DISPATCH_STACK_BYTES)
        .spawn(run_main_inner)
        .map_err(|err| CliError::Msg(format!("failed to start cli worker: {err}")))?;
    // A panic keeps Rust's own exit (101 and its message), as on the main thread.
    worker
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[inline(never)]
fn run_main_inner() -> Result<i32, CliError> {
    let mut cli = hotlist::parse_cli()?;
    alias_paths::resolve_content_paths(&mut cli.command)?;
    match cli.command {
        Commands::Run {
            path,
            yes,
            terminal,
            settings_store,
            line,
        } => return cmdline::run(&path, yes, terminal, settings_store, line),
        Commands::Hotlist { action } => hotlist::run(action),
        Commands::Colors(args) => colors::run(args),
        Commands::Suggestions { action } => suggestions::run(action),
        Commands::ProjectPlaces { action } => project_places::run(action),
        Commands::Managed(args) => return managed::run(args),
        Commands::Ls {
            path,
            provider,
            fixture,
            offset,
            len,
            json,
            file_colors_store,
        } => {
            if json {
                run_ls_json(
                    provider,
                    &path,
                    fixture.as_deref(),
                    offset,
                    len,
                    file_colors_store,
                )
            } else {
                let out = match provider {
                    CliProvider::Local => format_ls_local(&path, offset, len, file_colors_store)?,
                    CliProvider::Fake => run_ls(provider, &path, fixture.as_deref(), offset, len)?,
                };
                print!("{out}");
                Ok(())
            }
        }
        Commands::Sort {
            path,
            key,
            desc,
            offset,
            len,
        } => {
            let out = run_sort_local(&path, key, desc, offset, len)?;
            print!("{out}");
            Ok(())
        }
        Commands::Filter {
            path,
            pattern,
            offset,
            len,
        } => {
            let out = run_filter_local(&path, &pattern, offset, len)?;
            print!("{out}");
            Ok(())
        }
        Commands::Find {
            root,
            name,
            content,
            match_case,
            regex,
            whole_words,
            target,
            min_size,
            max_size,
            modified_within_days,
            max_depth,
            index,
            output,
            action,
            criteria,
            offset,
            len,
        } => {
            if let Some(find_index_cli::FindAction::IndexStatus { root, refresh }) = action {
                print!("{}", find_index_cli::run_status(&root, refresh, &output)?);
                return Ok(0);
            }
            let out = run_find_with_output(
                &root,
                &name,
                content,
                FindFilterFlags {
                    match_case,
                    regex,
                    whole_words,
                    target,
                    min_size,
                    max_size,
                    modified_within_days,
                    max_depth,
                    index,
                },
                &criteria,
                (offset, len),
                &output,
            )?;
            print!("{out}");
            Ok(())
        }
        Commands::Sync(args) => {
            println!("{}", args.run()?.trim_end());
            Ok(())
        }
        Commands::Diff(args) => {
            println!("{}", args.run()?.trim_end_matches('\n'));
            Ok(())
        }
        Commands::View {
            path,
            mode,
            offset,
            len,
            column_offset,
            columns,
            page,
            search,
            regex,
            case_sensitive,
        } => {
            let search = search.map(|needle| quickthorn_api::ViewSearchArgs {
                target: quickthorn_api::ViewTarget::View,
                needle,
                match_case: case_sensitive,
                regex,
                anchor_line: Some(offset),
            });
            let out = run_view_with_options(
                &path,
                mode,
                offset,
                len,
                (column_offset, columns),
                page,
                search,
            )?;
            print!("{out}");
            Ok(())
        }
        Commands::Edit { path, editor } => run_edit_with_editor(&path, editor.as_deref()),
        Commands::Editors {
            command,
            store,
            json,
        } => {
            let out = run_editors(command, store, json)?;
            print!("{out}");
            Ok(())
        }
        Commands::Terminal {
            path,
            settings_store,
        } => run_terminal_with_settings(&path, settings_store),
        Commands::MultiRename {
            paths,
            rules,
            store,
            preset,
            names_file,
            presets,
        } => match presets {
            Some(command) => {
                // Only `--store` applies to `presets`. Clap accepts the other
                // arguments before the subcommand; dropping them silently would
                // save a preset without the rules the user typed (F112).
                // Clap also lists the subcommand itself as a path.
                if paths.iter().any(|path| path.as_os_str() != "presets")
                    || preset.is_some()
                    || names_file.is_some()
                    || !rules.is_default()
                {
                    return Err(CliError::Msg(
                        "only --store can come before `presets`; put rule flags after \
                         `presets save NAME`"
                            .to_owned(),
                    ));
                }
                run_multi_rename_presets(command, store)
            }
            None => run_multi_rename(
                &paths,
                MultiRenameSource::from_flags(rules.to_json(), preset, names_file.as_deref())?,
                store,
            ),
        },
        Commands::Watch { path, take } => run_watch_local(&path, take),
        Commands::Bench {
            target: Some(BenchTarget::TrashInventory { items, seed, json }),
            ..
        } => {
            #[cfg(feature = "dev-fixtures")]
            {
                trash_inventory_bench::run(items, seed, json)
            }
            #[cfg(not(feature = "dev-fixtures"))]
            {
                let _ = (items, seed, json);
                Err(CliError::Msg(
                    "`bench trash-inventory` requires the `dev-fixtures` feature".into(),
                ))
            }
        }
        Commands::Bench {
            small_files: true,
            entries,
            iterations,
            check,
            small_files_root,
            ..
        } => {
            #[cfg(feature = "dev-fixtures")]
            {
                small_file_bench::run(entries, iterations, check, small_files_root.as_deref())
            }
            #[cfg(not(feature = "dev-fixtures"))]
            {
                let _ = (entries, iterations, check, small_files_root);
                Err(CliError::Msg(
                    "`bench --small-files` requires the `dev-fixtures` feature".into(),
                ))
            }
        }
        Commands::Bench {
            dynamic_targets: true,
            entries,
            favorites,
            iterations,
            ..
        } => {
            #[cfg(feature = "dev-fixtures")]
            {
                dynamic_bench::run(entries, favorites, iterations)
            }
            #[cfg(not(feature = "dev-fixtures"))]
            {
                let _ = (entries, favorites, iterations);
                Err(CliError::Msg(
                    "`bench --dynamic-targets` requires the `dev-fixtures` feature".into(),
                ))
            }
        }
        Commands::Bench {
            space_usage: true, ..
        } => space_usage_bench::run(),
        Commands::Bench {
            folder_tree: true, ..
        } => folder_tree_bench::run(),
        Commands::Bench {
            ops_matrix: true,
            entries,
            ops_matrix_root,
            ..
        } => ops_matrix_bench::run(entries, ops_matrix_root.as_deref()),
        Commands::Bench {
            newest_file: true,
            entries,
            iterations,
            ..
        } => run_bench_newest_file(entries, iterations),
        Commands::Bench { check, entries, .. } => run_bench(check, entries),
        #[cfg(feature = "dev-fixtures")]
        Commands::Soak { action } => run_soak(action),
        Commands::Workspace {
            root,
            queue,
            drives_fixture,
            fixtures,
            hang_list,
            sftp_host,
            sftp_port,
            sftp_user,
            sftp_password,
            sftp_auth,
            sftp_key_file,
            sftp_remote_root,
            sftp_insecure_accept_any_host_key,
            sftp_accept_new_host_key,
            sftp_store_password,
            sftp_known_hosts,
            connections_store,
            settings_store,
            session_store,
            hotlist_store,
            saved_searches_store,
            no_auto_reconnect,
            fake_credentials,
        } => {
            let stdin = io::stdin();
            let sftp = SftpConnectDefaults {
                host: sftp_host,
                port: sftp_port,
                username: sftp_user,
                password: sftp_password,
                auth: sftp_auth,
                key_file: sftp_key_file,
                remote_root: sftp_remote_root,
                insecure_accept_any_host_key: sftp_insecure_accept_any_host_key,
                accept_new_host_key: sftp_accept_new_host_key,
                store_password: sftp_store_password,
                known_hosts_path: sftp_known_hosts,
            };
            let connections = WorkspaceConnectionsOptions {
                connections_store,
                settings_store,
                session_store,
                hotlist_store,
                saved_searches_store,
                no_auto_reconnect,
                fake_credentials,
            };
            run_workspace_with_queue(
                &root,
                queue.as_deref(),
                drives_fixture.as_deref(),
                &fixtures,
                hang_list.as_deref(),
                &sftp,
                &connections,
                stdin.lock(),
            )
        }
        Commands::Connections { action } => run_connections(action),
        Commands::ShellMenu { action } => shell_menu_cli::run_shell_menu(action),
        Commands::Vcs { action } => vcs_cli::run_vcs(action),
        Commands::UserCommands { action } => user_commands_cli::run_user_commands(action),
        Commands::Settings {
            store,
            saved_searches_store,
            suggestions_store,
            output,
            action,
        } => settings_cli::run(
            store,
            saved_searches_store,
            suggestions_store,
            action,
            output,
        ),
        Commands::Updates { action } => updates_cli::run(action),
        Commands::SftpFixture => run_sftp_fixture(),
        Commands::Keymap { action } => match action {
            KeymapAction::Resolve {
                chord,
                terminal,
                settings_store,
                keymap_store,
            } => {
                let out =
                    run_keymap_resolve_variant(&chord, settings_store, keymap_store, terminal)?;
                print!("{out}");
                Ok(())
            }
            KeymapAction::List {
                query,
                terminal,
                settings_store,
                keymap_store,
                hotlist_store,
            } => {
                let out = run_keymap_list_variant(
                    query.as_deref(),
                    settings_store,
                    keymap_store,
                    hotlist_store,
                    terminal,
                )?;
                print!("{out}");
                Ok(())
            }
            KeymapAction::Set {
                chord,
                command,
                args,
                terminal,
                settings_store,
                keymap_store,
                hotlist_store,
            } => {
                let out = run_keymap_set_variant(
                    &chord,
                    &command,
                    parse_binding_args(args.as_deref())?,
                    settings_store,
                    keymap_store,
                    hotlist_store,
                    terminal,
                )?;
                print!("{out}");
                Ok(())
            }
            KeymapAction::Preview {
                chord,
                command,
                args,
                settings_store,
                keymap_store,
                hotlist_store,
            } => {
                let context =
                    StandaloneBindings::new(settings_store, keymap_store, hotlist_store, false)?;
                let preview = quickthorn_core::binding_preview(
                    context.sources(),
                    &context.dispatch.registry,
                    context.favorites.as_ref(),
                    &chord,
                    &command,
                    parse_binding_args(args.as_deref())?,
                    None,
                )
                .map_err(hotlist_cli_error)?;
                print!("{}", json_record("binding-preview", &preview)?);
                Ok(())
            }
            KeymapAction::Unset {
                chord,
                keymap_store,
            } => {
                let out = run_keymap_unset(&chord, keymap_store)?;
                print!("{out}");
                Ok(())
            }
            KeymapAction::Reset {
                chord,
                keymap_store,
            } => {
                let out = run_keymap_reset(chord.as_deref(), keymap_store)?;
                print!("{out}");
                Ok(())
            }
            KeymapAction::Preset {
                preset,
                settings_store,
            } => {
                let out = run_keymap_preset(&preset, settings_store)?;
                print!("{out}");
                Ok(())
            }
        },
        Commands::CommandsCmd {
            action:
                CommandsAction::List {
                    query,
                    terminal,
                    settings_store,
                    keymap_store,
                    hotlist_store,
                },
        } => {
            let out = run_keymap_list_variant(
                query.as_deref(),
                settings_store,
                keymap_store,
                hotlist_store,
                terminal,
            )?;
            print!("{out}");
            Ok(())
        }
        Commands::Drives {
            kind,
            require_network,
            drives_fixture,
        } => {
            let out = run_drives(kind, require_network, drives_fixture.as_deref())?;
            print!("{out}");
            Ok(())
        }
        Commands::Discover {
            discovery_fixture,
            drives_fixture,
            timeout_ms,
        } => {
            let out = run_discover(
                discovery_fixture.as_deref(),
                drives_fixture.as_deref(),
                timeout_ms,
            )?;
            print!("{out}");
            Ok(())
        }
        Commands::SmbAssist {
            host,
            share,
            open,
            drives_fixture,
        } => {
            let out = run_smb_assist(
                &host,
                &share,
                open,
                Arc::new(OsSystemOpener::new()) as Arc<dyn SystemOpener>,
                drives_fixture.as_deref(),
            )?;
            print!("{out}");
            Ok(())
        }
        Commands::Write {
            path,
            fail_after_bytes,
        } => {
            let stdin = io::stdin();
            run_write(&path, stdin.lock(), fail_after_bytes)
        }
        Commands::Read { path } => {
            let bytes = run_read(&path)?;
            io::stdout().write_all(&bytes)?;
            Ok(())
        }
        Commands::Link {
            kind,
            relative,
            name,
            on_conflict,
            check,
            json,
            queue,
            paths,
        } => {
            let args = quickthorn_api::CreateLinkArgs {
                kind: match kind.as_str() {
                    "hardlink" => quickthorn_api::LinkKind::Hardlink,
                    "junction" => quickthorn_api::LinkKind::Junction,
                    _ => quickthorn_api::LinkKind::Symlink,
                },
                target_form: relative.then_some(quickthorn_api::LinkTargetForm::Relative),
                name,
                on_conflict: Some(on_conflict.into()),
            };
            run_links(paths, args, check, json, queue.options())
        }
        Commands::Mkdir { path, queue } => {
            let out = run_mkdir_queued(&path, queue.options())?;
            print!("{out}");
            Ok(())
        }
        Commands::NewFile {
            path,
            open_editor,
            queue,
        } => {
            let out = run_new_file_queued_with_open_editor(&path, open_editor, queue.options())?;
            print!("{out}");
            Ok(())
        }
        Commands::Delete {
            path,
            recursive,
            consent,
            queue,
        } => {
            let read_only = read_only_cli::delete_policy(consent.delete_read_only);
            let out = run_delete_queued(&path, recursive, consent.yes, read_only, queue.options())?;
            print!("{out}");
            Ok(())
        }
        Commands::Trash { path, queue } => {
            let out = run_trash_queued(&path, queue.options())?;
            print!("{out}");
            Ok(())
        }
        Commands::TrashBin { action } => {
            let out = run_trash_bin(action)?;
            if !out.is_empty() {
                println!("{out}");
            }
            Ok(())
        }
        Commands::Rename {
            from,
            to,
            overwrite,
            queue,
        } => {
            let out = run_rename_queued(&from, &to, overwrite, queue.options())?;
            print!("{out}");
            Ok(())
        }
        Commands::Copy {
            paths,
            on_conflict,
            queue,
            transfer,
        } => transfer_cli::run(
            &paths,
            on_conflict.into(),
            queue.options(),
            transfer,
            quickthorn_api::TransferOperation::Copy,
        ),
        Commands::MoveCmd {
            paths,
            on_conflict,
            queue,
            transfer,
        } => transfer_cli::run(
            &paths,
            on_conflict.into(),
            queue.options(),
            transfer,
            quickthorn_api::TransferOperation::Move,
        ),
        Commands::Jobs { action } => transfer_cli::jobs(action),
        Commands::Queue { action } => match run_queue(action) {
            Ok(out) => {
                print!("{out}");
                Ok(())
            }
            Err(CliError::RetryJob { submitted, error }) => {
                print!("{submitted}");
                Err(*error)
            }
            Err(error) => Err(error),
        },
        Commands::Undo(args) => undo_cli::print_undo(&args),
        Commands::Redo(at) => undo_cli::print_redo(&at.queue),
        Commands::Unpack(args) => archive_cli::unpack(args),
        Commands::Pack(args) => archive_cli::pack(args),
        Commands::ArchiveTest(args) => archive_cli::test_archives(args),
        Commands::Attributes(args) => {
            let out = run_attributes(args)?;
            print!("{out}");
            Ok(())
        }
        Commands::Split(args) => {
            let out = run_split(args)?;
            print!("{out}");
            Ok(())
        }
        Commands::Combine(args) => {
            let out = run_combine(args)?;
            print!("{out}");
            Ok(())
        }
    }
    .map(|()| 0)
}

// ------------------------------------------------------- the write side ---
//
// `mkdir`, `new-file`, `delete`, `trash` and `rename` are jobs: they resolve a
// path and hand it to the operation engine (`QueueSession`). `write` and `read`
// are not, and stay on the provider — see the `--- the operation queue ---`
// section below for why that is the shape of the thing rather than unfinished
// work, and `tests/layering.rs` for the test that stops it spreading.

/// Resolve an OS path that **may not exist yet** to its provider and
/// mount-relative [`VPath`].
///
/// [`canonicalize_to_vpath`] cannot serve the write side: `canonicalize`
/// fails on a path that is not there, which is the normal case for `write`,
/// `mkdir` and a rename destination. So an absent path is resolved through
/// its parent — which must exist, and whose absence is reported as *the
/// parent's* problem, because "no such file or directory: /a/b/c.txt" sends
/// the reader looking for the wrong thing when it is `/a/b` that is missing.
fn resolve_write_target(
    os_path: &Path,
) -> Result<(Arc<dyn VfsProvider + Send + Sync>, VPath), CliError> {
    let vpath = match std::fs::canonicalize(os_path) {
        Ok(canonical) => {
            VPath::from_os_path(&canonical).map_err(|e| CliError::Path(e.to_string()))?
        }
        Err(_) => {
            let name = os_path
                .file_name()
                .ok_or_else(|| CliError::Path(format!("{} names no entry", os_path.display())))?;
            let parent = match os_path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let canonical_parent = std::fs::canonicalize(parent).map_err(|e| {
                CliError::Path(format!(
                    "{}: {e} (the parent directory of {})",
                    parent.display(),
                    os_path.display()
                ))
            })?;
            let mut vpath = VPath::from_os_path(&canonical_parent)
                .map_err(|e| CliError::Path(e.to_string()))?;
            vpath.push(VfsName::from(name.to_os_string()));
            vpath
        }
    };
    MountTable::platform_local()
        .resolve(&vpath)
        .map_err(|e| CliError::Path(e.to_string()))
}

/// Render a failed write-side operation so the message says what failed, on
/// which path — as the *user spelled it* — and why.
///
/// The user's spelling matters: an error naming the canonicalised path (or,
/// on Windows, a `\\?\`-prefixed one) is about a different string than the
/// argument they typed, and they have to work out for themselves that the
/// two are the same place.
fn write_failure(op: &str, os_path: &Path, err: &VfsError) -> CliError {
    CliError::Msg(format!("cannot {op} {}: {err}", os_path.display()))
}

/// How much stdin is offered to the write handle at a time.
///
/// Bounded so that piping a file larger than memory works — the whole point
/// of the handle being streaming — and large enough that the per-chunk
/// overhead is irrelevant next to the copy itself.
const WRITE_CHUNK: usize = 64 * 1024;

/// Stream `input` into `path`, publishing atomically on success.
///
/// # `--fail-after-bytes`
///
/// Stops once `N` bytes have been accepted and returns without finishing, so
/// the handle is dropped and the write abandoned. It simulates **a process
/// that gave up partway**, which is exactly what the atomic-publish
/// invariant has to survive, and it is the only way to produce that state
/// from a shell: no script can make a real disk fail mid-write.
///
/// It does **not** simulate an I/O error from the medium — the bytes that
/// were offered really did land in the staging file. `FakeVfs`'s fault
/// scheduler covers that case, in-process, where it can be deterministic.
pub fn run_write(
    path: &Path,
    mut input: impl Read,
    #[cfg_attr(not(feature = "dev-fixtures"), allow(unused_variables))] fail_after_bytes: Option<
        u64,
    >,
) -> Result<(), CliError> {
    #[cfg(not(feature = "dev-fixtures"))]
    if fail_after_bytes.is_some() {
        return Err(CliError::Msg(
            "--fail-after-bytes requires the `dev-fixtures` feature".to_owned(),
        ));
    }

    let (provider, vpath) = resolve_write_target(path)?;
    let mut handle = provider
        .write(&vpath, WriteOptions::default())
        .map_err(|err| write_failure("write", path, &err))?;

    // Returning without `finish` anywhere below drops the handle, which
    // abandons the write: the destination keeps whatever it had, and no
    // staging file survives.
    #[cfg(feature = "dev-fixtures")]
    let abandoned = |written: u64, limit: u64| {
        CliError::Msg(format!(
            "abandoned the write to {} after {written} bytes (--fail-after-bytes {limit})",
            path.display()
        ))
    };
    #[cfg(feature = "dev-fixtures")]
    if fail_after_bytes == Some(0) {
        return Err(abandoned(0, 0));
    }

    let mut buf = vec![0u8; WRITE_CHUNK];
    // Counted only where something reads the count: without `dev-fixtures`
    // there is no `--fail-after-bytes` to compare it against, and a running
    // total nothing consults is exactly the kind of dead accounting the
    // `--no-default-features` clippy pass exists to catch.
    #[cfg(feature = "dev-fixtures")]
    let mut written: u64 = 0;
    loop {
        // The offer is trimmed to what is left of the budget, so the write is
        // abandoned after exactly `N` bytes rather than after whichever chunk
        // happens to cross `N`. Without this, `--fail-after-bytes 3` reads a
        // whole 64 KiB chunk first and reports abandoning after 65536 — a
        // flag whose name is not what it does.
        #[cfg(feature = "dev-fixtures")]
        let offer = match fail_after_bytes {
            Some(limit) => {
                let remaining = limit.saturating_sub(written);
                buf.len()
                    .min(usize::try_from(remaining).unwrap_or(usize::MAX))
            }
            None => buf.len(),
        };
        #[cfg(not(feature = "dev-fixtures"))]
        let offer = buf.len();

        let read = input.read(&mut buf[..offer])?;
        if read == 0 {
            break;
        }
        handle
            .write_all(&buf[..read])
            .map_err(|err| write_failure("write", path, &err))?;

        #[cfg(feature = "dev-fixtures")]
        {
            written += read as u64;
            if fail_after_bytes.is_some_and(|limit| written >= limit) {
                return Err(abandoned(written, fail_after_bytes.unwrap_or(written)));
            }
        }
    }

    handle
        .finish()
        .map_err(|err| write_failure("publish", path, &err))?;
    Ok(())
}

/// Read `path` in full and return its bytes.
pub fn run_read(path: &Path) -> Result<Vec<u8>, CliError> {
    let (provider, vpath) = resolve_write_target(path)?;
    let mut handle = provider
        .read(&vpath)
        .map_err(|err| write_failure("read", path, &err))?;
    handle
        .read_to_end()
        .map_err(|err| write_failure("read", path, &err))
}

/// Create one directory, on a queue that lives only for this command.
///
/// Kept exactly as it was (task 10.1's promise that discharging the layering
/// exception is invisible to a user) — [`run_mkdir_queued`] is the same
/// operation with 10.8's optional `--queue`/`--wait` attached.
pub fn run_mkdir(path: &Path) -> Result<(), CliError> {
    run_mkdir_queued(path, QueueOptions::default()).map(drop)
}

/// Create one empty file (`quickthorn-cli new-file`), waiting on an ephemeral queue.
///
/// Prefer [`run_new_file_queued`] when the caller needs the job id line or an
/// explicit queue location. See [`run_mkdir`] for why the one-argument shape
/// survives.
pub fn run_new_file(path: &Path) -> Result<(), CliError> {
    run_new_file_queued(path, QueueOptions::default()).map(drop)
}

/// Delete a path, in the requested mode, on a queue that lives only for this
/// command. See [`run_mkdir`] for why the one-argument shape survives —
/// `yes` (task 7.3) is a second addition on top of that, for the same
/// reason `recursive` already is one: this delete is permanent, so its
/// confirmation gate belongs at this call site, not folded into `queue`.
pub fn run_delete(path: &Path, recursive: bool, yes: bool) -> Result<(), CliError> {
    let read_only = quickthorn_api::ReadOnlyPolicy::Fail;
    run_delete_queued(path, recursive, yes, read_only, QueueOptions::default()).map(drop)
}

/// Move `from` to `to`, on a queue that lives only for this command. See
/// [`run_mkdir`] for why the three-argument shape survives.
pub fn run_rename(from: &Path, to: &Path, overwrite: bool) -> Result<(), CliError> {
    run_rename_queued(from, to, overwrite, QueueOptions::default()).map(drop)
}

/// Dispatch `ls` for the given provider (library entry for tests and main).
pub fn run_ls(
    provider: CliProvider,
    path: &Path,
    #[cfg_attr(not(feature = "dev-fixtures"), allow(unused_variables))] fixture: Option<&Path>,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    match provider {
        #[cfg(feature = "dev-fixtures")]
        CliProvider::Fake => {
            let fixture = fixture.ok_or_else(|| {
                CliError::Msg("`--provider fake` requires `--fixture <toml>`".into())
            })?;
            run_ls_fake(fixture, offset, len)
        }
        #[cfg(not(feature = "dev-fixtures"))]
        CliProvider::Fake => Err(CliError::Msg(
            "`--provider fake` requires the `dev-fixtures` feature".into(),
        )),
        CliProvider::Local => run_ls_local(path, offset, len),
    }
}

/// Resolve `os_path` to its full logical [`VPath`] — [`std::fs::canonicalize`]
/// first, then [`VPath::from_os_path`]. Shared by every real-local-disk
/// entry point in this module.
///
/// Uses [`std::fs::canonicalize`], not `std::path::absolute` (fix-round
/// brief finding 3): `std::path::absolute` is purely lexical — it does not
/// collapse `.`/`..` components — so `os_path` values like `..` survived it
/// unchanged and were then rejected by [`VPath::from_os_path`] (which
/// requires a normalized path, no `.`/`..` components), making `quickthorn-cli ls
/// ..`/`sort ..`/`watch ..` fail even though `.` and `./x` worked.
/// `canonicalize` touches the filesystem (`os_path` must exist) and also
/// resolves symlinks in the path — deliberate at this layer: a symlinked
/// directory argument resolves to its real target, which also matters for
/// `watch` (`crates/quickthorn-vfs/src/local.rs`'s `child_vpath` rejects watch
/// events whose parent isn't byte-identical to the resolved directory, so
/// e.g. macOS's `/var/folders` → `/private/var/folders` mount-point symlink
/// would otherwise degrade every watch event to a full `Rescan`). On
/// Windows, `canonicalize` returns a verbatim `\\?\C:\…` path, which
/// [`VPath::from_os_path`] already handles (its `VerbatimDisk` prefix maps
/// to the same drive-letter segment as a plain `C:\…` path). The panel's own
/// symlink presentation (as opposed to this layer's resolution target) is
/// Phase 2's concern, not this function's.
///
/// Known Windows limitation: `canonicalize` on a *mapped network drive* can
/// return a `\\?\UNC\server\share\…` path, which [`VPath::from_os_path`]
/// rejects (it has no UNC mapping yet) — so `quickthorn-cli ls Z:\foo` on a mapped
/// drive fails where the old lexical resolution happened to work. `subst`
/// drives are unaffected (they canonicalize to the real local path). UNC
/// support belongs with whatever Phase 2 item owns `from_os_path`'s UNC gap;
/// GitHub-hosted runners have no mapped drives, so CI cannot surface this.
fn canonicalize_to_vpath(os_path: &Path) -> Result<VPath, CliError> {
    // Name the offending path in the error: a typo'd argument is this CLI's
    // most common failure, and a bare `io::Error` ("No such file or
    // directory") carries no path at all.
    let canonical = std::fs::canonicalize(os_path)
        .map_err(|e| CliError::Path(format!("{}: {e}", os_path.display())))?;
    VPath::from_os_path(&canonical).map_err(|e| CliError::Path(e.to_string()))
}

/// `path` as the text a command argument carries, refused unless it is exact.
///
/// `VPath::display` replaces what is not valid Unicode, and the result can be
/// the name of a different file (F78).
fn exact_text(path: &VPath) -> Result<String, CliError> {
    let exact = |name: &VfsName| name.as_os_str().to_str().is_some();
    if path.segments().iter().all(exact) {
        Ok(path.display())
    } else {
        Err(not_unicode(&path.display()))
    }
}

/// [`exact_text`] for a plain OS name or path.
fn exact_os_text(text: &std::ffi::OsStr) -> Result<String, CliError> {
    text.to_str()
        .map(str::to_owned)
        .ok_or_else(|| not_unicode(&text.to_string_lossy()))
}

fn not_unicode(shown: &str) -> CliError {
    CliError::Path(format!(
        "{shown}: a name in this path is not valid Unicode, so this command could \
         pick a different file. Rename it first."
    ))
}

/// Resolve `os_path` to its [`VfsProvider`] and mount-relative [`VPath`] via
/// the platform [`MountTable`] — [`canonicalize_to_vpath`] plus
/// [`MountTable::resolve`]. The one remaining caller is `bench` (Task 6.4,
/// `#[cfg(feature = "dev-fixtures")]` — hence this function is too), which
/// measures the engine's raw enumerate/re-sort/filter cost against a bare
/// [`ListingSession`] on purpose (see this module's doc comment); every
/// other real-local-disk entry point goes through [`open_workspace_pair`]
/// instead, since `quickthorn_core::dispatch` addresses a directory by `TabId`,
/// not by a resolved provider.
#[cfg(feature = "dev-fixtures")]
fn resolve_local_path(
    os_path: &Path,
) -> Result<(Arc<dyn VfsProvider + Send + Sync>, VPath), CliError> {
    let vpath = canonicalize_to_vpath(os_path)?;
    let mount_table = MountTable::platform_local();
    mount_table
        .resolve(&vpath)
        .map_err(|e| CliError::Path(e.to_string()))
}

/// Open a real, watch-driven [`Workspace`] with both panes' initial tab at
/// `os_path`, plus a freshly built [`Registry<Workspace>`] — the shared
/// construction every `quickthorn_core::dispatch`-backed subcommand in this module
/// starts from.
///
/// Both panes open at the SAME path: [`Workspace`] has no single-pane
/// constructor (`docs/ARCHITECTURE.md`'s workspace-session spec fixes
/// "exactly two columns" as an invariant), and every entry point that calls
/// this only ever addresses the LEFT pane's tab — see [`open_workspace_at`].
/// This is a real, honest limitation of driving a single-directory command
/// through `Workspace`, not a stub: the right pane's tab is a second,
/// genuinely live session (its own enumeration, its own watcher) that
/// happens to go unaddressed — see [`active_tab_id`]'s doc comment for the
/// concrete cost this has for `watch`.
/// Bundles the two dispatch-context values every `handle_command`/
/// `handle_query` call in this module needs alongside a `&(mut) Workspace`
/// (or, for the two workspace-optional queries, alongside nothing at all):
/// the command registry and the active keymap. One struct instead of two
/// separate parameters threaded through every helper below, and the one
/// place `Query::Commands`/`Query::ResolveChord` — which need neither a
/// workspace nor an OS path — build what they need without opening one.
struct DispatchContext {
    registry: Registry<Workspace>,
    keymap: Keymap,
}

/// Standalone administration loads favorites once and borrows the actual result.
/// It needs configuration stores, never a provider or a temporary Workspace.
struct StandaloneBindings {
    settings: quickthorn_core::SettingsStore,
    user: quickthorn_core::UserKeymapStore,
    favorites: Result<quickthorn_core::FavoriteSnapshot, quickthorn_core::FavoriteError>,
    dispatch: DispatchContext,
}

impl StandaloneBindings {
    fn new(
        settings_store: Option<PathBuf>,
        keymap_store: Option<PathBuf>,
        hotlist_store: Option<PathBuf>,
        terminal: bool,
    ) -> Result<Self, CliError> {
        let settings = settings_store_from_flag(settings_store)?;
        let user = user_keymap_store_from_flag(keymap_store)?;
        let dispatch =
            DispatchContext::with_stores_variant(Some(&settings), Some(&user), terminal)?;
        let favorites = match hotlist_store {
            Some(path) => Ok(HotlistStore::at(path)),
            None => HotlistStore::open_default(),
        }
        .and_then(|store| store.load());
        Ok(Self {
            settings,
            user,
            favorites,
            dispatch,
        })
    }

    fn sources(&self) -> quickthorn_core::KeymapSources<'_> {
        quickthorn_core::KeymapSources {
            settings: Some(&self.settings),
            user: Some(&self.user),
        }
    }
}

fn parse_binding_args(args: Option<&str>) -> Result<serde_json::Value, CliError> {
    args.map(serde_json::from_str)
        .transpose()
        .map(|args| args.unwrap_or(serde_json::Value::Null))
        .map_err(|error| CliError::Msg(format!("invalid binding args JSON: {error}")))
}

impl DispatchContext {
    /// A fresh registry ([`build_registry`]) and a keymap composed from the
    /// PLATFORM DEFAULT `settings.toml`/`keymap.toml`.
    ///
    /// For the subcommands that carry no store flags. Anything that has
    /// resolved a store — from `--settings-store`, `--keymap-store` — must
    /// use [`Self::with_stores`] and pass it: composing from the platform
    /// default while the rest of the command reads an overridden file is
    /// what made a persisted `keymap.preset` silently not apply.
    fn new() -> Result<Self, CliError> {
        Self::with_stores(None, None)
    }

    /// A fresh registry plus a keymap composed from the stores the CALLER
    /// resolved.
    ///
    /// A `settings.toml` or `keymap.toml` that cannot be read is reported on
    /// stderr and the layer is skipped — it does not fail the subcommand.
    /// Every subcommand reaches the workspace through this constructor, so
    /// failing here would mean a broken config file takes down the whole
    /// CLI, including the future `keymap reset` that exists to repair it.
    fn with_stores(
        settings: Option<&quickthorn_core::SettingsStore>,
        user: Option<&quickthorn_core::UserKeymapStore>,
    ) -> Result<Self, CliError> {
        Self::with_stores_variant(settings, user, false)
    }

    fn with_stores_variant(
        settings: Option<&quickthorn_core::SettingsStore>,
        user: Option<&quickthorn_core::UserKeymapStore>,
        terminal: bool,
    ) -> Result<Self, CliError> {
        let sources = quickthorn_core::KeymapSources { settings, user };
        let composed = if terminal {
            quickthorn_core::default_keymap_with_terminal_and_user_overrides(sources)?
        } else {
            default_keymap_with_user_overrides(sources)?
        };
        for reason in &composed.errors {
            eprintln!("quickthorn-cli: keymap: {reason}");
        }
        Ok(Self {
            registry: build_registry()?,
            keymap: composed.keymap,
        })
    }
}

fn open_workspace_pair(os_path: &Path) -> Result<(Workspace, DispatchContext), CliError> {
    open_workspace_pair_with_drives(os_path, DriveCache::native(), None)
}

/// Resolve once at startup so the global map and cached picker metadata use
/// the same user store. Failed default-path resolution keeps composition's
/// existing recoverable fallback and diagnostics rather than bricking startup.
fn workspace_dispatch_context(
    workspace: &mut Workspace,
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<DispatchContext, CliError> {
    let user = quickthorn_core::UserKeymapStore::open_default().ok();
    let context = DispatchContext::with_stores(settings, user.as_ref())?;
    if let Some(user) = user {
        workspace.set_user_keymap_store(user);
    }
    Ok(context)
}

fn open_workspace_pair_with_drives(
    os_path: &Path,
    drives: DriveCache,
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<(Workspace, DispatchContext), CliError> {
    let vpath = canonicalize_to_vpath(os_path)?;
    let mounts = MountTable::platform_local();
    // Attach BEFORE the initial two tabs are built, not after (phase-7 task
    // 6.3): `settings` was already resolved by the caller for keymap
    // composition below, and threading the SAME store into construction is
    // what lets the two panes open at startup honour a configured
    // `show_hidden`/`sort_key` default — attaching post-construction (what
    // this used to do) meant only tabs opened afterward (`tab.new`) ever
    // saw it.
    let mut ws = Workspace::new_with_drives_and_settings(
        mounts,
        vpath.clone(),
        vpath,
        drives,
        settings.cloned(),
    )?;
    ws.set_name_index(quickthorn_platform::name_index::NativeNameIndex::shared());
    let ctx = workspace_dispatch_context(&mut ws, settings)?;
    Ok((ws, ctx))
}

/// Build the safe local workspace, attach connection and credential stores,
/// reconnect enabled remotes, and only then restore saved tabs.
fn open_workspace_from_session(
    os_path: &Path,
    drives: DriveCache,
    store: Option<quickthorn_core::SessionStore>,
    settings: Option<&quickthorn_core::SettingsStore>,
    sftp: &SftpConnectDefaults,
    connections: &WorkspaceConnectionsOptions,
    fixtures: &WorkspaceFixtures,
) -> Result<
    (
        Workspace,
        DispatchContext,
        quickthorn_core::WorkspaceRestoreReport,
    ),
    CliError,
> {
    let safe_root = canonicalize_to_vpath(os_path)?;
    let (mut ws, ctx) = open_workspace_pair_with_drives(os_path, drives, settings)?;
    apply_workspace_connections(&mut ws, sftp, connections, fixtures)?;
    let reconnect_options =
        (!connections.no_auto_reconnect).then(|| auto_reconnect_opts_from_sftp(sftp));
    let Some(store) = store else {
        if let Some(options) = &reconnect_options {
            ws.begin_auto_reconnect(options);
        }
        let report = quickthorn_core::WorkspaceRestoreReport {
            auto_reconnect: ws.poll_auto_reconnect(),
            tab_failures: Vec::new(),
        };
        return Ok((ws, ctx, report));
    };
    let report = ws.restore_session_with_auto_reconnect(
        store,
        safe_root.clone(),
        reconnect_options.as_ref(),
    )?;
    if let Some(reason) = ws.session_load_error() {
        eprintln!("session restore: {reason}");
    }
    // Commands act on what the panes show, so say when that is not `--root`.
    for (side, name) in [(PaneSide::Left, "left"), (PaneSide::Right, "right")] {
        if let Ok(file) = ws.column(side).active().file() {
            if !file.path().segments().starts_with(safe_root.segments()) {
                eprintln!(
                    "session restore: the saved session was reopened, so the {name} pane \
                     shows {} and not --root",
                    file.path().display()
                );
            }
        }
    }
    Ok((ws, ctx, report))
}

/// FakeVfs tree with one hung subdirectory (`dev-fixtures` product loop).
///
/// `list` on `/<hang_name>` blocks until the process exits (never released),
/// so navigating into it trips the session first-batch deadline under
/// [`quickthorn_core::SystemClock`] without a real NFS/FUSE mount. Parent `/`
/// lists normally. Workspace `open_session`'s metadata probe still runs —
/// FakeVfs `metadata` is not hung, except on `/<hang_name>/held`, which holds
/// an open before it has a session.
// The early `return` is only the last statement when dev-fixtures is off.
#[cfg_attr(not(feature = "dev-fixtures"), allow(clippy::needless_return))]
fn open_workspace_pair_with_hang_list(
    hang_name: &str,
    drives: DriveCache,
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<(Workspace, DispatchContext), CliError> {
    #[cfg(not(feature = "dev-fixtures"))]
    {
        let _ = (hang_name, drives, settings);
        return Err(CliError::Msg(
            "--hang-list requires the `dev-fixtures` feature".to_owned(),
        ));
    }
    #[cfg(feature = "dev-fixtures")]
    {
        use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};

        if hang_name.is_empty()
            || hang_name.contains('/')
            || hang_name.contains('\\')
            || hang_name.contains('\0')
        {
            return Err(CliError::Msg(format!(
                "--hang-list expects a single directory name, got `{hang_name}`"
            )));
        }

        let hung_path = format!("/{hang_name}");
        let hang_vp = VPath::parse(&hung_path).map_err(|e| {
            CliError::Msg(format!(
                "--hang-list `{hang_name}` is not a valid VPath segment: {e}"
            ))
        })?;

        let vfs = FakeVfs::builder()
            .dir("/")
            .dir(&hung_path)
            .dir(&format!("{hung_path}/held"))
            .file("/sibling.txt", 1)
            .build();
        // Gate stays closed for the process lifetime — FaultRule holds its own
        // HangGate clone inside the schedule.
        let (rule, _gate) = FaultRule::hang(OpKind::List);
        vfs.schedule(rule.on_path(&hang_vp));
        // Opening a folder reads its metadata before it lists anything.
        let held =
            VPath::parse(&format!("{hung_path}/held")).map_err(|e| CliError::Msg(e.to_string()))?;
        let (rule, _gate) = FaultRule::hang(OpKind::Metadata);
        vfs.schedule(rule.on_path(&held));

        let mut mounts = MountTable::new();
        mounts.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
        let root = VPath::parse("/").map_err(|e| CliError::Msg(e.to_string()))?;
        let mut ws = Workspace::new_with_drives_and_settings(
            mounts,
            root.clone(),
            root,
            drives,
            settings.cloned(),
        )?;
        let ctx = workspace_dispatch_context(&mut ws, settings)?;
        Ok((ws, ctx))
    }
}

/// Fixed [`DriveProbe`] loaded from a JSON fixture — see [`load_drives_fixture`].
struct FixtureDriveProbe {
    snapshot: DriveSnapshot,
}

impl DriveProbe for FixtureDriveProbe {
    fn probe(&self) -> DriveSnapshot {
        self.snapshot.clone()
    }
}

/// Load a JSON drives fixture into a [`DriveCache`].
///
/// Expected shape: a JSON array of objects with `root` (string path),
/// `label` (string), `kind` (`system` | `local` | `network`), optional
/// `media` (`fixed` | `removable` | `unknown`, default `unknown`), optional typed
/// `access` (`reachable` | `unavailable` | `unknown`, default `unknown`), and
/// optional unsigned `total_bytes` / `available_bytes`, and optional
/// `smb_identity: { "host": "nas.local", "share": "Public" }`. `unavailable`
/// requires `access_error`; `unknown` may include one to represent an
/// inconclusive inspection. Used by `quickthorn-cli workspace --drives-fixture`
/// so product-loop / CI never needs a real NAS mount.
/// SMB service backed by a fixture map, for the headless product loop.
///
/// Deterministic rather than scripted one-shot answers: a product test browses
/// the same host more than once, and a queue that empties would turn the second
/// browse into a failure that has nothing to do with the behaviour under test.
/// An unknown host still fails closed, exactly as the real service does when a
/// server cannot be reached.
struct FixtureSmbNetwork {
    /// Canonical host → the shares that host advertises.
    hosts: std::collections::BTreeMap<String, Vec<String>>,
}

impl quickthorn_platform::smb_network::SmbNetwork for FixtureSmbNetwork {
    fn capabilities(&self) -> quickthorn_platform::smb_network::SmbCapabilities {
        quickthorn_platform::smb_network::SmbCapabilities {
            browse: true,
            disconnect: false,
            reason: Some("fixture SMB service does not unmount".to_owned()),
        }
    }

    fn browse(
        &self,
        host: &str,
        _request: &quickthorn_platform::smb_network::SmbRequest,
    ) -> Result<
        quickthorn_platform::smb_network::SmbBrowseResult,
        quickthorn_platform::smb_network::SmbNetworkError,
    > {
        let key = host.trim_end_matches('.').to_ascii_lowercase();
        let shares = self
            .hosts
            .get(&key)
            .ok_or(quickthorn_platform::smb_network::SmbNetworkError::Failed)?;
        Ok(quickthorn_platform::smb_network::SmbBrowseResult {
            shares: shares
                .iter()
                .filter_map(|share| quickthorn_platform::drives::SmbIdentity::new(host, share))
                .collect(),
            truncated: false,
        })
    }

    fn disconnect(
        &self,
        _target: &quickthorn_platform::smb_network::SmbMountTarget,
        _request: &quickthorn_platform::smb_network::SmbRequest,
    ) -> Result<(), quickthorn_platform::smb_network::SmbNetworkError> {
        Err(
            quickthorn_platform::smb_network::SmbNetworkError::Unsupported {
                reason: "fixture SMB service does not unmount".to_owned(),
            },
        )
    }
}

/// Load `{ "host": ["Share", …] }` into a [`FixtureSmbNetwork`].
fn load_smb_fixture(path: &Path) -> Result<FixtureSmbNetwork, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| CliError::Msg(format!("cannot read SMB fixture {}: {e}", path.display())))?;
    let raw: std::collections::BTreeMap<String, Vec<String>> = serde_json::from_str(&text)
        .map_err(|e| {
            CliError::Msg(format!(
                "invalid SMB fixture {} (expected {{\"host\": [\"Share\", …]}}): {e}",
                path.display()
            ))
        })?;
    Ok(FixtureSmbNetwork {
        hosts: raw
            .into_iter()
            .map(|(host, shares)| (host.trim_end_matches('.').to_ascii_lowercase(), shares))
            .collect(),
    })
}

fn load_drives_fixture(path: &Path) -> Result<DriveCache, CliError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        CliError::Msg(format!(
            "cannot read drives fixture {}: {e}",
            path.display()
        ))
    })?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        CliError::Msg(format!(
            "invalid drives fixture JSON {}: {e}",
            path.display()
        ))
    })?;
    let arr = value.as_array().ok_or_else(|| {
        CliError::Msg(format!(
            "drives fixture {}: expected a JSON array",
            path.display()
        ))
    })?;
    let mut entries = Vec::with_capacity(arr.len());
    let mut errors = Vec::new();
    for (i, item) in arr.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| {
            CliError::Msg(format!(
                "drives fixture {}: entry {i} must be an object",
                path.display()
            ))
        })?;
        let root = obj.get("root").and_then(|v| v.as_str()).ok_or_else(|| {
            CliError::Msg(format!(
                "drives fixture {}: entry {i} missing string `root`",
                path.display()
            ))
        })?;
        let label = obj.get("label").and_then(|v| v.as_str()).ok_or_else(|| {
            CliError::Msg(format!(
                "drives fixture {}: entry {i} missing string `label`",
                path.display()
            ))
        })?;
        let kind_str = obj.get("kind").and_then(|v| v.as_str()).ok_or_else(|| {
            CliError::Msg(format!(
                "drives fixture {}: entry {i} missing string `kind`",
                path.display()
            ))
        })?;
        let kind = match kind_str {
            "system" => VolumeKind::System,
            "local" => VolumeKind::Local,
            "network" => VolumeKind::Network,
            other => {
                return Err(CliError::Msg(format!(
                    "drives fixture {}: entry {i} unknown kind `{other}` \
                     (expected system|local|network)",
                    path.display()
                )));
            }
        };
        let access_str = match obj.get("access") {
            Some(value) => value.as_str().ok_or_else(|| {
                CliError::Msg(format!(
                    "drives fixture {}: entry {i} `access` must be a string",
                    path.display()
                ))
            })?,
            None => "unknown",
        };
        let access = match access_str {
            "reachable" => DriveAccess::Reachable,
            "unavailable" => DriveAccess::Unavailable,
            "unknown" => DriveAccess::Unknown,
            other => {
                return Err(CliError::Msg(format!(
                    "drives fixture {}: entry {i} unknown access `{other}` \
                     (expected reachable|unavailable|unknown)",
                    path.display()
                )));
            }
        };
        let access_error = match obj.get("access_error") {
            Some(value) => Some(value.as_str().ok_or_else(|| {
                CliError::Msg(format!(
                    "drives fixture {}: entry {i} `access_error` must be a string",
                    path.display()
                ))
            })?),
            None => None,
        };
        match (access, access_error) {
            (DriveAccess::Reachable, Some(_)) => {
                return Err(CliError::Msg(format!(
                    "drives fixture {}: entry {i} reachable access cannot have `access_error`",
                    path.display()
                )));
            }
            (DriveAccess::Unavailable, Some(reason)) => {
                errors.push(quickthorn_platform::PlatformError::DriveUnavailable {
                    root: root.to_owned(),
                    reason: reason.to_owned(),
                });
            }
            (DriveAccess::Unavailable, None) => {
                return Err(CliError::Msg(format!(
                    "drives fixture {}: entry {i} unavailable access requires string `access_error`",
                    path.display()
                )));
            }
            (DriveAccess::Unknown, Some(reason)) => {
                errors.push(
                    quickthorn_platform::PlatformError::DriveInspectionInconclusive {
                        root: root.to_owned(),
                        reason: reason.to_owned(),
                    },
                );
            }
            (DriveAccess::Unknown | DriveAccess::Reachable, None) => {}
        }
        if access == DriveAccess::Unavailable
            && (obj.contains_key("total_bytes") || obj.contains_key("available_bytes"))
        {
            return Err(CliError::Msg(format!(
                "drives fixture {}: entry {i} unavailable access cannot include capacity fields",
                path.display()
            )));
        }
        let total_bytes = fixture_optional_u64(obj, "total_bytes", path, i)?;
        let available_bytes = fixture_optional_u64(obj, "available_bytes", path, i)?;
        if total_bytes.is_some() != available_bytes.is_some() {
            return Err(CliError::Msg(format!(
                "drives fixture {}: entry {i} `total_bytes` and `available_bytes` must both be present or both be omitted",
                path.display()
            )));
        }
        let smb_identity = obj
            .get("smb_identity")
            .filter(|value| !value.is_null())
            .map(|value| {
                let raw: quickthorn_platform::drives::SmbIdentity =
                    serde_json::from_value(value.clone()).map_err(|_| {
                        CliError::Msg(format!(
                            "drives fixture {}: entry {i} invalid smb_identity",
                            path.display()
                        ))
                    })?;
                quickthorn_platform::drives::SmbIdentity::new(&raw.host, &raw.share).ok_or_else(
                    || {
                        CliError::Msg(format!(
                            "drives fixture {}: entry {i} invalid SMB endpoint",
                            path.display()
                        ))
                    },
                )
            })
            .transpose()?;
        let media = match obj.get("media") {
            None => quickthorn_platform::drives::MediaKind::Unknown,
            Some(value) => {
                let raw = value.as_str().ok_or_else(|| {
                    CliError::Msg(format!(
                        "drives fixture {}: entry {i} `media` must be a string",
                        path.display()
                    ))
                })?;
                quickthorn_platform::drives::MediaKind::parse(raw).ok_or_else(|| {
                    CliError::Msg(format!(
                        "drives fixture {}: entry {i} unknown media `{raw}` \
                         (expected fixed|removable|unknown)",
                        path.display()
                    ))
                })?
            }
        };
        entries.push(DriveEntry {
            root: PathBuf::from(root),
            label: label.to_owned(),
            kind,
            media,
            access,
            total_bytes,
            available_bytes,
            smb_identity,
        });
    }
    Ok(DriveCache::new(Box::new(FixtureDriveProbe {
        snapshot: DriveSnapshot { entries, errors },
    })))
}

fn fixture_optional_u64(
    obj: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    path: &Path,
    entry_index: usize,
) -> Result<Option<u64>, CliError> {
    let Some(value) = obj.get(field) else {
        return Ok(None);
    };
    value.as_u64().map(Some).ok_or_else(|| {
        CliError::Msg(format!(
            "drives fixture {}: entry {entry_index} `{field}` must be an unsigned 64-bit integer",
            path.display()
        ))
    })
}

/// File names inside a `--opener-fixture <DIR>` directory.
///
/// `invoked` holds the most recent mount argv (one element per line);
/// `invoked-log` is that same argv as one JSON array per line, appended once
/// per call, so a loop can also read back *how many* mounts were attempted.
const OPENER_INVOKED_FILE: &str = "invoked";
const OPENER_INVOKED_LOG_FILE: &str = "invoked-log";
const OPENER_RELEASE_FILE: &str = "release";

/// Non-secret presence file inside a `--credential-fixture <DIR>` directory.
const CREDENTIAL_FIXTURE_FILE: &str = "credentials.json";

/// A scripted [`SystemOpener`] seam for product loops that need the OS mount
/// to land *on demand* rather than immediately (`workspace-network-connections`
/// task 4.3, "late mount after cancel").
///
/// `invoke_wait` records the argv it was handed in `<DIR>/invoked` — the
/// observable "the mount was really attempted, for exactly this share" signal a
/// caller polls — then, when `<DIR>/release` is absent, blocks until that file
/// appears (bounded by the caller's own budget). The directory is created by
/// [`load_scripted_opener`]. Path and URL opens are out of scope for these
/// loops and are reported as not configured rather than silently succeeding.
struct ScriptedOpener {
    dir: PathBuf,
}

impl ScriptedOpener {
    fn invoked_path(&self) -> PathBuf {
        self.dir.join(OPENER_INVOKED_FILE)
    }

    fn invoked_log_path(&self) -> PathBuf {
        self.dir.join(OPENER_INVOKED_LOG_FILE)
    }

    fn release_path(&self) -> PathBuf {
        self.dir.join(OPENER_RELEASE_FILE)
    }
}

impl SystemOpener for ScriptedOpener {
    fn open(&self, _path: &Path) -> std::result::Result<(), OpenerError> {
        Err(OpenerError::NotConfigured {
            hint: "the scripted opener fixture performs SMB mounts only".to_owned(),
        })
    }

    fn open_url(&self, url: &str) -> std::result::Result<(), OpenerError> {
        Err(OpenerError::UrlNotConfigured {
            url: url.to_owned(),
            hint: "the scripted opener fixture performs SMB mounts only".to_owned(),
        })
    }

    fn invoke_wait(
        &self,
        argv: &[String],
        budget: Duration,
    ) -> std::result::Result<(), OpenerError> {
        let record = |path: PathBuf, line: String, append: bool| -> std::io::Result<()> {
            let mut options = std::fs::OpenOptions::new();
            options.create(true).write(true);
            if append {
                options.append(true);
            } else {
                options.truncate(true);
            }
            use std::io::Write as _;
            options.open(path)?.write_all(line.as_bytes())
        };
        let failure = |error: std::io::Error| OpenerError::UrlFailed {
            opener: "scripted-opener-fixture".to_owned(),
            url: argv.last().cloned().unwrap_or_default(),
            reason: format!("cannot record the mount invocation: {error}"),
        };
        let encoded = serde_json::to_string(argv).map_err(|error| OpenerError::UrlFailed {
            opener: "scripted-opener-fixture".to_owned(),
            url: argv.last().cloned().unwrap_or_default(),
            reason: format!("cannot encode the mount invocation: {error}"),
        })?;
        record(self.invoked_path(), argv.join("\n"), false).map_err(failure)?;
        record(self.invoked_log_path(), format!("{encoded}\n"), true).map_err(failure)?;
        let deadline = std::time::Instant::now() + budget;
        while !self.release_path().exists() {
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

/// Build a [`ScriptedOpener`] rooted at `dir`, creating the directory.
///
/// The release file is deliberately absent: an invoke parks until the caller
/// creates it, so a loop can cancel the intent while the mount is genuinely
/// still in flight.
fn load_scripted_opener(dir: &Path) -> Result<Arc<dyn SystemOpener>, CliError> {
    std::fs::create_dir_all(dir).map_err(|e| {
        CliError::Msg(format!(
            "cannot create opener fixture {}: {e}",
            dir.display()
        ))
    })?;
    let _ = std::fs::remove_file(dir.join(OPENER_INVOKED_FILE));
    let _ = std::fs::remove_file(dir.join(OPENER_INVOKED_LOG_FILE));
    let _ = std::fs::remove_file(dir.join(OPENER_RELEASE_FILE));
    Ok(Arc::new(ScriptedOpener {
        dir: dir.to_path_buf(),
    }) as Arc<dyn SystemOpener>)
}

/// A file-backed fake credential store — the observable keychain seam for
/// `workspace-network-connections` task 4.3.
///
/// The file is a pretty JSON object
/// (`{ "<service>": ["<account>", …] }`) naming every credential the workspace
/// believes it holds. **No secret is ever written to it**: it exists so a
/// product loop can assert the *keychain half* of an attempt (a consenting
/// store wrote the account; a non-consenting one left it absent) without an OS
/// keychain or a second process boundary.
///
/// A `path` naming an existing directory is the injected-failure shape: both
/// reads and writes report a typed backend refusal, exactly like a locked OS
/// keychain, so "successful sign-in, failed remember-password" is drivable.
/// In that mode `-` is a value that cannot be any real secret, so the reason
/// can never echo one.
struct FixtureCredentialStore {
    path: PathBuf,
}

impl FixtureCredentialStore {
    fn read_pairs(
        &self,
    ) -> std::result::Result<std::collections::BTreeMap<String, Vec<String>>, CredentialError> {
        let text = match std::fs::read_to_string(&self.path) {
            // A fixture directory with no file yet is an empty store, not a
            // failure: the first run of a consent loop starts from nothing.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(std::collections::BTreeMap::new())
            }
            Err(error) => return Err(self.backend(&error)),
            Ok(text) => text,
        };
        serde_json::from_str(&text).map_err(|error| CredentialError::Backend {
            service: SFTP_SERVICE.to_owned(),
            account: "-".to_owned(),
            reason: format!(
                "cannot parse credential fixture {}: {error}",
                self.path.display()
            ),
        })
    }

    fn write_pairs(
        &self,
        pairs: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> std::result::Result<(), CredentialError> {
        let body = serde_json::to_vec_pretty(pairs).map_err(|error| CredentialError::Backend {
            service: SFTP_SERVICE.to_owned(),
            account: "-".to_owned(),
            reason: error.to_string(),
        })?;
        std::fs::write(&self.path, body).map_err(|error| self.backend(&error))
    }

    fn backend(&self, error: &std::io::Error) -> CredentialError {
        CredentialError::Backend {
            service: SFTP_SERVICE.to_owned(),
            account: "-".to_owned(),
            reason: format!("{}: {error}", self.path.display()),
        }
    }
}

impl CredentialStore for FixtureCredentialStore {
    fn get(&self, service: &str, account: &str) -> std::result::Result<String, CredentialError> {
        let pairs = self.read_pairs()?;
        let present = pairs
            .get(service)
            .is_some_and(|accounts| accounts.iter().any(|held| held == account));
        if present {
            // The fixture is non-secret by construction; a value that cannot be
            // a real password keeps retrieval paths working without ever
            // carrying one.
            Ok("fixture-presence-only".to_owned())
        } else {
            Err(CredentialError::NotFound {
                service: service.to_owned(),
                account: account.to_owned(),
            })
        }
    }

    fn set(
        &self,
        service: &str,
        account: &str,
        _secret: &str,
    ) -> std::result::Result<(), CredentialError> {
        let mut pairs = self.read_pairs()?;
        let accounts = pairs.entry(service.to_owned()).or_default();
        if !accounts.iter().any(|held| held == account) {
            accounts.push(account.to_owned());
        }
        self.write_pairs(&pairs)
    }

    fn delete(&self, service: &str, account: &str) -> std::result::Result<(), CredentialError> {
        let mut pairs = self.read_pairs()?;
        let removed = pairs.get_mut(service).is_some_and(|accounts| {
            let before = accounts.len();
            accounts.retain(|held| held != account);
            accounts.len() != before
        });
        if removed {
            self.write_pairs(&pairs)
        } else {
            Err(CredentialError::NotFound {
                service: service.to_owned(),
                account: account.to_owned(),
            })
        }
    }

    fn has(&self, service: &str, account: &str) -> std::result::Result<bool, CredentialError> {
        let pairs = self.read_pairs()?;
        Ok(pairs
            .get(service)
            .is_some_and(|accounts| accounts.iter().any(|held| held == account)))
    }
}

/// Every currently open tab's window, addressed by [`TabId`] via
/// `Query::ListWindow` (`offset: 0, len: 0` — the same short-circuit
/// [`crate::dispatch::tab_snapshot`](quickthorn_core) uses internally to get a
/// cheap `total` without materializing rows), across BOTH pane columns via
/// `Query::Workspace` — the shared read [`wait_workspace_ready`] polls.
fn all_tab_windows(
    ws: &mut Workspace,
    ctx: &DispatchContext,
) -> Result<Vec<WindowResult>, CliError> {
    let snapshot = match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::Workspace(snapshot) => snapshot,
        other => unreachable!(
            "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
        ),
    };
    let mut windows = Vec::new();
    for tab_snapshot in snapshot.left.tabs.iter().chain(snapshot.right.tabs.iter()) {
        if !matches!(
            tab_snapshot.route,
            quickthorn_api::PaneRoute::File { .. } | quickthorn_api::PaneRoute::GitRevision { .. }
        ) {
            continue;
        }
        match handle_query(
            Some(ws),
            &ctx.registry,
            &ctx.keymap,
            Query::ListWindow {
                tab: tab_snapshot.tab,
                offset: 0,
                len: 0,
            },
        ) {
            Ok(QueryResult::Window(window)) => windows.push(window),
            Ok(other) => unreachable!(
                "Query::ListWindow always answers with QueryResult::Window, got {other:?}"
            ),
            // This exact query is what runs `settle_failed_remote_listing`/
            // `settle_lost_provider_tab` (`quickthorn_core::workspace::find`): a
            // tab that was a live file route in the snapshot taken above can
            // settle into Unavailable right here, inside this same read. That
            // is an ordinary recovery transition — remote-recovery spec,
            // "Connection drops after listing": the pane labels itself
            // unavailable while the application keeps running — never a
            // reason to end the whole CLI session on a tab the script may
            // not have even asked about. It is also no longer a file tab
            // this wait should block on, so it is dropped from the result
            // rather than counted as incomplete. Every other error still
            // propagates exactly as before.
            Err(ApiError {
                kind: ApiErrorKind::UnavailableRoute { .. },
                ..
            }) => {}
            Err(e) => return Err(CliError::Msg(describe_api_error(&e))),
        }
    }
    Ok(windows)
}

/// Poll every currently open tab (both columns) until [`WindowResult::complete`]
/// is `true` for all of them, or [`SESSION_COMPLETE_TIMEOUT`] elapses.
///
/// Task 8 follow-up: this used to reach directly into
/// `Workspace`/`PaneColumn`/`Tab`/`ListingSession::is_complete` because
/// `WindowResult` carried no completion flag at all — a real hazard for any
/// OTHER (non-CLI, remote) frontend, since `ListingSession` is an in-process
/// handle a socket-based consumer has no way to reach (ADR-0004). Now that
/// `WindowResult::complete` exists on the wire, this polls it through
/// [`all_tab_windows`] — `handle_query` and nothing else, same as every
/// other read in this module.
fn wait_workspace_ready(ws: &mut Workspace, ctx: &DispatchContext) -> Result<(), CliError> {
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    let mut subscription: Option<quickthorn_core::EventSubscription> = None;
    loop {
        if all_tab_windows(ws, ctx)?.iter().all(|w| w.complete) && !ws.has_pending_rescans() {
            ws.reconcile_completed_operations();
            if !ws.has_pending_rescans() {
                return Ok(());
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for the workspace's listings to complete"
            )));
        }
        // Subscribe lazily so already-settled workspaces avoid channel setup,
        // then wake immediately on `ListingUpdated` instead of sleeping on
        // Windows' 15.6 ms timer tick.
        let sub = match subscription.as_ref() {
            Some(sub) => sub,
            None => {
                let s = ws.subscribe();
                subscription = Some(s);
                // Re-check once after subscribing so a completion emitted
                // between the initial poll and `subscribe()` cannot be missed.
                continue;
            }
        };
        let wait = remaining.min(Duration::from_millis(10));
        let _ = sub.recv_timeout(wait);
        let _ = sub.drain();
    }
}

/// Look up `pane`'s currently active tab id through `Query::Workspace` — the
/// one piece of workspace state every subsequent `Query::ListWindow`/
/// `Command::Execute` call in this module needs, resolved the same way a
/// real frontend would resolve it (never `ws.column(pane).active().id()`
/// directly).
///
/// `watch` is the one caller that pays a real cost for this design: it only
/// ever wants the LEFT pane's tab, but `open_workspace_pair` had to open a
/// RIGHT pane too (see that function's doc comment), so a second,
/// unaddressed watcher runs for the process's whole lifetime, watching the
/// exact same directory, purely to satisfy `Workspace`'s two-column
/// invariant — a finding about the boundary, not a bug: there is no
/// single-pane `Workspace` constructor to ask for instead.
fn active_tab_id(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<TabId, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match result {
        QueryResult::Workspace(snapshot) => Ok(match pane {
            PaneSide::Left => snapshot.left.active_tab,
            PaneSide::Right => snapshot.right.active_tab,
        }),
        other => unreachable!(
            "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
        ),
    }
}

/// Whether the pane's active tab would offer Restore previous selection —
/// `TabSnapshot::restore_previous_available`, read through the same
/// `Query::Workspace` [`active_tab_id`] uses.
fn restore_previous_available(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<bool, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::Workspace(snapshot) => snapshot,
        other => unreachable!(
            "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
        ),
    };
    let column = match pane {
        PaneSide::Left => snapshot.left,
        PaneSide::Right => snapshot.right,
    };
    Ok(column
        .tabs
        .iter()
        .find(|found| found.tab == column.active_tab)
        .is_some_and(|found| found.restore_previous_available))
}

/// [`open_workspace_pair`] plus a bounded wait for both initial tabs to
/// finish enumerating plus the left pane's resolved [`TabId`] — what every
/// one-shot `ls`/`sort`/`filter` entry point needs before it can print a
/// deterministic window.
fn open_workspace_at(os_path: &Path) -> Result<(Workspace, DispatchContext, TabId), CliError> {
    open_workspace_at_with_settings(os_path, None)
}

/// [`open_workspace_at`] with a settings store attached (and so the preset
/// store beside it).
/// Zero-I/O empty directory provider used for unused panes in single-directory
/// CLI invocations (`ls`, `sort`, `filter`, `find`), avoiding redundant
/// 100k-entry enumerations on panes the command never queries.
struct IdleEmptyProvider;

impl quickthorn_vfs::VfsProvider for IdleEmptyProvider {
    fn kind(&self) -> quickthorn_vfs::ProviderKind {
        quickthorn_vfs::ProviderKind::Virtual
    }

    fn capabilities(&self) -> quickthorn_vfs::Capabilities {
        quickthorn_vfs::Capabilities {
            list: true,
            metadata: true,
            ..quickthorn_vfs::Capabilities::default()
        }
    }

    fn list(
        &self,
        _path: &VPath,
        _opts: quickthorn_vfs::ListOptions,
    ) -> quickthorn_vfs::Result<quickthorn_vfs::ListingStream> {
        Ok(quickthorn_vfs::ListingStream::from_entries(Vec::new()))
    }

    fn metadata(&self, _path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::Metadata> {
        Ok(quickthorn_vfs::Metadata {
            attributes: Default::default(),
            object_identity: None,
            file_type: quickthorn_vfs::FileType::Dir,
            is_hidden: false,
            size: 0,
            mtime: None,
            extras: None,
        })
    }

    fn read(&self, _path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::ReadHandle> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "read" })
    }

    fn write(
        &self,
        _path: &VPath,
        _opts: quickthorn_vfs::WriteOptions,
    ) -> quickthorn_vfs::Result<quickthorn_vfs::WriteHandle> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "write" })
    }

    fn mkdir(&self, _path: &VPath) -> quickthorn_vfs::Result<()> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "mkdir" })
    }

    fn delete(
        &self,
        _path: &VPath,
        _mode: quickthorn_vfs::DeleteMode,
    ) -> quickthorn_vfs::Result<()> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "delete" })
    }

    fn rename(
        &self,
        _from: &VPath,
        _to: &VPath,
        _opts: quickthorn_vfs::RenameOptions,
    ) -> quickthorn_vfs::Result<()> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "rename" })
    }

    fn watch(&self, _path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::WatchStream> {
        Err(quickthorn_vfs::VfsError::Unsupported { op: "watch" })
    }
}

fn cli_idle_vpath() -> VPath {
    VPath::parse("/__quickthorn_cli_idle").unwrap_or_else(|_| VPath::root())
}

fn open_workspace_single_pane_with_drives(
    left_path: VPath,
    right_path: VPath,
    drives: DriveCache,
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<(Workspace, DispatchContext), CliError> {
    let mut mounts = MountTable::platform_local();
    mounts.mount(cli_idle_vpath(), Arc::new(IdleEmptyProvider));
    let mut ws = Workspace::new_with_drives_and_settings(
        mounts,
        left_path,
        right_path,
        drives,
        settings.cloned(),
    )?;
    ws.set_name_index(quickthorn_platform::name_index::NativeNameIndex::shared());
    let ctx = workspace_dispatch_context(&mut ws, settings)?;
    Ok((ws, ctx))
}

fn open_workspace_at_with_settings(
    os_path: &Path,
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<(Workspace, DispatchContext, TabId), CliError> {
    let vpath = canonicalize_to_vpath(os_path)?;
    let (mut ws, ctx) = open_workspace_single_pane_with_drives(
        vpath,
        cli_idle_vpath(),
        DriveCache::native(),
        settings,
    )?;
    wait_workspace_ready(&mut ws, &ctx)?;
    let tab_id = active_tab_id(&mut ws, &ctx, PaneSide::Left)?;
    Ok((ws, ctx, tab_id))
}

fn open_workspace_for_find(
    settings: Option<&quickthorn_core::SettingsStore>,
) -> Result<(Workspace, DispatchContext), CliError> {
    let idle = cli_idle_vpath();
    let (mut ws, ctx) =
        open_workspace_single_pane_with_drives(idle.clone(), idle, DriveCache::native(), settings)?;
    wait_workspace_ready(&mut ws, &ctx)?;
    Ok((ws, ctx))
}

/// Render an [`ApiError`] for stderr: `kind`, `target` (if any), `reason`,
/// and `action` (if any) — the point of `docs/ARCHITECTURE.md` §8.5 (Task
/// 7.5) is that a dispatch failure is actionable, not an opaque string; this
/// is the first production caller that surfaces all four fields to a human.
fn describe_api_error(err: &ApiError) -> String {
    let mut msg = match &err.kind {
        quickthorn_api::ApiErrorKind::PairSideInvalid {
            sides,
            dynamic_errors,
        } if dynamic_errors.is_empty() => format!("PairSideInvalid {{ sides: {sides:?} }}"),
        kind => format!("{kind:?}"),
    };
    if let Some(target) = &err.target {
        msg.push_str(&format!(" `{target}`"));
    }
    msg.push_str(&format!(": {}", err.reason));
    if let Some(action) = &err.action {
        msg.push_str(&format!(" (hint: {action})"));
    }
    msg
}

/// Query `tab`'s bounded window through `quickthorn_core::dispatch::handle_query`
/// (`Query::ListWindow`) and format the rows — the tail shared by
/// `ls`/`sort`/`filter`'s real-local-disk mode.
///
/// Task 8's debt repayment: group 7 re-addressed `quickthorn_api::Query::ListWindow`
/// by `TabId` and moved `handle_query`/`handle_command` onto a
/// `quickthorn_core::Workspace`, but this CLI's `ls`/`sort`/`filter` predated
/// `Workspace` entirely and kept calling `session.query_window` directly to
/// stay compiling — the entire dispatch surface had zero production callers
/// as a result. This function is what closes that gap: every caller now
/// goes through the real wire API, `Workspace` and all.
fn query_list_window(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    tab: TabId,
    offset: u64,
    len: u32,
) -> Result<WindowResult, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ListWindow { tab, offset, len },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match result {
        QueryResult::Window(window) => Ok(window),
        other => {
            unreachable!("Query::ListWindow always answers with QueryResult::Window, got {other:?}")
        }
    }
}

fn query_window_output(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    tab: TabId,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    Ok(format_window(&query_content_window(
        ws, ctx, tab, offset, len,
    )?))
}

fn query_content_window(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    tab: TabId,
    offset: u64,
    len: u32,
) -> Result<WindowResult, CliError> {
    let offset = content_window_offset(ws, ctx, tab, offset)?;
    query_list_window(ws, ctx, tab, offset, len)
}

fn content_window_offset(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    tab: TabId,
    offset: u64,
) -> Result<u64, CliError> {
    // Callers pass a content offset. The wire offset is a view index, so
    // the same content slice starts one row later when the view leads with
    // a parent entry. Inspect the flag without colouring any rows.
    let window = query_list_window(ws, ctx, tab, 0, 0)?;
    Ok(offset.saturating_add(u64::from(window.has_parent_entry)))
}

/// List a real local directory: open a [`Workspace`] on it
/// ([`open_workspace_at`]), then query its bounded window through
/// `handle_query` and include Git markers when enabled for the worktree.
pub fn run_ls_local(os_path: &Path, offset: u64, len: u32) -> Result<String, CliError> {
    format_ls_local(os_path, offset, len, None)
}

fn format_ls_local(
    os_path: &Path,
    offset: u64,
    len: u32,
    file_colors_store: Option<PathBuf>,
) -> Result<String, CliError> {
    let (mut ws, ctx, tab_id) = open_workspace_at(os_path)?;
    let _ = attach_ls_colors(&mut ws, file_colors_store);
    if let Some(settings) = quickthorn_core::SettingsStore::open_default()
        .ok()
        .filter(|store| {
            store
                .load()
                .is_ok_and(|settings| settings.vcs.git || settings.vcs.svn)
        })
    {
        // Attach after opening so the one-shot listing keeps its existing
        // visibility and sort defaults.
        ws.set_settings_store(settings);
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let window = query_content_window(&mut ws, &ctx, tab_id, offset, len)?;
        if let Some(svn) = window.svn.as_deref() {
            if svn.state != quickthorn_api::GitScanState::Pending || Instant::now() >= deadline {
                return Ok(format_svn_window(&window, svn));
            }
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        let Some(git) = window.git.as_deref() else {
            return Ok(format_window(&window));
        };
        if git.state != quickthorn_api::GitScanState::Pending || Instant::now() >= deadline {
            return Ok(format_git_window(&window, git));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn attach_ls_colors(ws: &mut Workspace, store: Option<PathBuf>) -> Option<String> {
    use quickthorn_core::file_colors::FileColorLoadStatus;

    match colors::store_for_path(store) {
        Ok(store) => ws.set_file_color_store(store),
        Err(error) => return Some(error.to_string()),
    }
    match ws.file_color_rules().status() {
        FileColorLoadStatus::LoadFailed { message, .. } => Some(message.clone()),
        FileColorLoadStatus::Missing | FileColorLoadStatus::Loaded => None,
    }
}

#[derive(serde::Serialize)]
struct LsJson {
    total: u64,
    generation: u64,
    complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_colors_recheck_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_colors_error: Option<String>,
    rows: Vec<quickthorn_api::Row>,
}

fn run_ls_json(
    provider: CliProvider,
    path: &Path,
    fixture: Option<&Path>,
    offset: u64,
    len: u32,
    store: Option<PathBuf>,
) -> Result<(), CliError> {
    let (mut ws, ctx, tab) = match provider {
        CliProvider::Local => open_workspace_at(path)?,
        CliProvider::Fake => open_ls_fake(fixture)?,
    };
    let file_colors_error = attach_ls_colors(&mut ws, store);
    let mut window = query_content_window(&mut ws, &ctx, tab, offset, len)?;
    window.rows.retain(|row| !row.is_parent);
    colors::print_json(&LsJson {
        total: window.total,
        generation: window.generation,
        complete: window.complete,
        file_colors_recheck_at: window.file_colors_recheck_at,
        file_colors_error,
        rows: window.rows,
    })
}

fn format_svn_window(window: &WindowResult, svn: &quickthorn_api::SvnWindow) -> String {
    use std::fmt::Write as _;
    let mut out = format!("SVN {}", svn.state.label());
    if let Some(reason) = &svn.reason {
        let _ = write!(out, " ({})", escape_cli_controls(reason));
    }
    if let Some(branch) = &svn.branch {
        let _ = write!(out, " · {}", escape_cli_controls(branch));
    }
    if let Some(revision) = svn.revision {
        let _ = write!(out, " · r{revision}");
    }
    out.push('\n');
    for (row, marker) in window
        .rows
        .iter()
        .zip(&svn.markers)
        .filter(|(row, _)| !row.is_parent)
    {
        let text = marker.map_or_else(String::new, |marker| marker.badge());
        let _ = writeln!(out, "{text}\t{}", escape_cli_controls(&row.name));
    }
    out
}

/// Whether any lazily read cell in `window` is still queued or running.
fn window_enrichment_pending(window: &WindowResult) -> bool {
    let media = window.columns.as_ref().is_some_and(|columns| {
        columns
            .cells
            .iter()
            .any(|cell| cell.media == Some(quickthorn_api::MediaCell::Pending))
    });
    let thumbs = window.thumbnails.as_ref().is_some_and(|thumbs| {
        thumbs
            .cells
            .iter()
            .any(|cell| cell == &Some(quickthorn_api::ThumbnailCell::Pending))
    });
    media || thumbs
}

fn format_git_window(window: &WindowResult, git: &quickthorn_api::GitWindow) -> String {
    use quickthorn_api::{GitMarker, GitScanState};
    use std::fmt::Write as _;

    let mut out = match git.state {
        GitScanState::Pending => "Git pending".into(),
        GitScanState::Current => "Git current".into(),
        GitScanState::Refreshing => "Git refreshing".into(),
        GitScanState::Stale => "Git stale (markers may be out of date)".into(),
        GitScanState::Unavailable => match &git.reason {
            Some(reason) => format!("Git unavailable ({})", escape_cli_controls(reason)),
            None => "Git unavailable".into(),
        },
    };
    if let Some(branch) = &git.branch {
        let _ = write!(out, " · {}", escape_cli_controls(branch));
    } else if let Some(commit) = &git.detached_commit {
        let short: String = commit.chars().take(7).collect();
        let _ = write!(out, " · detached {}", escape_cli_controls(&short));
    }
    if let Some(divergence) = git.ahead_behind {
        let _ = write!(
            out,
            " · ahead {} behind {}",
            divergence.ahead, divergence.behind
        );
    }
    out.push('\n');

    for (index, row) in window
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.is_parent)
    {
        let marker = match git.markers.get(index).copied().flatten() {
            Some(GitMarker::Change {
                index,
                worktree,
                conflicted,
            }) => {
                let letter = |value| if value == '.' { ' ' } else { value };
                let conflict = if conflicted { "*" } else { "" };
                format!("{}{}{conflict}", letter(index), letter(worktree))
            }
            Some(GitMarker::Folder {
                changed_descendants,
            }) => format!("+{changed_descendants}"),
            Some(GitMarker::Ignored) => "!!".into(),
            None => String::new(),
        };
        let _ = writeln!(out, "{marker}\t{}", row.name);
    }
    out
}

/// Re-sort a real local directory: open a [`Workspace`] on it, dispatch
/// `Command::SetSort` through `handle_command`, then query its bounded
/// window and format the rows.
pub fn run_sort_local(
    os_path: &Path,
    key: CliSortKey,
    desc: bool,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    let (mut ws, ctx, tab_id) = open_workspace_at(os_path)?;
    let direction = if desc {
        ApiSortDirection::Desc
    } else {
        ApiSortDirection::Asc
    };
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::SetSort {
            key: ApiSortKey::from(key),
            direction,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    query_window_output(&mut ws, &ctx, tab_id, offset, len)
}

/// Recursive find under `root`: open a [`Workspace`], dispatch `find.start`,
/// wait for the session to complete, then print a bounded hit window
/// (full VPath per line, same row shape as listings) followed by a
/// hits/scanned summary. Optional power-search flags are only put on the
/// wire when given, so omitted flags keep the `find.start` serde defaults.
pub fn run_find(
    roots: &[PathBuf],
    name: &str,
    content: Option<String>,
    filters: FindFilterFlags,
    criteria: &CliFindCriteria,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    run_find_with_output(
        roots,
        name,
        content,
        filters,
        criteria,
        (offset, len),
        &find_index_cli::FindOutput::default(),
    )
}

fn run_find_with_output(
    roots: &[PathBuf],
    name: &str,
    content: Option<String>,
    filters: FindFilterFlags,
    criteria: &CliFindCriteria,
    (offset, len): (u64, u32),
    output: &find_index_cli::FindOutput,
) -> Result<String, CliError> {
    let Some(first) = roots.first() else {
        return Err(CliError::Msg("find needs a --root".into()));
    };
    let settings = match &criteria.settings_file {
        Some(path) => {
            if let Err(error) = std::fs::metadata(path) {
                return Err(CliError::Msg(format!(
                    "settings file {}: {error}",
                    path.display()
                )));
            }
            let store = settings_store_from_flag(Some(path.clone()))?;
            store.load().map_err(quickthorn_core::CoreError::from)?;
            Some(store)
        }
        None => settings_store_from_flag(None).ok(),
    };
    let first_vpath = canonicalize_to_vpath(first)?;
    let (mut ws, ctx) = open_workspace_for_find(settings.as_ref())?;
    output.configure_workspace(&mut ws)?;
    let mut args = serde_json::json!({ "name": name });
    if roots.len() > 1 {
        let mut wire_roots = Vec::with_capacity(roots.len());
        for root in roots {
            wire_roots
                .push(serde_json::json!({ "path": exact_text(&canonicalize_to_vpath(root)?)? }));
        }
        args["roots"] = serde_json::Value::Array(wire_roots);
    } else {
        args["root"] = serde_json::Value::String(exact_text(&first_vpath)?);
    }
    criteria.apply(&mut args)?;
    if let Some(content) = content {
        args["content"] = serde_json::Value::String(content);
    }
    if filters.match_case {
        args["match_case"] = serde_json::Value::Bool(true);
    }
    if filters.regex {
        args["regex"] = serde_json::Value::Bool(true);
    }
    if filters.whole_words {
        args["whole_words"] = serde_json::Value::Bool(true);
    }
    if let Some(target) = filters.target {
        args["target"] = serde_json::Value::String(cli_find_target_wire(target).into());
    }
    if let Some(min_size) = filters.min_size {
        args["size_min"] = serde_json::Value::Number(min_size.into());
    }
    if let Some(max_size) = filters.max_size {
        args["size_max"] = serde_json::Value::Number(max_size.into());
    }
    if let Some(days) = filters.modified_within_days {
        args["modified_within_days"] = serde_json::Value::Number(days.into());
    }
    if let Some(depth) = filters.max_depth {
        args["max_depth"] = serde_json::Value::Number(depth.into());
    }
    if let Some(index) = filters.index {
        let mode = match index {
            CliFindIndexMode::Off => quickthorn_api::FindIndexMode::Off,
            CliFindIndexMode::Auto => quickthorn_api::FindIndexMode::Auto,
            CliFindIndexMode::Require => quickthorn_api::FindIndexMode::Require,
        };
        args["index"] = serde_json::json!(mode);
    }
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "find.start".into(),
            args,
        },
    )
    .map_err(|error| CliError::api_output(error, output.json))?;
    wait_find_ready(&ws)?;
    let skipped = match handle_query(
        Some(&mut ws),
        &ctx.registry,
        &ctx.keymap,
        Query::FindSkipped {
            session: None,
            offset: 0,
            len: quickthorn_api::FIND_SKIPPED_PAGE_MAX,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::FindSkipped(page) => page,
        other => unreachable!("Query::FindSkipped answers FindSkipped, got {other:?}"),
    };
    let result = handle_query(
        Some(&mut ws),
        &ctx.registry,
        &ctx.keymap,
        Query::Find { offset, len },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match result {
        QueryResult::Find(find) if output.json => {
            let mut result =
                serde_json::to_value(find).map_err(|error| CliError::Msg(error.to_string()))?;
            result["skipped"] = serde_json::json!(skipped);
            Ok(format!("{result}\n"))
        }
        // `outcome:` / `query:` / `roots:` / `coverage:` follow the original
        // summary lines, which keep their place for existing scripts.
        // `roots:` is the per-root status, aligned with the query's `roots`;
        // `coverage:` the whole `FindCoverage` (exclusion and per-reason
        // skip counters, `content_reads`, `complete`); `skipped:` the first
        // page of skipped entries with their reasons.
        QueryResult::Find(find) => Ok(format!(
            "{}total: {}\nscanned: {}\noutcome: {}\n{}{}{}{}{}",
            format_find_window(&find.window),
            find.window.total,
            find.scanned,
            find_outcome_name(find.outcome),
            match find.query.as_ref() {
                Some(query) => json_record("query", query)?,
                None => "query: (none)\n".to_owned(),
            },
            json_record("roots", &find.coverage.roots)?,
            json_record("coverage", &find.coverage)?,
            json_record("skipped", &skipped)?,
            find_index_cli::describe_sources(&find)?,
        )),
        other => unreachable!("Query::Find always answers with QueryResult::Find, got {other:?}"),
    }
}

/// Map a parsed `--mode` onto the `view.open` wire value.
///
/// `None` (flag omitted) maps to `None` so the `mode` key is left off the
/// wire args entirely, letting a configured `[viewer] default_mode` apply.
/// `Some(_)` — including `Some(CliViewMode::Auto)` — always maps to an
/// explicit wire string, so an explicitly requested `auto` is sent on the
/// wire rather than collapsed into "say nothing": per the internal-viewer
/// spec, an explicit mode SHALL always win over the configuration, and
/// `auto` is as valid an explicit choice as `text`/`hex`/`image`.
fn cli_view_mode_wire(mode: Option<CliViewMode>) -> Option<&'static str> {
    match mode? {
        CliViewMode::Auto => Some("auto"),
        CliViewMode::Text
        | CliViewMode::Markdown
        | CliViewMode::Table
        | CliViewMode::KeyValue
        | CliViewMode::FormattedText => Some("text"),
        CliViewMode::Pdf => Some("hex"),
        CliViewMode::Hex => Some("hex"),
        CliViewMode::Image => Some("image"),
    }
}

/// Open `path` in the internal viewer and format a bounded window.
///
/// Opens a [`Workspace`] on the file's parent directory (listings need a
/// directory root), dispatches `view.open` with the file's absolute VPath,
/// then queries text / hex / image meta according to the resolved mode.
pub fn run_view(
    path: &Path,
    mode: Option<CliViewMode>,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    run_view_with_options(path, mode, offset, len, (0, 16), None, None)
}

fn run_view_with_options(
    path: &Path,
    mode: Option<CliViewMode>,
    offset: u64,
    len: u32,
    (column_offset, columns): (u32, u32),
    page: Option<u32>,
    search: Option<quickthorn_api::ViewSearchArgs>,
) -> Result<String, CliError> {
    if page.is_some() && mode != Some(CliViewMode::Pdf) {
        return Err(CliError::Msg("--page requires --mode pdf".into()));
    }
    if search.is_some()
        && matches!(
            mode,
            Some(
                CliViewMode::Markdown
                    | CliViewMode::Table
                    | CliViewMode::Pdf
                    | CliViewMode::KeyValue
                    | CliViewMode::FormattedText
            )
        )
    {
        return Err(CliError::Msg("use --mode text to search a document".into()));
    }
    let file_vpath = canonicalize_to_vpath(path)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (mut ws, ctx, _tab_id) = open_workspace_at(parent)?;
    let mut args = serde_json::json!({ "path": exact_text(&file_vpath)? });
    if let Some(wire) = cli_view_mode_wire(mode) {
        args["mode"] = serde_json::Value::String(wire.into());
    }
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "view.open".into(),
            args,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    if mode == Some(CliViewMode::Pdf) {
        return format_pdf_preview(&mut ws, &ctx, page.unwrap_or(1));
    }
    if let Some(query) = build_cli_preview_query(mode, offset, len, column_offset, columns) {
        return run_cli_preview_query(&mut ws, &ctx, query, offset, len);
    }
    let offset = if let Some(search) = search {
        let args = serde_json::to_value(search).map_err(|e| CliError::Msg(e.to_string()))?;
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "view.search".into(),
                args,
            },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
        wait_viewer_searches_ready(&ws)?;
        ws.viewer_session()
            .and_then(|session| session.search_state())
            .and_then(|state| state.active_match)
            .map_or(offset, |found| found.line)
    } else {
        offset
    };
    format_active_view(&mut ws, &ctx, offset, len)
}

fn build_cli_preview_query(
    mode: Option<CliViewMode>,
    offset: u64,
    len: u32,
    column_offset: u32,
    columns: u32,
) -> Option<Query> {
    match mode {
        Some(CliViewMode::Markdown) => Some(Query::ViewerDocumentPreview {
            target: quickthorn_api::ViewTarget::View,
            kind: quickthorn_api::ViewerDocumentKind::Markdown,
        }),
        Some(CliViewMode::KeyValue) => Some(Query::ViewerDocumentPreview {
            target: quickthorn_api::ViewTarget::View,
            kind: quickthorn_api::ViewerDocumentKind::KeyValue,
        }),
        Some(CliViewMode::FormattedText) => Some(Query::ViewerDocumentPreview {
            target: quickthorn_api::ViewTarget::View,
            kind: quickthorn_api::ViewerDocumentKind::FormattedText,
        }),
        Some(CliViewMode::Table) => Some(Query::ViewerTableWindow {
            target: quickthorn_api::ViewTarget::View,
            row_offset: offset,
            row_len: len,
            column_offset,
            column_len: columns,
        }),
        _ => None,
    }
}

fn run_cli_preview_query(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    query: Query,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    let preview = handle_query(Some(ws), &ctx.registry, &ctx.keymap, query)
        .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
    let json = match preview {
        QueryResult::ViewerDocumentPreview(quickthorn_api::ViewerDocumentPreview::Markdown(
            preview,
        )) => preview.map(|value| serde_json::to_string(&value)),
        QueryResult::ViewerDocumentPreview(quickthorn_api::ViewerDocumentPreview::KeyValue(
            preview,
        )) => preview.map(|value| serde_json::to_string(&value)),
        QueryResult::ViewerDocumentPreview(
            quickthorn_api::ViewerDocumentPreview::FormattedText(preview),
        ) => preview.map(|value| serde_json::to_string(&value)),
        QueryResult::ViewerTableWindow(preview) => {
            preview.map(|value| serde_json::to_string(&value))
        }
        _ => return Err(CliError::Msg("unexpected viewer preview response".into())),
    };
    match json {
        quickthorn_core::DocumentPreview::Ready(json) => json
            .map(|json| format!("{json}\n"))
            .map_err(|error| CliError::Msg(error.to_string())),
        quickthorn_core::DocumentPreview::RawText(reason) => {
            let text = format_active_view(ws, ctx, offset, len)?;
            Ok(format!("preview_fallback: {reason}\n{text}"))
        }
    }
}

fn format_pdf_preview(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    page: u32,
) -> Result<String, CliError> {
    use quickthorn_api::{
        PdfPreviewSnapshot, ViewTarget, ViewerDocumentKind, ViewerDocumentPreview,
    };
    handle_command(
        ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "view.pdf_page".into(),
            args: serde_json::json!({ "action": "goto", "page": page }),
        },
    )
    .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    loop {
        let answer = handle_query(
            Some(ws),
            &ctx.registry,
            &ctx.keymap,
            Query::ViewerDocumentPreview {
                target: ViewTarget::View,
                kind: ViewerDocumentKind::Pdf,
            },
        )
        .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
        match answer {
            QueryResult::ViewerDocumentPreview(ViewerDocumentPreview::Pdf(
                PdfPreviewSnapshot::Ready { snapshot },
            )) => {
                return serde_json::to_string(&snapshot)
                    .map(|json| format!("{json}\n"))
                    .map_err(|error| CliError::Msg(error.to_string()));
            }
            QueryResult::ViewerDocumentPreview(ViewerDocumentPreview::Pdf(
                PdfPreviewSnapshot::Fallback { reason, .. },
            )) => {
                let code = serde_json::to_string(&reason)
                    .map_err(|error| CliError::Msg(error.to_string()))?;
                return Ok(format!(
                    "pdf_preview_fallback: {}\n",
                    code.trim_matches('"')
                ));
            }
            QueryResult::ViewerDocumentPreview(ViewerDocumentPreview::Pdf(
                PdfPreviewSnapshot::Loading { .. },
            )) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => return Err(CliError::Msg("PDF preview did not settle".into())),
        }
    }
}

/// Open `path` in an external editor via `file.edit`.
///
/// Opens a [`Workspace`] on the file's parent directory, then dispatches
/// `file.edit` with the file's absolute VPath. The one-shot workspace has no
/// settings store, so it does not read `tools.editor`: it resolves `VISUAL`,
/// then `EDITOR`, then the platform default. Success means the editor process
/// was started (does not wait for exit).
pub fn run_edit(path: &Path) -> Result<(), CliError> {
    run_edit_with_editor(path, None)
}

/// Open `path` in an external editor via `file.edit`, optionally overriding
/// the editor command for this invocation.
pub fn run_edit_with_editor(path: &Path, editor: Option<&str>) -> Result<(), CliError> {
    let file_vpath = canonicalize_to_vpath(path)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (mut ws, ctx, _tab_id) = open_workspace_at(parent)?;
    let mut payload = serde_json::Map::new();
    payload.insert("path".into(), serde_json::json!(exact_text(&file_vpath)?));
    if let Some(cmd) = editor.filter(|s| !s.trim().is_empty()) {
        payload.insert("editor".into(), serde_json::json!(cmd));
    }
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "file.edit".into(),
            args: serde_json::Value::Object(payload),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    Ok(())
}

/// Query installed editors and command validation via `Query::EditorDiagnostics`.
pub fn run_editors(
    command: Option<String>,
    store: Option<PathBuf>,
    json: bool,
) -> Result<String, CliError> {
    let (mut ws, ctx, _root) = open_settings_workspace(store)?;
    let result = handle_query(
        Some(&mut ws),
        &ctx.registry,
        &ctx.keymap,
        Query::EditorDiagnostics { command },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let QueryResult::EditorDiagnostics(diag) = result else {
        return Err(CliError::Msg(
            "unexpected query result for Query::EditorDiagnostics".into(),
        ));
    };
    if json {
        let text = serde_json::to_string_pretty(&diag)
            .map_err(|e| CliError::Msg(format!("serialize editor diagnostics: {e}")))?;
        return Ok(format!(
            "{text}
"
        ));
    }
    let mut out = String::new();
    out.push_str(&format!(
        "editor: status={:?} source={:?} message={:?}
",
        diag.validation.status, diag.validation.source, diag.validation.message
    ));
    for (idx, rule) in diag.rule_validations.iter().enumerate() {
        out.push_str(&format!(
            "rule[{idx}]: status={:?} message={:?}
",
            rule.status, rule.message
        ));
    }
    for ed in &diag.detected {
        out.push_str(&format!(
            "detected: id={} name={:?} command={:?}
",
            ed.id, ed.name, ed.command
        ));
    }
    Ok(out)
}

/// Open a platform terminal with cwd = `path` via `shell.open_terminal`.
///
/// `path` must be an existing local directory. Opens a [`Workspace`] rooted
/// there and dispatches `shell.open_terminal`, matching the F9 keymap. Success means
/// the terminal process was started (does not wait for exit).
pub fn run_terminal(path: &Path) -> Result<(), CliError> {
    run_terminal_with_settings(path, None)
}

fn run_terminal_with_settings(
    path: &Path,
    settings_store: Option<PathBuf>,
) -> Result<(), CliError> {
    let meta =
        std::fs::metadata(path).map_err(|e| CliError::Path(format!("{}: {e}", path.display())))?;
    if !meta.is_dir() {
        return Err(CliError::Msg(format!(
            "{}: not a directory (open a local directory as the terminal cwd)",
            path.display()
        )));
    }
    let settings = settings_store_from_flag(settings_store)?;
    let (mut ws, ctx, _tab_id) = open_workspace_at_with_settings(path, Some(&settings))?;
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "shell.open_terminal".into(),
            args: serde_json::json!(null),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    Ok(())
}

/// Where `multi-rename` takes its new names from.
#[derive(Debug, Clone)]
pub enum MultiRenameSource {
    /// The `MultiRenameArgs` JSON object (mask, search, replace, regex,
    /// counter, case).
    Rules(serde_json::Value),
    /// A saved preset's rules, loaded from the preset store.
    Preset(String),
    /// One new name per line, paired with the command-line paths by position.
    Names(Vec<String>),
}

impl MultiRenameSource {
    fn from_flags(
        rules: serde_json::Value,
        preset: Option<String>,
        names_file: Option<&Path>,
    ) -> Result<Self, CliError> {
        if let Some(name) = preset {
            return Ok(Self::Preset(name));
        }
        let Some(file) = names_file else {
            return Ok(Self::Rules(rules));
        };
        let text = std::fs::read_to_string(file)
            .map_err(|e| CliError::Path(format!("{}: {e}", file.display())))?;
        // `lines` accepts both LF and CRLF endings; a BOM (PowerShell 5.1
        // `Out-File -Encoding utf8`) is not part of the first name.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        Ok(Self::Names(text.lines().map(str::to_owned).collect()))
    }
}

/// Apply multi-rename to `paths` via `file.multi_rename.apply`.
///
/// All paths must exist and share one parent directory. Opens a workspace
/// rooted there, selects each basename, submits one MultiRename job through
/// the same command stack as the keymap, waits for clean completion, and
/// prints each destination basename. Exits non-zero on collision / job
/// failure. `store` is the settings TOML whose sibling preset file
/// `MultiRenameSource::Preset` reads (default: the user's settings path).
pub fn run_multi_rename(
    paths: &[PathBuf],
    source: MultiRenameSource,
    store: Option<PathBuf>,
) -> Result<(), CliError> {
    if paths.is_empty() {
        return Err(CliError::Msg(
            "multi-rename requires at least one path".into(),
        ));
    }
    let settings = if store.is_some() || matches!(source, MultiRenameSource::Preset(_)) {
        Some(settings_store_from_flag(store)?)
    } else {
        None
    };

    let mut basenames: Vec<String> = Vec::with_capacity(paths.len());
    let mut parent: Option<PathBuf> = None;
    for path in paths {
        let canonical = std::fs::canonicalize(path)
            .map_err(|e| CliError::Path(format!("{}: {e}", path.display())))?;
        let this_parent = canonical
            .parent()
            .ok_or_else(|| CliError::Msg(format!("{}: has no parent directory", path.display())))?
            .to_path_buf();
        match &parent {
            None => parent = Some(this_parent),
            Some(expected) if expected != &this_parent => {
                return Err(CliError::Msg(
                    "multi-rename paths must share the same parent directory".into(),
                ));
            }
            Some(_) => {}
        }
        let name = canonical
            .file_name()
            .ok_or_else(|| CliError::Msg(format!("{}: has no file name", path.display())))?;
        basenames.push(exact_os_text(name)?);
    }
    let Some(parent) = parent else {
        return Err(CliError::Msg(
            "multi-rename requires at least one path".into(),
        ));
    };

    // Bound before the workspace so the journal directory outlives the
    // engine attached to it (same drop order as [`run_workspace`]).
    let queue_dir = ephemeral_queue_dir()?;
    let (mut ws, ctx, _tab_id) = open_workspace_at_with_settings(&parent, settings.as_ref())?;
    let engine = open_engine(queue_dir.path(), &ws, None)?;
    ws.attach_engine(Arc::new(engine));

    for basename in &basenames {
        let window = window_for_pane(&mut ws, &ctx, PaneSide::Left)?;
        let index = window
            .rows
            .iter()
            .position(|row| row.name == *basename)
            .ok_or_else(|| {
                CliError::Msg(format!("`{basename}` is not visible in the parent listing"))
            })?;
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "cursor.to".into(),
                args: serde_json::json!({ "index": index as u64 }),
            },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "select.toggle".into(),
                args: serde_json::Value::Null,
            },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    }

    let rules = match source {
        MultiRenameSource::Rules(rules) => rules,
        MultiRenameSource::Preset(name) => {
            let preset = multi_rename_presets(&mut ws, &ctx)?
                .into_iter()
                .find(|preset| preset.name == name)
                .ok_or_else(|| CliError::Msg(format!("no multi-rename preset named `{name}`")))?;
            serde_json::to_value(&preset.rules).map_err(|e| CliError::Msg(e.to_string()))?
        }
        MultiRenameSource::Names(names) => {
            if names.len() != paths.len() {
                return Err(CliError::Msg(format!(
                    "names file has {} lines for {} paths",
                    names.len(),
                    paths.len()
                )));
            }
            // The workspace previews a selection sorted by basename, so the
            // explicit names follow that order, not the command line's.
            let mut paired: Vec<_> = basenames.iter().zip(names).collect();
            paired.sort_by(|(a, _), (b, _)| {
                std::ffi::OsStr::new(a.as_str()).cmp(std::ffi::OsStr::new(b.as_str()))
            });
            let ordered: Vec<String> = paired.into_iter().map(|(_, name)| name).collect();
            serde_json::json!({ "explicit_names": ordered })
        }
    };
    if rules.get("explicit_names").is_none() {
        wait_for_multi_rename_metadata(&mut ws, &ctx, &rules)?;
    }
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "file.multi_rename.apply".into(),
            args: rules,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;

    let mut reported_through = None;
    settle_workspace_queue(&mut ws, &ctx, &mut reported_through)?;

    if let Some(rows) = ws.multi_rename_preview() {
        for row in rows {
            println!("{}", row.destination);
        }
    }
    Ok(())
}

/// Preview `rules` and wait until `[exif.*]` image reads settle, so the
/// following apply uses the displayed names instead of failing with
/// `MultiRenameMetadataPending` (design: query the preview until
/// `metadata_pending` clears, then apply the same rules).
fn wait_for_multi_rename_metadata(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    rules: &serde_json::Value,
) -> Result<(), CliError> {
    // ponytail: fixed bound; image reads are capped at 256 KiB per file.
    const METADATA_DEADLINE: Duration = Duration::from_secs(60);
    handle_command(
        ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "file.multi_rename.preview".into(),
            args: rules.clone(),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let deadline = Instant::now() + METADATA_DEADLINE;
    loop {
        let pending = match handle_query(
            Some(&mut *ws),
            &ctx.registry,
            &ctx.keymap,
            Query::MultiRenamePreview,
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
        {
            QueryResult::MultiRenamePreview(preview) => preview.metadata_pending,
            other => {
                return Err(CliError::Msg(format!(
                    "expected a MultiRenamePreview answer, got {other:?}"
                )))
            }
        };
        if !pending {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(CliError::Msg(
                "multi-rename timed out reading image metadata".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The saved presets, through `Query::MultiRenamePresets`.
fn multi_rename_presets(
    ws: &mut Workspace,
    ctx: &DispatchContext,
) -> Result<Vec<quickthorn_api::MultiRenamePreset>, CliError> {
    match handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::MultiRenamePresets,
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::MultiRenamePresets(snapshot) => Ok(snapshot.presets),
        other => unreachable!(
            "Query::MultiRenamePresets always answers with QueryResult::MultiRenamePresets, \
             got {other:?}"
        ),
    }
}

/// `quickthorn-cli multi-rename presets …` against the preset file beside `store`.
fn run_multi_rename_presets(
    command: MultiRenamePresetsCommand,
    store: Option<PathBuf>,
) -> Result<(), CliError> {
    let settings = settings_store_from_flag(store)?;
    // No pane is shown, so no folder is listed.
    let (mut ws, ctx) = open_workspace_for_find(Some(&settings))?;
    let mut dispatch = |id: &str, args: serde_json::Value| {
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: id.into(),
                args,
            },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))
    };
    match command {
        MultiRenamePresetsCommand::Save { name, rules } => {
            dispatch(
                "file.multi_rename.preset_save",
                serde_json::json!({ "name": name, "rules": rules.to_json() }),
            )?;
        }
        MultiRenamePresetsCommand::Delete { name } => {
            dispatch(
                "file.multi_rename.preset_delete",
                serde_json::json!({ "name": name }),
            )?;
        }
        MultiRenamePresetsCommand::List => {
            for preset in multi_rename_presets(&mut ws, &ctx)? {
                println!("{}", preset.name);
            }
        }
        MultiRenamePresetsCommand::Load { name } => {
            let preset = multi_rename_presets(&mut ws, &ctx)?
                .into_iter()
                .find(|preset| preset.name == name)
                .ok_or_else(|| CliError::Msg(format!("no multi-rename preset named `{name}`")))?;
            let json = serde_json::to_string_pretty(&preset.rules)
                .map_err(|e| CliError::Msg(e.to_string()))?;
            println!("{json}");
        }
    }
    Ok(())
}

/// Format the active viewer session's window through [`Query::View`].
fn format_active_view(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::View { offset, len },
    )
    .map_err(|e| map_view_query_error(&e, ViewQueryKind::Viewer))?;
    match result {
        QueryResult::View(view) => format_view_result(&view),
        other => unreachable!("Query::View always answers with QueryResult::View, got {other:?}"),
    }
}

/// Format the quick-view preview session through [`Query::QuickView`].
fn format_quick_view(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    let result = match handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::QuickView { offset, len },
    ) {
        Ok(result) => result,
        // A folder cursor has no file preview; quick view summarizes it.
        Err(err) if err.kind == ApiErrorKind::NoViewerSession => {
            match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::QuickViewFolder) {
                Ok(QueryResult::QuickViewFolder(summary)) => {
                    return Ok(format_quick_view_folder(&summary));
                }
                _ => return Err(map_view_query_error(&err, ViewQueryKind::QuickView)),
            }
        }
        Err(err) => return Err(map_view_query_error(&err, ViewQueryKind::QuickView)),
    };
    match result {
        QueryResult::View(view) => format_view_result(&view),
        other => {
            unreachable!("Query::QuickView always answers with QueryResult::View, got {other:?}")
        }
    }
}

/// One greppable record for a quick-view folder summary.
fn format_quick_view_folder(summary: &quickthorn_api::QuickViewFolderSummary) -> String {
    let state = match summary.state {
        quickthorn_api::FolderSummaryState::Counting => "counting",
        quickthorn_api::FolderSummaryState::Complete => "complete",
        quickthorn_api::FolderSummaryState::Truncated => "truncated",
        quickthorn_api::FolderSummaryState::Failed => "failed",
    };
    format!(
        "folder {} files={} folders={} bytes={} state={state}\n",
        summary.path.as_str(),
        summary.files,
        summary.folders,
        summary.total_bytes
    )
}

/// Which viewer query produced a typed refusal — used to keep the CLI's
/// historical "query view:" / "query quick-view:" error prose for the cases
/// existing scripts already recognize.
enum ViewQueryKind {
    Viewer,
    QuickView,
}

fn map_view_query_error(err: &ApiError, kind: ViewQueryKind) -> CliError {
    match (kind, &err.kind) {
        (ViewQueryKind::Viewer, ApiErrorKind::NoViewerSession) => CliError::Msg(
            "query view: no active viewer session (open one with exec view.open / quickthorn-cli view)"
                .into(),
        ),
        (
            ViewQueryKind::QuickView,
            ApiErrorKind::NoViewerSession | ApiErrorKind::QuickViewDisabled,
        ) => CliError::Msg(
            "query quick-view: no quick-view preview session (enable with exec view.quick_toggle on a readable file)"
                .into(),
        ),
        _ => CliError::Msg(describe_api_error(err)),
    }
}

/// Format a wire [`ViewResult`] into the CLI's text / hex / image stdout shapes,
/// followed by additive, greppable search and navigation records.
fn format_view_result(view: &ViewResult) -> Result<String, CliError> {
    let mut out = match &view.payload {
        ViewPayload::Text(window) => format_api_text_window(window),
        ViewPayload::Hex(window) => format_api_hex_window(window),
        ViewPayload::Image(info) => format_api_image_info(info),
    };
    if let Some(search) = &view.search {
        out.push_str(&format_view_search(search)?);
    }
    if let Some(navigation) = view.navigation {
        out.push_str(&format!(
            "viewer_navigation: revision={} target_line_zero_based={} target_line_one_based={}\n",
            navigation.revision,
            navigation.target_line,
            navigation.target_line.saturating_add(1)
        ));
    }
    Ok(out)
}

fn format_api_text_window(window: &ViewTextWindow) -> String {
    let mut out = String::new();
    for line in &window.lines {
        // 1-based line numbers for greppable e2e / human output.
        out.push_str(&format!("L{:04}: {}\n", line.line_index + 1, line.text));
    }
    // Extent meta stays a separate trailing line so L-line greps are
    // untouched: indexed prefix size (exact line count once exhausted) and
    // the window's first byte position — the number a position percentage
    // is built from.
    let first_byte = window
        .lines
        .first()
        .map(|line| line.byte_offset.to_string())
        .unwrap_or_else(|| "-".to_owned());
    out.push_str(&format!(
        "indexed_lines={} exhausted={} first_byte={}\n",
        window.indexed_lines, window.exhausted, first_byte
    ));
    for span in &window.match_spans {
        out.push_str(&format!(
            "viewer_match_span: line_zero_based={} line_one_based={} byte_start={} byte_end={} active={}\n",
            span.line_index,
            span.line_index.saturating_add(1),
            span.byte_start,
            span.byte_end,
            span.active
        ));
    }
    out
}

fn format_view_search(search: &ViewSearchState) -> Result<String, CliError> {
    let needle = serde_json::to_string(&search.criteria.needle).map_err(|error| {
        CliError::Msg(format!("failed to format viewer search needle: {error}"))
    })?;
    let regex = if search.criteria.regex {
        " regex=true"
    } else {
        ""
    };
    let mut out = format!(
        "viewer_search: generation={} phase={} bytes_scanned={} total_bytes={} direction={} match_case={} wrapped={}{regex} needle={}\n",
        search.generation,
        view_search_phase_name(search.phase),
        search.bytes_scanned,
        search.total_bytes,
        view_search_direction_name(search.direction),
        search.criteria.match_case,
        search.wrapped,
        needle
    );
    if let Some(found) = &search.active_match {
        out.push_str(&format!(
            "viewer_match: byte_start={} byte_end={} line_zero_based={} line_one_based={} byte_column={}\n",
            found.byte_start,
            found.byte_end,
            found.line,
            found.line.saturating_add(1),
            found.byte_column
        ));
    }
    if let Some(failure) = &search.failure {
        out.push_str(&format_view_search_failure(failure)?);
    }
    Ok(out)
}

fn format_view_search_failure(failure: &ApiError) -> Result<String, CliError> {
    let target = failure
        .target
        .as_deref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| CliError::Msg(format!("failed to format viewer failure: {error}")))?;
    let reason = serde_json::to_string(&failure.reason)
        .map_err(|error| CliError::Msg(format!("failed to format viewer failure: {error}")))?;
    let action = failure
        .action
        .as_deref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| CliError::Msg(format!("failed to format viewer failure: {error}")))?;
    let mut out = format!("viewer_search_failure: kind={:?}", failure.kind);
    if let Some(target) = target {
        out.push_str(&format!(" target={target}"));
    }
    out.push_str(&format!(" reason={reason}"));
    if let Some(action) = action {
        out.push_str(&format!(" action={action}"));
    }
    out.push('\n');
    Ok(out)
}

fn view_search_phase_name(phase: ViewSearchPhase) -> &'static str {
    match phase {
        ViewSearchPhase::Searching => "searching",
        ViewSearchPhase::Found => "found",
        ViewSearchPhase::NotFound => "not-found",
        ViewSearchPhase::Failed => "failed",
    }
}

fn view_search_direction_name(direction: ViewSearchDirection) -> &'static str {
    match direction {
        ViewSearchDirection::Forward => "forward",
        ViewSearchDirection::Backward => "backward",
    }
}

fn format_api_hex_window(window: &ViewHexWindow) -> String {
    let mut out = String::new();
    for row in &window.rows {
        out.push_str(&format!(
            "{:08x}  {}  |{}|\n",
            row.offset, row.hex, row.ascii
        ));
    }
    out
}

fn format_api_image_info(info: &ViewImageInfo) -> String {
    format!(
        "format={} width={} height={}\n",
        api_image_format_name(info.format),
        info.width,
        info.height
    )
}

fn api_image_format_name(format: ViewImageFormat) -> &'static str {
    match format {
        ViewImageFormat::Png => "png",
        ViewImageFormat::Jpeg => "jpeg",
        ViewImageFormat::Gif => "gif",
        ViewImageFormat::Webp => "webp",
    }
}

fn wait_folder_tree(ws: &mut Workspace) -> Result<(), CliError> {
    use std::sync::mpsc::RecvTimeoutError;

    // Subscribe before reconciling so completions cannot slip between the read and wait.
    let events = ws.subscribe();
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    while let Some(tree) = ws.folder_tree_mut().filter(|tree| tree.pending_loads() > 0) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for {} pending folder-tree load(s)",
                tree.pending_loads()
            )));
        }
        loop {
            match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(quickthorn_core::TaggedEvent::FolderTreeChanged { .. })
                | Err(RecvTimeoutError::Timeout) => break,
                Ok(_) if Instant::now() < deadline => {}
                Ok(_) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(CliError::Msg(
                        "workspace event stream closed while waiting for folder tree".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Poll the active [`quickthorn_core::FindSession`] until complete, or
/// [`SESSION_COMPLETE_TIMEOUT`]. No-op when no session is attached.
///
/// A completed session in [`EnumerationPhase::Failed`] is an error — empty
/// stdout with exit 0 would look like a successful find with no hits.
fn wait_find_ready(ws: &Workspace) -> Result<(), CliError> {
    let Some(session) = ws.find_session() else {
        return Ok(());
    };
    if !session.wait_complete(SESSION_COMPLETE_TIMEOUT) {
        return Err(CliError::Msg(format!(
            "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for find to complete"
        )));
    }
    let window = session.query_window(0, 0);
    if window.enumeration_phase == EnumerationPhase::Failed {
        let detail = match window.listing_error.as_ref() {
            Some(err) => describe_api_error(err),
            None => "Failed".to_owned(),
        };
        return Err(CliError::Msg(format!("find failed: {detail}")));
    }
    Ok(())
}

/// Wait until neither viewer target has a moving background search.
///
/// This reads the workers' published state. It does not guess from elapsed
/// time, and a settled `failed` phase remains queryable as normal typed state.
fn wait_viewer_searches_ready(ws: &Workspace) -> Result<(), CliError> {
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    let spin_until = Instant::now() + WAIT_SPIN_WINDOW;
    loop {
        let viewer_searching = ws.viewer_session().is_some_and(|session| {
            session
                .search_state()
                .is_some_and(|search| search.phase == quickthorn_core::SearchPhase::Searching)
        });
        let quick_view_searching = ws.quick_view_session().is_some_and(|session| {
            session
                .search_state()
                .is_some_and(|search| search.phase == quickthorn_core::SearchPhase::Searching)
        });
        // `wait` also settles a quick-view folder summary walk (UX-28).
        let folder_counting = ws
            .quick_view_folder_summary()
            .is_ok_and(|summary| summary.state == quickthorn_api::FolderSummaryState::Counting);
        if !viewer_searching && !quick_view_searching && !folder_counting {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for viewer search to settle"
            )));
        }
        if Instant::now() < spin_until {
            std::thread::yield_now();
        } else {
            std::thread::sleep(WAIT_SLEEP_TICK);
        }
    }
}

/// Active pane side via [`Query::Workspace`] — same wire path as every other
/// workspace read in this module.
fn active_pane_side(ws: &mut Workspace, ctx: &DispatchContext) -> Result<PaneSide, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match result {
        QueryResult::Workspace(snapshot) => Ok(snapshot.active_side),
        other => unreachable!(
            "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
        ),
    }
}

/// After `select.toggle_size` on a directory, poll until the listing generation
/// advances and the cursor row is no longer pending (starting the size job bumps
/// the generation too, landing its total clears the mark). No-op when
/// the cursor was not on a directory — that path starts no background job.
fn wait_dir_size_ready(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
    generation_before: u64,
) -> Result<(), CliError> {
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    let spin_until = Instant::now() + WAIT_SPIN_WINDOW;
    loop {
        let window = window_for_pane(ws, ctx, pane)?;
        let pending = window
            .cursor_index
            .and_then(|idx| window.rows.get(idx as usize))
            .is_some_and(|row| row.dir_size_pending);
        if window.generation > generation_before && !pending {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for select.toggle_size to land"
            )));
        }
        if Instant::now() < spin_until {
            std::thread::yield_now();
        } else {
            std::thread::sleep(WAIT_SLEEP_TICK);
        }
    }
}

/// Filter a real local directory: open a [`Workspace`] on it, dispatch
/// `Command::SetFilter` through `handle_command`, then query its bounded
/// window and format the rows.
pub fn run_filter_local(
    os_path: &Path,
    pattern: &str,
    offset: u64,
    len: u32,
) -> Result<String, CliError> {
    let (mut ws, ctx, tab_id) = open_workspace_at(os_path)?;
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::SetFilter {
            pattern: pattern.to_string(),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    query_window_output(&mut ws, &ctx, tab_id, offset, len)
}

/// Watch a real local directory: open a [`Workspace`] on it
/// ([`open_workspace_pair`]) and print each [`ListingUpdated`](quickthorn_core::ListingUpdated)
/// event received on `ws.events()` for the LEFT pane's tab, mapped through
/// [`to_api_event`] onto the wire-level [`Event::ListingUpdated`].
///
/// Output format (one line per event, stable and test-friendly):
/// `ListingUpdated generation=<g> total=<t>`, flushed immediately after each
/// line so a caller reading incrementally (or a test polling process output)
/// never waits on stdout buffering.
///
/// Events fire for enumeration batches too, not just watch-driven changes
/// (per `ListingSession`'s "partial results are also listing updates"
/// design) — `--take N` counts every printed event, enumeration-phase or
/// watch-phase alike; see `tests/watch.rs` for how callers account for that.
///
/// `take`: exit `Ok(())` (process exit 0) after printing this many events.
/// `None` runs until the event channel disconnects or the process is killed
/// — callers that want a bounded run (all current tests) must pass
/// `Some(_)`.
///
/// Task 8's debt repayment: this used to tag every event with a fabricated
/// `(PaneSide::Left, TabId::new(0))` purely to satisfy `to_api_event`'s wire
/// shape — a real hazard, since `TabId(0)` is a value a real `Workspace`
/// can genuinely mint, so a fabricated one was indistinguishable from a live
/// tab. `ws.events()` now yields REAL `TaggedEvent`s from a real `Workspace`;
/// this filters that stream down to the left pane's own tab (see
/// [`active_tab_id`]'s doc comment for why a right-pane watcher exists at
/// all here) instead of fabricating anything.
pub fn run_watch_local(os_path: &Path, take: Option<u64>) -> Result<(), CliError> {
    let (mut ws, ctx) = open_workspace_pair(os_path)?;
    let target_tab = active_tab_id(&mut ws, &ctx, PaneSide::Left)?;
    let events = ws.subscribe();

    let mut printed: u64 = 0;
    loop {
        if take.is_some_and(|limit| printed >= limit) {
            return Ok(());
        }
        let Some(tagged) = events.recv() else {
            // Sender-side disconnect: every tab's session (and its worker
            // threads) would have to be dropped for that, which can't
            // happen while `ws` is still alive in this stack frame — kept
            // as a graceful exit rather than a panic regardless, since a
            // channel's `Err` should never crash a caller.
            return Ok(());
        };
        // Global events have no pane and no tab, so they pass this filter by
        // having nothing to filter on — which is right: `watch` reports what
        // the workspace bus carries, and the queue is now on it.
        if tagged.tab().is_some_and(|tab| tab != target_tab)
            || tagged.side().is_some_and(|side| side != PaneSide::Left)
        {
            // The right pane's own (unaddressed, but genuinely live) watcher
            // on the same directory — see `active_tab_id`'s doc comment.
            continue;
        }
        // Exhaustive `match`, not `if let` (fix-round brief finding 8):
        // `to_api_event` only ever produces `Some(ListingUpdated)` for a
        // `Listing` event today, so an `if let` silently drops anything else
        // without incrementing `printed` — harmless while that holds, but a
        // future second variant would turn `--take N` into a silent hang
        // instead of a compile error demanding this match be updated.
        match to_api_event(tagged) {
            Some(Event::ListingUpdated {
                generation, total, ..
            }) => {
                println!("ListingUpdated generation={generation} total={total}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::ListingInvalidated { .. }) => {
                // Not produced by `to_api_event` for a `Listing` event
                // today; matched explicitly so a future change that made it
                // reachable here is a compile error, not a silent drop.
            }
            Some(Event::JobUpdated { job, generation }) => {
                // The compile error this arm answers is the one the comment
                // above predicted: a second event variant arrived, and the
                // exhaustive match turned it into a build failure rather than
                // a `--take N` that silently never reaches N.
                println!("JobUpdated job={} generation={generation}", job.get());
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::LocationsChanged { generation }) => {
                println!("LocationsChanged generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::ConnectionAttemptsChanged { generation }) => {
                println!("ConnectionAttemptsChanged generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::RecoveryChanged { generation }) => {
                println!("RecoveryChanged generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::EditSessionsChanged { generation }) => {
                println!("EditSessionsChanged generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::SyncChanged { session }) => {
                println!("SyncChanged session={session}");
            }
            Some(Event::CmdlineRunUpdated { run, generation }) => {
                println!(
                    "CmdlineRunUpdated run={} generation={generation}",
                    run.get()
                );
                io::stdout().flush()?;
            }
            Some(Event::SpaceUsageChanged { generation }) => {
                println!("SpaceUsageChanged generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::FileColorsChanged { revision }) => {
                println!("FileColorsChanged revision={revision}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::FolderTreeChanged { view, generation }) => {
                println!("FolderTreeChanged view={view:?} generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::GitMarkersChanged { .. } | Event::EnrichmentChanged { .. }) => {}
            Some(Event::DiffChanged { session }) => {
                println!("DiffChanged session={session}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::ProjectPlacesChanged { pane, revision }) => {
                let pane = match pane {
                    PaneSide::Left => "left",
                    PaneSide::Right => "right",
                };
                println!("ProjectPlacesChanged pane={pane} revision={revision}");
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::TrashUpdated {
                pane,
                tab,
                generation,
            }) => {
                let pane = match pane {
                    PaneSide::Left => "left",
                    PaneSide::Right => "right",
                };
                println!(
                    "TrashUpdated pane={pane} tab={} generation={generation}",
                    tab.get()
                );
                io::stdout().flush()?;
                printed += 1;
            }
            Some(Event::FindUpdated {
                session,
                generation,
            }) => {
                println!("FindUpdated session={session} generation={generation}");
                io::stdout().flush()?;
                printed += 1;
            }
            None => {
                // `to_api_event` returns `None` for a `WorkspaceEvent` kind
                // with no wire representation — currently none exist
                // (`WorkspaceEvent` has exactly one variant, `Listing`,
                // which always maps to `Some`), so this arm is unreachable
                // today, but kept (rather than an `unreachable!()`, which
                // this crate's no-panic-in-production discipline forbids
                // anyway) so a future non-wire-mappable `WorkspaceEvent`
                // variant degrades to "not counted as printed" instead of a
                // silent match-arm gap.
            }
        }
    }
}

/// One line of a `quickthorn-cli workspace` scripted session — see [`run_workspace`].
#[derive(derive_more::Debug, Clone, PartialEq)]
enum Directive {
    /// Finish an interactive session and run the same flush as EOF.
    Quit,
    /// `wait-file-tool <id>`: poll a file-tool request to a terminal state.
    WaitFileTool {
        request_id: u64,
    },
    /// `wait-usage`: block until both panes' space-usage scans settle.
    WaitUsage,
    /// `wait-tree`: block until the folder tree has no pending loads.
    WaitTree,
    /// `wait-trash <left|right>`: block until the pane's active Trash tab finishes enumerating.
    WaitTrash {
        pane: PaneSide,
    },
    /// Re-query a pane's window until no column cell or thumbnail is pending.
    WaitEnrichment {
        pane: PaneSide,
    },
    /// Wait for a Git marker invalidation newer than the caller's generation.
    WaitGitMarkers {
        tab: TabId,
        after: u64,
    },
    /// `command <JSON Command>`: submit a typed API command and settle jobs.
    Command {
        command: Command,
        settle: bool,
    },
    /// Observe a typed command refusal without ending the live workspace script.
    CommandRefused {
        command: Command,
    },
    /// `query-api <JSON Query>`: issue an exact addressed API query.
    QueryApi {
        query: Query,
    },
    QueryEditSessions {
        json: bool,
    },
    EnteredFavorite {
        edit: bool,
        args: serde_json::Value,
    },
    QueryDynamic {
        query: Query,
    },
    /// `query destination <pane>[ <row-name>]`: capture the directory for a
    /// later import. With a row name, look it up by name in `pane`'s current
    /// window and also capture its `source_id`/row identity — the shape
    /// `file.copy`/`file.move {"destination": …}` and `ImportFiles` need to
    /// target that child directory rather than the pane folder.
    QueryDestination {
        pane: PaneSide,
        row: Option<String>,
    },
    /// `query properties-route <pane>`: which Properties dialog the pane's
    /// chosen set would open, and why — `Query::PropertiesRoute` with
    /// `probe_support`, so the answer reflects whether *this machine* has the
    /// route. Decides and reports; opens nothing, needs no desktop session.
    QueryPropertiesRoute {
        pane: PaneSide,
    },
    /// `query shell-menu-route <pane>`: whether the native OS shell context
    /// menu can open for the pane's chosen set, and why — `Query::ShellMenuRoute`
    /// with `probe_support: true`.
    QueryShellMenuRoute {
        pane: PaneSide,
    },
    /// `query export <pane>`: exact chosen file snapshot, including native paths.
    QueryExport {
        pane: PaneSide,
    },
    /// `query git-revisions`: list refs and recent commits for the active pane's repo.
    QueryGitRevisions,
    /// `query git-stage-prompt`: inspect any pending Git stage overwrite confirmation prompt.
    QueryGitStagePrompt,
    /// `query git-worktrees`: list worktrees of the active pane's Git repository.
    QueryGitWorktrees,
    /// `git-stage-confirm true|false`: resolve a pending Git stage overwrite confirmation.
    GitStageConfirm {
        confirmed: bool,
    },
    /// `exec <command-id>` / `exec <command-id> <json>`: dispatch a
    /// registered command through `Command::Execute`, then settle + wait
    /// for listings to complete.
    Exec {
        id: String,
        #[debug(skip)]
        args: serde_json::Value,
    },
    /// Like [`Self::Exec`], but does **not** wait for listings — used to
    /// probe Slow / mid-hang `query window` before first-batch timeout.
    ExecNoWait {
        id: String,
        #[debug(skip)]
        args: serde_json::Value,
    },
    /// `exec-refused <command-id> [<json>]`: dispatch a command that the
    /// script expects core to refuse. The refusal is printed as
    /// `refused: {"id":…,"error":…}` and the script goes on, so a later
    /// query can prove the refusal left state alone; a command that is
    /// accepted fails the script.
    ExecRefused {
        id: String,
        #[debug(skip)]
        args: serde_json::Value,
    },
    /// `navigate <JSON-encoded VPathRepr string>`: dispatch typed navigation
    /// through the same frontend command surface, then wait for its listing.
    Navigate {
        path: VPathRepr,
    },
    /// `wait`: block until every open tab's listing and both viewer targets'
    /// background searches are settled (or timeout).
    Wait,
    /// `query window <pane>`: print the pane's active tab's window rows and
    /// a deterministic JSON summary from the same result.
    QueryWindow {
        pane: PaneSide,
    },
    /// `query project-places <pane>`: print the pane's cached project
    /// observation. This read does not discover or touch the places file.
    QueryProjectPlaces {
        pane: PaneSide,
    },
    /// `query selection <pane>`: print `selection: <name> <name> …` (sorted)
    /// or `selection: (none)`.
    QuerySelection {
        pane: PaneSide,
    },
    /// `query selection-summary <pane>`: print bounded whole-selection
    /// aggregates for the pane's active tab, never the selected names.
    QuerySelectionSummary {
        pane: PaneSide,
    },
    /// `query pending-cut <pane>`: print `pending-cut: <name> <name> …`
    /// (sorted) or `pending-cut: (none)` — the rows the owned Cut offer is
    /// still waiting to move, read from `Row::pending_cut`.
    QueryPendingCut {
        pane: PaneSide,
    },
    /// `query restore-previous <pane>`: print `restore-previous: available`
    /// or `restore-previous: unavailable` from the pane's active
    /// `TabSnapshot`, which is the signal a pane offers the action from.
    QueryRestorePrevious {
        pane: PaneSide,
    },
    /// `query reconciliation <pane>`: print the bounded outcome of the last
    /// completed operation on the pane's active tab as JSON, or
    /// `reconciliation: (none)`. Counts and a job id — never a source set.
    QueryReconciliation {
        pane: PaneSide,
    },
    /// `query cursor <pane>`: print `cursor: <name>` or `cursor: (none)`.
    QueryCursor {
        pane: PaneSide,
    },
    /// `query path <pane>`: print `path: <vpath>` for the pane's active tab.
    QueryPath {
        pane: PaneSide,
    },
    /// `query listing-status <pane>`: print `enumeration_phase:` /
    /// `listing_error:` from the pane's active window (listing deadlines).
    QueryListingStatus {
        pane: PaneSide,
    },
    QueryArchiveIndex {
        archive: VPathRepr,
    },
    /// `query locations`: print each Location via [`Query::Locations`]
    /// (ids/labels/kinds/roots/availability/raw capacity). Does **not** go through
    /// `locations.list`'s command handler, which discards the `Vec`.
    QueryLocations,
    /// `query tree`: print one bounded folder-tree window as JSON.
    QueryTree {
        query: Query,
    },
    /// `query location-capabilities [path]`: print provider attribute-mutation
    /// capabilities via [`Query::LocationCapabilities`].
    QueryLocationCapabilities {
        path: Option<VPathRepr>,
    },
    /// `query discovered-locations`: print the latest cached candidates and
    /// typed partial errors via [`Query::DiscoveredLocations`]. This read
    /// never starts another discovery browse.
    QueryDiscoveredLocations,
    /// `query network-catalogue <saved|nearby> [--filter S] [--offset N]
    /// [--len N] [--generation G]`: print one bounded catalogue page (or the
    /// re-anchor answer) from [`Query::NetworkCatalogue`] as one JSON line.
    QueryNetworkCatalogue {
        view: quickthorn_api::NetworkRouteView,
        query: quickthorn_api::CatalogueQuery,
    },
    /// `query discovery-status [--subscriber N]`: print the authoritative
    /// discovery snapshot from [`Query::DiscoveryStatus`] as one JSON line.
    /// Naming a subscriber also collects that view's finished round.
    QueryDiscoveryStatus {
        subscriber: Option<u64>,
    },
    /// `query network-shares`: print cached SMB server/share controls as JSON.
    QueryNetworkShares,
    /// `query pane-chrome <pane>`: resolve the pane's opaque active tab and
    /// print its bounded core-owned chrome (never rows or total).
    QueryPaneChrome {
        pane: PaneSide,
    },
    /// Observe the bounded quick menu for this explicitly named pane/tab.
    QueryFavoritesQuickMenu {
        pane: PaneSide,
    },
    /// `query connections`: print saved connection status and shared Location
    /// identity via [`Query::Connections`].
    QueryConnections,
    /// `query connection-record <id>`: print the saved record the stable id
    /// addresses — the read that makes `connections.create`'s store-assigned
    /// id observable. `(none)` when nothing carries it, because absence is
    /// data on this query, not a refusal.
    QueryConnectionRecord {
        id: String,
    },
    /// `query connection-attempts [--offset N] [--len N] [--generation G]`:
    /// print one bounded page over pending + retained attempt outcomes (or the
    /// re-anchor answer) from [`Query::ConnectionAttempts`] as one JSON line.
    QueryConnectionAttempts {
        query: quickthorn_api::ConnectionAttemptWindow,
    },
    /// `query connection-attempt <attempt> [--generation G]`: print one
    /// attempt's typed stage or its separate terminal outcomes as one JSON
    /// line, or `(none)` for an attempt that is neither pending nor retained.
    QueryConnectionAttempt {
        attempt: u64,
        generation: Option<u64>,
    },
    /// `query connection-attempt-subscribe <attempt>`: join one more anonymous
    /// observer to a pending attempt and print how many it now serves.
    QueryConnectionAttemptSubscribe {
        attempt: u64,
    },
    /// `query hotlist [JSON paging fields]`: one bounded, revisioned page.
    QueryHotlist {
        query: Query,
    },
    QueryFolders {
        query: Query,
    },
    /// `query saved-searches`: one `saved-searches: {"name":…,"scope":…}`
    /// record per saved search, in saved order, via [`Query::SavedSearches`].
    QuerySavedSearches,
    /// `query saved-search <JSON name>`: load one saved search as a draft
    /// (`saved-search: {"name":…,"criteria":…,"roots":…}`) via
    /// [`Query::SavedSearch`]. Nothing is started.
    QuerySavedSearch {
        name: String,
    },
    /// `query recent-searches`: one `recent-searches: {"recording":…,
    /// "entries":[…],"record_error":…}` record via [`Query::RecentSearches`].
    QueryRecentSearches,
    /// `query recent-search <index>`: load one recent entry as a draft
    /// (`recent-search: {"index":…,"criteria":…,"roots":…}`) via
    /// [`Query::RecentSearch`]. Nothing is started.
    QueryRecentSearch {
        index: u32,
    },
    /// `query find`: print active find-session hits (full VPath per line), or
    /// fail when no session is attached.
    QueryFind,
    /// `query find-status [--session N]`: print the active find session's
    /// counts, phase, typed outcome and submitted criteria — no hit rows —
    /// via [`Query::FindStatus`]; `--session` refuses a replaced session.
    QueryFindStatus {
        session: Option<u64>,
    },
    /// `query find-skipped [--session N] [--offset N] [--len N]`: print one
    /// page of the active find session's skipped entries with their typed
    /// reasons via [`Query::FindSkipped`].
    QueryFindSkipped {
        session: Option<u64>,
        offset: u64,
        len: u32,
    },
    /// `query find-results [--session N] [--view G] [--offset N] [--len N]`:
    /// print one page of the find session's refined result view (filtered
    /// and sorted in core by `exec find.refine`, stable hit ids, filtered
    /// and collected counts, result cursor) via [`Query::FindResults`].
    QueryFindResults {
        session: Option<u64>,
        view: Option<u64>,
        offset: u64,
        len: Option<u32>,
    },
    /// `query find-preview --session N --hit H`: print one hit's bounded
    /// text context (match line, context lines, changed / unsupported /
    /// unreadable) via [`Query::FindPreview`].
    QueryFindPreview {
        session: u64,
        hit: u64,
    },
    /// `query view`: print the active viewer window (text / hex / image meta)
    /// at the current `view.goto` offset, or fail when no session is attached.
    QueryView,
    /// `query quick-view`: print the quick-view preview window, or fail when
    /// quick view is off / has no file preview session.
    QueryQuickView,
    /// `query tab-history`: print the active tab's back/forward stacks via
    /// [`Query::TabHistory`] — one `back: <path>` / `forward: <path>` line
    /// per entry, or `back: (none)` / `forward: (none)` when empty.
    QueryTabHistory,
    /// `query session`: print the workspace session snapshot via
    /// [`Query::Session`] (active side, per-pane tabs/paths/cursor/selection/
    /// history). Pending basename rebinds are applied by the query path when
    /// listings have settled.
    QuerySession,
    /// `flush-session`: write the attached session store immediately via
    /// [`Command::SessionFlush`].
    FlushSession,
}

#[cfg(test)]
#[path = "command_refused_tests.rs"]
mod command_refused_tests;

#[cfg(test)]
#[path = "settings_suggestions_tests.rs"]
mod settings_suggestions_tests;

fn parse_pane(text: &str) -> Result<PaneSide, CliError> {
    match text {
        "left" => Ok(PaneSide::Left),
        "right" => Ok(PaneSide::Right),
        other => Err(CliError::Msg(format!(
            "unknown pane `{other}` (expected `left` or `right`)"
        ))),
    }
}

fn parse_tree_query(rest: &str) -> Result<Directive, CliError> {
    use quickthorn_api::FolderTreeView;

    let mut tokens = rest.split_whitespace();
    let view = match tokens.next() {
        Some("shared") => Some(FolderTreeView::Shared),
        Some("left") => Some(FolderTreeView::Side(PaneSide::Left)),
        Some("right") => Some(FolderTreeView::Side(PaneSide::Right)),
        Some(tab) => tab
            .strip_prefix("tab:")
            .and_then(|id| id.parse().ok())
            .map(|id| FolderTreeView::Tab(TabId::new(id))),
        None => None,
    }
    .ok_or_else(|| {
        CliError::Msg("query tree needs a view: shared, left, right or tab:ID".into())
    })?;
    let (mut offset, mut len) = (0, 256);
    while let Some(flag) = tokens.next() {
        let field = match flag {
            "--offset" => &mut offset,
            "--len" => &mut len,
            _ => return Err(CliError::Msg(format!("query tree: unknown flag `{flag}`"))),
        };
        *field = tokens
            .next()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| {
                CliError::Msg(format!("query tree: `{flag}` needs a nonnegative integer"))
            })?;
    }
    Ok(Directive::QueryTree {
        query: Query::FolderTree { view, offset, len },
    })
}

/// `<saved|nearby> [--filter S] [--offset N] [--len N] [--generation G]`.
///
/// `len` stays optional on purpose: omitting it asks for the API's own default
/// window, which is a different request from naming that number here.
fn parse_network_catalogue(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let view = match tokens.next() {
        Some("saved") => quickthorn_api::NetworkRouteView::SavedConnected,
        Some("nearby") => quickthorn_api::NetworkRouteView::Nearby,
        other => {
            return Err(CliError::Msg(format!(
                "query network-catalogue needs a view `saved` or `nearby` (got {other:?})"
            )))
        }
    };
    let mut query = quickthorn_api::CatalogueQuery::default();
    while let Some(flag) = tokens.next() {
        let value = tokens.next().ok_or_else(|| {
            CliError::Msg(format!("query network-catalogue: `{flag}` needs a value"))
        })?;
        let number = |what: &str| -> Result<u64, CliError> {
            value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query network-catalogue: `{what}` needs a number (got `{value}`)"
                ))
            })
        };
        // Parsed at the width the API actually carries. Casting a `u64` here
        // would wrap an oversize `--len` into an in-bounds one and quietly
        // defeat the very bound `Query::NetworkCatalogue` refuses on.
        let window = |what: &str| -> Result<u32, CliError> {
            value.parse::<u32>().map_err(|_| {
                CliError::Msg(format!(
                    "query network-catalogue: `{what}` needs a number that fits a \
                     32-bit window (got `{value}`)"
                ))
            })
        };
        match flag {
            "--filter" => query.filter = value.to_owned(),
            "--offset" => query.offset = window("--offset")?,
            "--len" => query.len = Some(window("--len")?),
            "--generation" => query.generation = Some(number("--generation")?),
            other => {
                return Err(CliError::Msg(format!(
                    "query network-catalogue: unknown flag `{other}` (expected \
                     `--filter`, `--offset`, `--len` or `--generation`)"
                )))
            }
        }
    }
    Ok(Directive::QueryNetworkCatalogue { view, query })
}

/// `[--subscriber N]`.
fn parse_discovery_status(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let subscriber = match tokens.next() {
        None => None,
        Some("--subscriber") => {
            let value = tokens.next().ok_or_else(|| {
                CliError::Msg("query discovery-status: `--subscriber` needs a number".into())
            })?;
            Some(value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query discovery-status: `--subscriber` needs a number (got `{value}`)"
                ))
            })?)
        }
        Some(other) => {
            return Err(CliError::Msg(format!(
                "query discovery-status: unknown flag `{other}` (expected `--subscriber`)"
            )))
        }
    };
    if let Some(extra) = tokens.next() {
        return Err(CliError::Msg(format!(
            "query discovery-status: unexpected trailing token `{extra}`"
        )));
    }
    Ok(Directive::QueryDiscoveryStatus { subscriber })
}

/// `[--session N] [--offset N] [--len N]` — a page of the find session's
/// skipped entries; `--len` defaults to (and is clamped by core at)
/// [`quickthorn_api::FIND_SKIPPED_PAGE_MAX`].
fn parse_find_skipped(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let (mut session, mut offset, mut len) = (None, 0, quickthorn_api::FIND_SKIPPED_PAGE_MAX);
    while let Some(flag) = tokens.next() {
        let value = tokens
            .next()
            .ok_or_else(|| CliError::Msg(format!("query find-skipped: `{flag}` needs a value")))?;
        let number = || {
            value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query find-skipped: `{flag}` needs a number (got `{value}`)"
                ))
            })
        };
        match flag {
            "--session" => session = Some(number()?),
            "--offset" => offset = number()?,
            "--len" => {
                len = value.parse::<u32>().map_err(|_| {
                    CliError::Msg(format!(
                        "query find-skipped: `--len` needs a 32-bit number (got `{value}`)"
                    ))
                })?;
            }
            other => {
                return Err(CliError::Msg(format!(
                    "query find-skipped: unknown flag `{other}` (expected `--session`, \
                     `--offset` or `--len`)"
                )))
            }
        }
    }
    Ok(Directive::QueryFindSkipped {
        session,
        offset,
        len,
    })
}

/// `[--session N] [--view G] [--offset N] [--len N]` — a page of the find
/// session's refined result view; `--len` defaults to (and is clamped by
/// core at) [`quickthorn_api::FIND_RESULTS_WINDOW_DEFAULT`] /
/// [`quickthorn_api::FIND_RESULTS_WINDOW_MAX`], and `--view` pins a view
/// generation (a stale one is refused by core with `StaleFindView`).
fn parse_find_results(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let (mut session, mut view, mut offset, mut len) = (None, None, 0, None);
    while let Some(flag) = tokens.next() {
        let value = tokens
            .next()
            .ok_or_else(|| CliError::Msg(format!("query find-results: `{flag}` needs a value")))?;
        let number = || {
            value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query find-results: `{flag}` needs a number (got `{value}`)"
                ))
            })
        };
        match flag {
            "--session" => session = Some(number()?),
            "--view" => view = Some(number()?),
            "--offset" => offset = number()?,
            "--len" => {
                len = Some(value.parse::<u32>().map_err(|_| {
                    CliError::Msg(format!(
                        "query find-results: `--len` needs a 32-bit number (got `{value}`)"
                    ))
                })?);
            }
            other => {
                return Err(CliError::Msg(format!(
                    "query find-results: unknown flag `{other}` (expected `--session`, \
                     `--view`, `--offset` or `--len`)"
                )))
            }
        }
    }
    Ok(Directive::QueryFindResults {
        session,
        view,
        offset,
        len,
    })
}

/// `--session N --hit H` — both required: a preview names the session and
/// the stable hit id it is for (core refuses a replaced session).
fn parse_find_preview(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let (mut session, mut hit) = (None, None);
    while let Some(flag) = tokens.next() {
        let value = tokens
            .next()
            .ok_or_else(|| CliError::Msg(format!("query find-preview: `{flag}` needs a value")))?;
        let number = value.parse::<u64>().map_err(|_| {
            CliError::Msg(format!(
                "query find-preview: `{flag}` needs a number (got `{value}`)"
            ))
        });
        match flag {
            "--session" => session = Some(number?),
            "--hit" => hit = Some(number?),
            other => {
                return Err(CliError::Msg(format!(
                    "query find-preview: unknown flag `{other}` (expected `--session` or `--hit`)"
                )))
            }
        }
    }
    let required = |flag: &str| CliError::Msg(format!("query find-preview: `{flag}` is required"));
    Ok(Directive::QueryFindPreview {
        session: session.ok_or_else(|| required("--session"))?,
        hit: hit.ok_or_else(|| required("--hit"))?,
    })
}

/// `[--session N]` — the find session (`FindStatus::session` / the find
/// window's `source_id`) the caller is tracking.
fn parse_find_status(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let session = match tokens.next() {
        None => None,
        Some("--session") => {
            let value = tokens.next().ok_or_else(|| {
                CliError::Msg("query find-status: `--session` needs a number".into())
            })?;
            Some(value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query find-status: `--session` needs a number (got `{value}`)"
                ))
            })?)
        }
        Some(other) => {
            return Err(CliError::Msg(format!(
                "query find-status: unknown flag `{other}` (expected `--session`)"
            )))
        }
    };
    if let Some(extra) = tokens.next() {
        return Err(CliError::Msg(format!(
            "query find-status: unexpected trailing token `{extra}`"
        )));
    }
    Ok(Directive::QueryFindStatus { session })
}

/// `<id>` — the stable saved-record id `connections.create`/`Query::Connections`
/// reported. No default and no empty id: a script must name the record it
/// means, the same discipline the stable-ID commands apply on the wire.
fn parse_connection_record(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let id = tokens
        .next()
        .ok_or_else(|| CliError::Msg("query connection-record needs a stable record id".into()))?;
    if let Some(extra) = tokens.next() {
        return Err(CliError::Msg(format!(
            "query connection-record: unexpected trailing token `{extra}`"
        )));
    }
    Ok(Directive::QueryConnectionRecord { id: id.to_owned() })
}

/// `<JSON name>` — the name as a JSON string, so names with spaces and
/// quotes stay exact (`query saved-search "Rust sources"`).
fn parse_saved_search(rest: &str) -> Result<Directive, CliError> {
    if rest.is_empty() {
        return Err(CliError::Msg(
            "query saved-search needs the name as a JSON string, e.g. \"My search\"".into(),
        ));
    }
    let name = serde_json::from_str::<String>(rest).map_err(|error| {
        CliError::Msg(format!(
            "query saved-search: the name must be a JSON string: {error} (got `{rest}`)"
        ))
    })?;
    Ok(Directive::QuerySavedSearch { name })
}

/// `<index>` — a history position, `0` = newest.
fn parse_recent_search(rest: &str) -> Result<Directive, CliError> {
    let index = rest.parse::<u32>().map_err(|_| {
        CliError::Msg(format!(
            "query recent-search needs the history index (0 = newest), got `{rest}`"
        ))
    })?;
    Ok(Directive::QueryRecentSearch { index })
}

/// `<attempt> [--generation G]`.
fn parse_connection_attempt(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let attempt = tokens
        .next()
        .ok_or_else(|| CliError::Msg("query connection-attempt needs an attempt id".into()))?
        .parse::<u64>()
        .map_err(|_| {
            CliError::Msg(
                "query connection-attempt: the attempt id needs an unsigned number".into(),
            )
        })?;
    let generation = match tokens.next() {
        None => None,
        Some("--generation") => {
            let value = tokens.next().ok_or_else(|| {
                CliError::Msg("query connection-attempt: `--generation` needs a number".into())
            })?;
            Some(value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query connection-attempt: `--generation` needs a number (got `{value}`)"
                ))
            })?)
        }
        Some(other) => {
            return Err(CliError::Msg(format!(
                "query connection-attempt: unknown flag `{other}` (expected `--generation`)"
            )))
        }
    };
    if let Some(extra) = tokens.next() {
        return Err(CliError::Msg(format!(
            "query connection-attempt: unexpected trailing token `{extra}`"
        )));
    }
    Ok(Directive::QueryConnectionAttempt {
        attempt,
        generation,
    })
}

/// `[--offset N] [--len N] [--generation G]`.
fn parse_connection_attempts(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let mut query = quickthorn_api::ConnectionAttemptWindow::default();
    while let Some(flag) = tokens.next() {
        let value = tokens.next().ok_or_else(|| {
            CliError::Msg(format!("query connection-attempts: `{flag}` needs a value"))
        })?;
        // Parsed at the width the wire carries. Casting a `u64` here would wrap
        // an oversize `--len` into an in-bounds one and quietly defeat the very
        // bound `Query::ConnectionAttempts` refuses on.
        let window = |what: &str| -> Result<u32, CliError> {
            value.parse::<u32>().map_err(|_| {
                CliError::Msg(format!(
                    "query connection-attempts: `{what}` needs a number that fits a \
                     32-bit window (got `{value}`)"
                ))
            })
        };
        let generation = |what: &str| -> Result<u64, CliError> {
            value.parse::<u64>().map_err(|_| {
                CliError::Msg(format!(
                    "query connection-attempts: `{what}` needs a number (got `{value}`)"
                ))
            })
        };
        match flag {
            "--offset" => query.offset = window("--offset")?,
            "--len" => query.len = Some(window("--len")?),
            "--generation" => query.generation = Some(generation("--generation")?),
            other => {
                return Err(CliError::Msg(format!(
                    "query connection-attempts: unknown flag `{other}` (expected `--offset`, \
                     `--len` or `--generation`)"
                )))
            }
        }
    }
    Ok(Directive::QueryConnectionAttempts { query })
}

/// `<attempt>`.
fn parse_connection_attempt_subscribe(rest: &str) -> Result<Directive, CliError> {
    let mut tokens = rest.split_whitespace();
    let attempt = tokens
        .next()
        .ok_or_else(|| {
            CliError::Msg("query connection-attempt-subscribe needs an attempt id".into())
        })?
        .parse::<u64>()
        .map_err(|_| {
            CliError::Msg(
                "query connection-attempt-subscribe: the attempt id needs an unsigned number"
                    .into(),
            )
        })?;
    if let Some(extra) = tokens.next() {
        return Err(CliError::Msg(format!(
            "query connection-attempt-subscribe: unexpected trailing token `{extra}`"
        )));
    }
    Ok(Directive::QueryConnectionAttemptSubscribe { attempt })
}

/// Parse one non-empty, already-trimmed stdin line of a `quickthorn-cli workspace`
/// session into a [`Directive`] — see [`run_workspace`] for the grammar.
fn parse_directive(line: &str) -> Result<Directive, CliError> {
    let mut head = line.splitn(2, char::is_whitespace);
    let keyword = head.next().unwrap_or("");
    let rest = head.next().unwrap_or("").trim();
    match keyword {
        "quit" if rest.is_empty() => Ok(Directive::Quit),
        "input-add" | "input-edit" => serde_json::from_str(rest)
            .map(|args| Directive::EnteredFavorite { edit: keyword == "input-edit", args })
            .map_err(|error| CliError::Msg(format!("{keyword} requires typed JSON fields: {error}"))),
        "wait-file-tool" => rest.parse().map(|request_id| Directive::WaitFileTool { request_id }).map_err(|_| CliError::Msg("wait-file-tool requires a numeric request id".into())),
        "wait-tree" => {
            if !rest.is_empty() {
                return Err(CliError::Msg(format!(
                    "`wait-tree` takes no arguments (got `{rest}`)"
                )));
            }
            Ok(Directive::WaitTree)
        }
        "wait-trash" => {
            let pane = match rest {
                "left" | "" => PaneSide::Left,
                "right" => PaneSide::Right,
                other => {
                    return Err(CliError::Msg(format!(
                        "`wait-trash` expects `left` or `right`, got `{other}`"
                    )));
                }
            };
            Ok(Directive::WaitTrash { pane })
        }
        "wait-usage" => {
            if !rest.is_empty() {
                return Err(CliError::Msg(format!(
                    "`wait-usage` takes no arguments (got `{rest}`)"
                )));
            }
            Ok(Directive::WaitUsage)
        }
        "wait-enrichment" => Ok(Directive::WaitEnrichment {
            pane: parse_pane(rest.trim())?,
        }),
        "wait-git-markers" => {
            let invalid = || CliError::Msg("wait-git-markers requires a tab id and generation".into());
            let (tab, after) = rest.split_once(' ').ok_or_else(invalid)?;
            Ok(Directive::WaitGitMarkers {
                tab: TabId::new(tab.parse().map_err(|_| invalid())?),
                after: after.trim().parse().map_err(|_| invalid())?,
            })
        }
        "command" | "command-nowait" => serde_json::from_str(rest)
            .map(|command| Directive::Command { command, settle: keyword == "command" })
            .map_err(|error| CliError::Msg(format!("invalid JSON Command: {error}"))),
        "command-refused" => serde_json::from_str(rest)
            .map(|command| Directive::CommandRefused { command })
            .map_err(|error| CliError::Msg(format!("invalid JSON Command: {error}"))),
        "query-api" => serde_json::from_str(rest)
            .map(|query| Directive::QueryApi { query })
            .map_err(|error| CliError::Msg(format!("invalid JSON Query: {error}"))),
        "flush-session" => {
            if !rest.is_empty() {
                return Err(CliError::Msg(format!(
                    "malformed `flush-session` directive (unexpected trailing tokens): {line:?}"
                )));
            }
            Ok(Directive::FlushSession)
        }
        "git-open-revision" => {
            if rest.is_empty() {
                return Err(CliError::Msg(
                    "malformed `git-open-revision` directive (missing revision or JSON args)".into(),
                ));
            }
            let args = if rest.as_bytes().first() == Some(&0x7b) {
                serde_json::from_str(rest).map_err(|e| {
                    CliError::Msg(format!(
                        "invalid JSON args for `git.open_revision`: {e} (got `{rest}`)"
                    ))
                })?
            } else {
                serde_json::json!({ "rev": rest })
            };
            Ok(Directive::Exec {
                id: "git.open_revision".to_owned(),
                args,
            })
        }
        "git-stage" | "git-unstage" => {
            let id = if keyword == "git-stage" {
                "git.stage"
            } else {
                "git.unstage"
            };
            let args = if rest.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::from_str(rest).map_err(|e| {
                    CliError::Msg(format!("invalid JSON args for `{id}`: {e} (got `{rest}`)"))
                })?
            };
            Ok(Directive::Exec {
                id: id.to_owned(),
                args,
            })
        }
        "git-stage-confirm" => match rest {
            "true" | "yes" => Ok(Directive::GitStageConfirm { confirmed: true }),
            "false" | "no" => Ok(Directive::GitStageConfirm { confirmed: false }),
            _ => Err(CliError::Msg(format!(
                "malformed `git-stage-confirm` directive (expected true|false, got `{rest}`)"
            ))),
        },
        "git-open-worktree" => {
            if rest.is_empty() {
                return Err(CliError::Msg(
                    "malformed `git-open-worktree` directive (missing worktree path or JSON args)"
                        .into(),
                ));
            }
            let args = if rest.as_bytes().first() == Some(&0x7b) {
                serde_json::from_str(rest).map_err(|e| {
                    CliError::Msg(format!(
                        "invalid JSON args for `git.open_worktree`: {e} (got `{rest}`)"
                    ))
                })?
            } else {
                serde_json::json!({ "path": rest })
            };
            Ok(Directive::Exec {
                id: "git.open_worktree".to_owned(),
                args,
            })
        }
        "exec"
        | "exec-nowait"
        | "exec-refused"
        | "compare-dirs"
        | "match-other-pane"
        | "select-same-extension"
        | "deselect-same-extension" => {
            let (id, json_text) = match keyword {
                "compare-dirs" => ("panel.compare_dirs", rest),
                "match-other-pane" => ("nav.match_other_pane", rest),
                "select-same-extension" => ("select.same_extension", rest),
                "deselect-same-extension" => ("select.deselect_same_extension", rest),
                _ => {
                    let mut it = rest.splitn(2, char::is_whitespace);
                    (it.next().unwrap_or("").trim(), it.next().unwrap_or("").trim())
                }
            };
            if id.is_empty() {
                return Err(CliError::Msg(format!(
                    "malformed `{keyword}` directive (no command id): {line:?}"
                )));
            }
            let id = id.to_owned();
            let args = if json_text.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::from_str(json_text).map_err(|e| {
                    if matches!(id.as_str(), "archive.unlock" | "hotlist.import.preview" | "hotlist.import.apply" | "hotlist.import.cancel" | "hotlist.export") {
                        return CliError::Msg(format!("invalid JSON args for `{id}`: expected a valid JSON argument object"));
                    }
                    CliError::Msg(format!(
                        "invalid JSON args for `{id}`: {e} (got `{json_text}`)"
                    ))
                })?
            };
            if keyword == "exec-refused" {
                Ok(Directive::ExecRefused { id, args })
            } else if keyword == "exec-nowait" {
                Ok(Directive::ExecNoWait { id, args })
            } else {
                Ok(Directive::Exec { id, args })
            }
        }
        "navigate" => {
            if rest.is_empty() {
                return Err(CliError::Msg(
                    "navigate requires a JSON-encoded VPathRepr string".into(),
                ));
            }
            let path = serde_json::from_str::<VPathRepr>(rest).map_err(|error| {
                CliError::Msg(format!(
                    "invalid JSON VPathRepr for `navigate`: {error} (got `{rest}`)"
                ))
            })?;
            Ok(Directive::Navigate { path })
        }
        "wait" => {
            if !rest.is_empty() {
                return Err(CliError::Msg(format!(
                    "`wait` takes no arguments (got `{rest}`)"
                )));
            }
            Ok(Directive::Wait)
        }
        "query" => {
            let mut it = rest.splitn(2, char::is_whitespace);
            let sub = it.next().unwrap_or("");
            match sub {
                "locations" | "network-shares" | "discovered-locations" | "connections"
                | "saved-searches" | "recent-searches" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(format!(
                            "query {sub} takes no pane (got trailing tokens)"
                        )));
                    }
                    Ok(match sub {
                        "locations" => Directive::QueryLocations,
                        "discovered-locations" => Directive::QueryDiscoveredLocations,
                        "network-shares" => Directive::QueryNetworkShares,
                        "connections" => Directive::QueryConnections,
                        "saved-searches" => Directive::QuerySavedSearches,
                        "recent-searches" => Directive::QueryRecentSearches,
                        _ => unreachable!("matched a no-pane query"),
                    })
                }
                "archive-index" => {
                    let path = it.next().unwrap_or("").trim();
                    let archive = if path.is_empty() {
                        return Err(CliError::Msg("query archive-index requires a VPath".into()));
                    } else if path.starts_with('"') {
                        serde_json::from_str(path).map_err(|error| {
                            CliError::Msg(format!("query archive-index expects a JSON string or bare VPath: {error}"))
                        })?
                    } else {
                        VPathRepr::from(path)
                    };
                    Ok(Directive::QueryArchiveIndex { archive })
                }
                "location-capabilities" => {
                    let arg = it.next().unwrap_or("").trim();
                    let path = if arg.is_empty() {
                        None
                    } else if arg.starts_with('"') {
                        let parsed: String = serde_json::from_str(arg).map_err(|error| {
                            CliError::Msg(format!(
                                "query location-capabilities path must be a JSON string or bare VPath: {error}"
                            ))
                        })?;
                        Some(VPathRepr::from(parsed))
                    } else {
                        Some(VPathRepr::from(arg))
                    };
                    Ok(Directive::QueryLocationCapabilities { path })
                }
                "hotlist" => {
                    let fields = it.next().unwrap_or("").trim();
                    let query = if fields.is_empty() { Query::hotlist() } else {
                        let fields: serde_json::Value = serde_json::from_str(fields)
                            .map_err(|error| CliError::Msg(format!("query hotlist expects JSON paging fields: {error}")))?;
                        if !fields.is_object() || fields.as_object().is_some_and(|fields| fields.keys().any(|key| !matches!(key.as_str(), "offset" | "len" | "expected_revision" | "filter"))) {
                            return Err(CliError::Msg("query hotlist accepts offset, len, expected_revision and filter".into()));
                        }
                        serde_json::from_value(serde_json::json!({"Hotlist": fields}))
                            .map_err(|error| CliError::Msg(format!("query hotlist: {error}")))?
                    };
                    Ok(Directive::QueryHotlist { query })
                }
                "dynamic-resolve" | "dynamic-status" | "creation-status" | "group-status" => {
                    let fields: serde_json::Value = serde_json::from_str(it.next().unwrap_or("").trim())
                        .map_err(|error| CliError::Msg(format!("query {sub} requires typed JSON fields: {error}")))?;
                    let wire = match sub {
                        "dynamic-resolve" => serde_json::json!({"ResolveFavoriteTarget":{"query":fields}}),
                        "dynamic-status" => serde_json::json!({"FavoriteTargetResolution":fields}),
                        "creation-status" => serde_json::json!({"MissingFolderCreation":fields}),
                        _ => serde_json::json!({"GroupOpenStatus":fields}),
                    };
                    serde_json::from_value(wire).map(|query| Directive::QueryDynamic { query })
                        .map_err(|error| CliError::Msg(format!("query {sub}: {error}")))
                }
                "folders" => {
                    let fields = it.next().unwrap_or("").trim();
                    let query = if fields.is_empty() { quickthorn_api::FolderSearchArgs::default() } else {
                        serde_json::from_str(fields).map_err(|error| CliError::Msg(format!("query folders expects typed JSON fields: {error}")))?
                    };
                    Ok(Directive::QueryFolders { query: Query::FolderSearch { query } })
                }
                "folder-suggestions" => {
                    let fields: Vec<_> = it.next().unwrap_or("").split_whitespace().collect();
                    if fields.len() > 2 {
                        return Err(CliError::Msg("query folder-suggestions accepts [offset] [len]".into()));
                    }
                    let offset = fields.first().map(|field| field.parse::<u64>()).transpose()
                        .map_err(|_| CliError::Msg("folder-suggestions offset must be an unsigned integer".into()))?.unwrap_or(0);
                    let len = fields.get(1).map(|field| field.parse::<u32>()).transpose()
                        .map_err(|_| CliError::Msg("folder-suggestions len must be an unsigned integer".into()))?.unwrap_or(50);
                    Ok(Directive::QueryFolders { query: Query::FolderSuggestions { offset, len } })
                }
                "folder-context" => {
                    let pane = match it.next().unwrap_or("").trim() {
                        "" => None, "left" => Some(PaneSide::Left), "right" => Some(PaneSide::Right),
                        _ => return Err(CliError::Msg("query folder-context accepts left or right".into())),
                    };
                    Ok(Directive::QueryFolders { query: Query::FolderContext { pane } })
                }
                "place-availability" => {
                    let group_id = it.next().map(str::trim).filter(|group| !group.is_empty()).map(str::to_owned);
                    Ok(Directive::QueryFolders { query: Query::PlaceAvailability { group_id } })
                }
                "tree" => parse_tree_query(it.next().unwrap_or("")),
                "network-catalogue" => parse_network_catalogue(it.next().unwrap_or("").trim()),
                "connection-record" => parse_connection_record(it.next().unwrap_or("").trim()),
                "saved-search" => parse_saved_search(it.next().unwrap_or("").trim()),
                "recent-search" => parse_recent_search(it.next().unwrap_or("").trim()),
                "connection-attempt" => parse_connection_attempt(it.next().unwrap_or("").trim()),
                "connection-attempts" => parse_connection_attempts(it.next().unwrap_or("").trim()),
                "connection-attempt-subscribe" => {
                    parse_connection_attempt_subscribe(it.next().unwrap_or("").trim())
                }
                "discovery-status" => {
                    parse_discovery_status(it.next().unwrap_or("").trim())
                }
                "find-status" => parse_find_status(it.next().unwrap_or("").trim()),
                "find-skipped" => parse_find_skipped(it.next().unwrap_or("").trim()),
                "find-results" => parse_find_results(it.next().unwrap_or("").trim()),
                "find-preview" => parse_find_preview(it.next().unwrap_or("").trim()),
                "find" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(
                            "query find takes no pane (got trailing tokens)".into(),
                        ));
                    }
                    Ok(Directive::QueryFind)
                }
                "view" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(
                            "query view takes no pane (got trailing tokens)".into(),
                        ));
                    }
                    Ok(Directive::QueryView)
                }
                "quick-view" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(
                            "query quick-view takes no pane (got trailing tokens)".into(),
                        ));
                    }
                    Ok(Directive::QueryQuickView)
                }
                "tab-history" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(
                            "query tab-history takes no pane (got trailing tokens)".into(),
                        ));
                    }
                    Ok(Directive::QueryTabHistory)
                }
                "session" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(
                            "query session takes no pane (got trailing tokens)".into(),
                        ));
                    }
                    Ok(Directive::QuerySession)
                }
                "destination" => {
                    let mut args = it.next().unwrap_or("").trim().splitn(2, char::is_whitespace);
                    let pane = parse_pane(args.next().unwrap_or("").trim())?;
                    let row = args
                        .next()
                        .map(str::trim)
                        .filter(|row| !row.is_empty())
                        .map(str::to_string);
                    Ok(Directive::QueryDestination { pane, row })
                }
                "project-places" => {
                    let pane = parse_pane(it.next().unwrap_or("").trim())?;
                    Ok(Directive::QueryProjectPlaces { pane })
                }
                "git-revisions" | "git-stage-prompt" | "git-worktrees" => {
                    if !it.next().unwrap_or("").trim().is_empty() {
                        return Err(CliError::Msg(format!(
                            "query {sub} takes no arguments (got trailing tokens)"
                        )));
                    }
                    Ok(match sub {
                        "git-revisions" => Directive::QueryGitRevisions,
                        "git-stage-prompt" => Directive::QueryGitStagePrompt,
                        _ => Directive::QueryGitWorktrees,
                    })
                }
                "export" | "properties-route" | "shell-menu-route" | "window" | "pane-chrome" | "favorites-quick-menu" | "selection-summary" | "selection" | "cursor" | "path"
                | "listing-status" | "pending-cut" | "restore-previous" | "reconciliation" => {
                    let pane = parse_pane(it.next().unwrap_or("").trim())?;
                    Ok(match sub {
                        "export" => Directive::QueryExport { pane },
                        "properties-route" => Directive::QueryPropertiesRoute { pane },
                        "shell-menu-route" => Directive::QueryShellMenuRoute { pane },
                        "window" => Directive::QueryWindow { pane },
                        "pane-chrome" => Directive::QueryPaneChrome { pane },
                        "favorites-quick-menu" => Directive::QueryFavoritesQuickMenu { pane },
                        "selection-summary" => Directive::QuerySelectionSummary { pane },
                        "selection" => Directive::QuerySelection { pane },
                        "pending-cut" => Directive::QueryPendingCut { pane },
                        "restore-previous" => Directive::QueryRestorePrevious { pane },
                        "reconciliation" => Directive::QueryReconciliation { pane },
                        "cursor" => Directive::QueryCursor { pane },
                        "path" => Directive::QueryPath { pane },
                        "listing-status" => Directive::QueryListingStatus { pane },
                        _ => unreachable!("matched known query sub"),
                    })
                }
                other => Err(CliError::Msg(format!(
                    "unknown query `{other}` (expected `archive-index`, `export`, `properties-route`, `destination`, `window`, `tree`, `project-places`, `pane-chrome`, `favorites-quick-menu`, `selection-summary`, `selection`, `pending-cut`, `restore-previous`, `reconciliation`, `cursor`, `path`, `listing-status`, `locations`, `network-shares`, `network-catalogue`, `discovery-status`, `discovered-locations`, `connections`, `connection-record`, `connection-attempt`, `connection-attempts`, `connection-attempt-subscribe`, `hotlist`, `saved-searches`, `saved-search`, `recent-searches`, `recent-search`, `find`, `find-status`, `find-results`, `find-preview`, `view`, `quick-view`, `tab-history`, or `session`)"
                ))),
            }
        }
        other => Err(CliError::Msg(format!(
            "unknown directive `{other}` (expected `command`, `command-nowait`, `command-refused`, `query-api`, `wait-file-tool`, `wait-usage`, `wait-tree`, `wait-git-markers`, `exec`, `exec-nowait`, `exec-refused`, `compare-dirs`, `match-other-pane`, `select-same-extension`, `deselect-same-extension`, `navigate`, `wait`, `flush-session`, or `query`): {line:?}"
        ))),
    }
}

/// Every job the workspace's attached queue holds, through `Query::Jobs`.
///
/// Only [`run_workspace`] asks: the `queue` subcommands read the same surface
/// through [`QueueSession::ask`], one job at a time by id, because they were
/// given one to name. A scripted session names none — it dispatches `file.copy`
/// and the id is invented inside the handler — so the only way to find the work
/// it just started is to ask what is in the queue.
fn workspace_jobs(ws: &mut Workspace, ctx: &DispatchContext) -> Result<Vec<JobInfo>, CliError> {
    match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Jobs)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::Jobs(jobs) => Ok(jobs),
        other => unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}"),
    }
}

/// Whether a job will change again on its own.
///
/// The same three states [`QueueSession::wait_for_settled`] stops on, for the
/// same reason: `Paused` and `AwaitingDecision` never settle without the caller
/// doing something, and waiting forever on a job that is waiting for *you* is a
/// hang rather than a wait.
fn job_has_settled(info: &JobInfo) -> bool {
    info.state.is_terminal()
        || info.state == JobState::Paused
        || info.state == JobState::AwaitingDecision
}

struct WorkspaceQueueJob {
    info: JobInfo,
    waiting_for_speed_limit: bool,
    verification_bytes_read: u64,
}

fn wait_for_workspace_queue(
    mut poll: impl FnMut() -> Result<(Vec<WorkspaceQueueJob>, UndoState), CliError>,
    now: impl Fn() -> Instant,
    mut wait: impl FnMut(),
) -> Result<Vec<JobInfo>, CliError> {
    let mut deadline = now() + SESSION_COMPLETE_TIMEOUT;
    let mut previous_progress = std::collections::HashMap::new();
    loop {
        let (jobs, undo_state) = poll()?;
        let unsettled = jobs.iter().find(|job| !job_has_settled(&job.info));
        let all_terminal = jobs.iter().all(|job| job.info.state.is_terminal());
        if unsettled.is_none() && (!all_terminal || undo_state != UndoState::Busy) {
            return Ok(jobs.into_iter().map(|job| job.info).collect());
        }

        let mut progressed = false;
        for job in &jobs {
            let progress = job.info.progress;
            let previous = previous_progress.insert(
                job.info.id,
                (
                    progress.items_done,
                    progress.bytes_done,
                    job.verification_bytes_read,
                ),
            );
            progressed |= previous.is_some_and(|(items, bytes, verification)| {
                progress.items_done > items
                    || progress.bytes_done > bytes
                    || job.verification_bytes_read > verification
            });
        }
        let observed_at = now();
        if progressed || jobs.iter().any(|job| job.waiting_for_speed_limit) {
            deadline = observed_at + SESSION_COMPLETE_TIMEOUT;
        } else if observed_at >= deadline {
            let detail = unsettled
                .or_else(|| jobs.last())
                .map_or_else(String::new, |job| {
                    let info = &job.info;
                    format!(
                        " for {}, state={:?}, bytes={}/{}, waiting_for_speed_limit={}",
                        info.id,
                        info.state,
                        info.progress.bytes_done,
                        info.progress.bytes_total,
                        job.waiting_for_speed_limit,
                    )
                });
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} without progress waiting for the queued \
                 file operation to finish{detail}; undo={undo_state:?}"
            )));
        }
        wait();
    }
}

/// Wait for every job the scripted session has queued to stop moving, and stop
/// the session if any of them ended badly.
///
/// A `file.*` dispatch returns as soon as the job is *queued*, so without this
/// the very next `query window` would race the copy it was written to observe.
/// Waiting here is what makes a script's directives read in the order they were
/// written.
///
/// The refusal half matters more than it looks. The `file.*` handlers submit
/// under `ConflictPolicy::Ask` — right for the interactive frontend they exist
/// for, and impossible for a script, which has nobody to ask. So a collision
/// parks the job forever, and a session that merely waited would hang until the
/// deadline and then blame the clock. Treating a parked job as settled-and-bad
/// turns it into an immediate non-zero exit that names the collision.
///
/// `reported_through` is the highest job id whose clean-but-noteworthy outcome
/// has already been printed. This runs after *every* directive and re-reads the
/// whole queue each time — `Query::Jobs` is the only way to find a job whose id
/// was invented inside a handler — so without the watermark a job that skipped
/// an item would reprint its line once per subsequent directive. Ids are minted
/// in ascending order by one engine, so "above the last one reported" is exactly
/// "not yet reported". No script can reach that line today (`Ask` parks rather
/// than skips, and this session has no resolve directive), which is why this is
/// a watermark rather than a fix to a visible bug: the branch exists, and it
/// should not start lying the day a policy flag reaches it.
fn settle_workspace_queue(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    reported_through: &mut Option<JobId>,
) -> Result<(), CliError> {
    let jobs = wait_for_workspace_queue(
        || {
            let jobs = workspace_jobs(ws, ctx)?;
            let undo_state = match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Undo)
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?
            {
                QueryResult::Undo(info) => info.state,
                other => {
                    unreachable!("Query::Undo always answers with QueryResult::Undo, got {other:?}")
                }
            };
            let jobs = jobs
                .into_iter()
                .map(|info| {
                    let observation = ws
                        .engine()
                        .filter(|_| info.state == JobState::Running && info.transfer.is_some())
                        .and_then(|engine| engine.observation(info.id));
                    WorkspaceQueueJob {
                        info,
                        waiting_for_speed_limit: observation
                            .as_ref()
                            .is_some_and(|observation| observation.waiting_for_speed_limit),
                        verification_bytes_read: observation
                            .and_then(|observation| observation.current_item)
                            .and_then(|item| item.verification)
                            .map_or(0, |verification| verification.bytes_read),
                    }
                })
                .collect();
            Ok((jobs, undo_state))
        },
        Instant::now,
        || std::thread::sleep(WAIT_SLEEP_TICK),
    )?;

    for info in &jobs {
        if info.is_clean_outcome() {
            if info.skipped > 0 && reported_through.is_none_or(|through| info.id > through) {
                eprintln!("{} skipped {} item(s)", info.id, info.skipped);
            }
            continue;
        }
        let mut detail = format!("{} ({}) ended {:?}", info.id, info.verb, info.state);
        let window = match handle_query(
            Some(ws),
            &ctx.registry,
            &ctx.keymap,
            Query::JobErrors {
                job: info.id,
                offset: 0,
                len: SETTLE_FAILURE_WINDOW,
            },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
        {
            QueryResult::JobErrors(window) => window,
            other => unreachable!(
                "Query::JobErrors always answers with QueryResult::JobErrors, got {other:?}"
            ),
        };
        for failure in &window.errors {
            detail.push_str(&format!(
                "\n  {}: {}",
                failure.path.as_str(),
                failure.reason
            ));
        }
        if window.total > window.errors.len() as u64 {
            detail.push_str(&format!(
                "\n  … and {} more",
                window.total - window.errors.len() as u64
            ));
        }
        if info.state == JobState::AwaitingDecision {
            detail.push_str(parked_script_hint(info));
        }
        return Err(CliError::Msg(detail));
    }
    // Reached only when every job settled cleanly, so everything now in the
    // queue has had whatever it had to say said.
    *reported_through = jobs.iter().map(|info| info.id).max().or(*reported_through);
    Ok(())
}

/// Why a scripted session cannot finish a parked job, in the words of the question it parked on.
fn parked_script_hint(info: &JobInfo) -> &'static str {
    if matches!(
        info.decisions,
        Some(quickthorn_api::ParkedDecisions::ReadOnly(_))
    ) {
        "\n  a keystroke's permanent delete asks about a read-only item, and a script has \
         nobody to ask — answer it with `quickthorn-cli queue resolve-read-only`, or use \
         `quickthorn-cli delete --delete-read-only`"
    } else {
        "\n  a keystroke's file operation asks about a collision, and a script \
         has nobody to ask — copy into an empty destination, or use \
         `quickthorn-cli copy --on-conflict`"
    }
}

/// `tab`'s window through `Query::ListWindow`, resolved via
/// [`active_tab_id`] first — the shared read every `query` directive in
/// [`run_workspace`] builds on.
fn window_for_pane(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<WindowResult, CliError> {
    let tab = active_tab_id(ws, ctx, pane)?;
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ListWindow {
            tab,
            offset: 0,
            len: u32::MAX,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match result {
        QueryResult::Window(window) => Ok(window),
        other => {
            unreachable!("Query::ListWindow always answers with QueryResult::Window, got {other:?}")
        }
    }
}

/// Active tab path for `pane` through `Query::Workspace` — same wire surface
/// as [`active_tab_id`], so a headless script can assert `locations.open`
/// moved the pane without reaching into `Workspace` internals.
fn path_for_pane(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::Workspace(snapshot) => snapshot,
        other => unreachable!(
            "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
        ),
    };
    let column = match pane {
        PaneSide::Left => &snapshot.left,
        PaneSide::Right => &snapshot.right,
    };
    let tab = column
        .tabs
        .iter()
        .find(|t| t.tab == column.active_tab)
        .ok_or_else(|| CliError::Msg("active tab missing from workspace snapshot".into()))?;
    tab.path
        .as_ref()
        .map(|path| path.as_str().to_owned())
        .ok_or_else(|| CliError::Msg("this query requires a file route".into()))
}

fn format_route(route: &quickthorn_api::PaneRoute) -> String {
    match route {
        quickthorn_api::PaneRoute::File { path, .. } => path.as_str().to_owned(),
        quickthorn_api::PaneRoute::GitRevision {
            requested_ref,
            short_oid,
            relative_path,
            ..
        } => {
            if relative_path.is_empty() {
                format!("GitRevision({requested_ref}@{short_oid})")
            } else {
                format!("GitRevision({requested_ref}@{short_oid}:{relative_path})")
            }
        }
        quickthorn_api::PaneRoute::Network { .. } => "Network".into(),
        quickthorn_api::PaneRoute::Server { host, .. } => format!("Server: {host}"),
        quickthorn_api::PaneRoute::Unavailable { path, cause, .. } => {
            format!("Unavailable ({cause:?}): {}", path.as_str())
        }
        quickthorn_api::PaneRoute::Trash { .. } => "Trash".into(),
    }
}

/// Active-tab back/forward stacks through [`Query::TabHistory`].
fn format_tab_history(ws: &mut Workspace, ctx: &DispatchContext) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::TabHistory)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let history = match result {
        QueryResult::TabHistory(history) => history,
        other => unreachable!(
            "Query::TabHistory always answers with QueryResult::TabHistory, got {other:?}"
        ),
    };
    let mut out = String::new();
    if history.back.is_empty() {
        out.push_str("back: (none)\n");
    } else {
        for path in &history.back {
            out.push_str(&format!("back: {}\n", format_route(path)));
        }
    }
    if history.forward.is_empty() {
        out.push_str("forward: (none)\n");
    } else {
        for path in &history.forward {
            out.push_str(&format!("forward: {}\n", format_route(path)));
        }
    }
    Ok(out)
}

/// Workspace session snapshot through [`Query::Session`].
fn format_session_route(route: &quickthorn_api::PaneRoute) -> String {
    match route {
        quickthorn_api::PaneRoute::File { path, .. } => path.as_str().to_owned(),
        quickthorn_api::PaneRoute::GitRevision {
            commit_oid,
            requested_ref,
            relative_path,
            ..
        } => {
            format!("GitRevision(ref={requested_ref}, commit={commit_oid}, rel={relative_path:?})")
        }
        quickthorn_api::PaneRoute::Network {
            view,
            filter,
            cursor,
        } => format!("Network({view:?}, filter={filter:?}, cursor={cursor:?})"),
        quickthorn_api::PaneRoute::Server {
            host,
            filter,
            cursor,
        } => format!("Server({host}, filter={filter:?}, cursor={cursor:?})"),
        quickthorn_api::PaneRoute::Unavailable {
            path,
            remote,
            cause,
            has_cached_context,
        } => format!(
            "Unavailable({}, remote={remote:?}, cause={cause:?}, cached={has_cached_context})",
            path.as_str()
        ),
        quickthorn_api::PaneRoute::Trash { filter, cursor } => {
            format!("Trash(filter={filter:?}, cursor={cursor:?})")
        }
    }
}

fn format_session(ws: &mut Workspace, ctx: &DispatchContext) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Session)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::Session(snapshot) => snapshot,
        other => {
            unreachable!("Query::Session always answers with QueryResult::Session, got {other:?}")
        }
    };
    let mut out = String::new();
    out.push_str(&format!(
        "session: active_side={}\n",
        match snapshot.active_side {
            PaneSide::Left => "left",
            PaneSide::Right => "right",
        }
    ));
    out.push_str(&format!(
        "session: quick_view={}\n",
        snapshot.quick_view_enabled
    ));
    for (label, pane) in [("left", &snapshot.left), ("right", &snapshot.right)] {
        out.push_str(&format!(
            "session: {label} active_tab={}\n",
            pane.active_tab
        ));
        for (i, tab) in pane.tabs.iter().enumerate() {
            let cursor = tab.cursor_name.as_deref().unwrap_or("(none)");
            let selected = if tab.selected_names.is_empty() {
                "(none)".to_owned()
            } else {
                tab.selected_names.join(",")
            };
            out.push_str(&format!(
                "session: {label} tab[{i}] path={} cursor={cursor} selected={selected}\n",
                format_session_route(&tab.route)
            ));
            if tab.history_back.is_empty() {
                out.push_str(&format!("session: {label} tab[{i}] history_back=(none)\n"));
            } else {
                for path in &tab.history_back {
                    out.push_str(&format!(
                        "session: {label} tab[{i}] history_back={}\n",
                        format_session_route(path)
                    ));
                }
            }
            if tab.history_forward.is_empty() {
                out.push_str(&format!(
                    "session: {label} tab[{i}] history_forward=(none)\n"
                ));
            } else {
                for path in &tab.history_forward {
                    out.push_str(&format!(
                        "session: {label} tab[{i}] history_forward={}\n",
                        format_session_route(path)
                    ));
                }
            }
        }
    }
    Ok(out)
}

fn format_location_kind(kind: quickthorn_core::LocationKind) -> &'static str {
    match kind {
        quickthorn_core::LocationKind::System => "system",
        quickthorn_core::LocationKind::Local => "local",
        quickthorn_core::LocationKind::Network => "network",
        quickthorn_core::LocationKind::Remote => "remote",
        quickthorn_core::LocationKind::Managed => "managed",
        quickthorn_core::LocationKind::GitWorktree => "git-worktree",
    }
}

fn json_record(prefix: &str, value: &impl serde::Serialize) -> Result<String, CliError> {
    let payload = serde_json::to_string(value)
        .map_err(|error| CliError::Msg(format!("could not serialize {prefix} record: {error}")))?;
    Ok(format!("{prefix}: {payload}\n"))
}

fn format_pane_chrome(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<String, CliError> {
    let tab = active_tab_id(ws, ctx, pane)?;
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::PaneChrome { tab },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let chrome = match result {
        QueryResult::PaneChrome(chrome) => chrome,
        other => unreachable!(
            "Query::PaneChrome always answers with QueryResult::PaneChrome, got {other:?}"
        ),
    };
    let pane = match pane {
        PaneSide::Left => "left",
        PaneSide::Right => "right",
    };
    let mut record = serde_json::json!({
            "pane": pane,
            "path": chrome.path,
            "provider_kind": chrome.provider_kind,
            "provider_label": chrome.provider_label,
            "sort_key": chrome.sort_key,
            "sort_direction": chrome.sort_direction,
            "filter": chrome.filter,
            "breadcrumbs": chrome.breadcrumbs,
            "saved_folder": chrome.saved_folder,
    });
    if let Some(capacity) = chrome.capacity {
        record["capacity"] = serde_json::json!(capacity);
    }
    if let Some(git_revision) = chrome.git_revision {
        record["git_revision"] = serde_json::json!(git_revision);
    }
    json_record("pane-chrome", &record)
}

fn format_selection_summary(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    pane: PaneSide,
) -> Result<String, CliError> {
    let tab = active_tab_id(ws, ctx, pane)?;
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::SelectionSummary { tab },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let summary = match result {
        QueryResult::SelectionSummary(summary) => summary,
        other => unreachable!(
            "Query::SelectionSummary always answers with QueryResult::SelectionSummary, got {other:?}"
        ),
    };
    let pane = match pane {
        PaneSide::Left => "left",
        PaneSide::Right => "right",
    };
    json_record(
        "selection-summary",
        &serde_json::json!({
            "pane": pane,
            "selected_count": summary.selected_count,
            "hidden_selected_count": summary.hidden_selected_count,
            "known_bytes": summary.known_bytes,
            "unknown_size_count": summary.unknown_size_count,
            "revision": summary.revision,
        }),
    )
}

/// The result DTO a mutating `exec` answers with, when it answers one at all.
///
/// Favorites return the committed revision, stable ID and session Undo token.
/// `connections.create` and
/// `.update` answer with unit (`Ok(())`), not the persisted record — a store
/// assigned id is read back with `query connection-record <id>` (see
/// [`format_connection_record`]), so there is no `QueryResult::ConnectionRecord`
/// arm to print here.
fn format_exec_result(result: &QueryResult) -> Result<String, CliError> {
    match result {
        QueryResult::ContextScope(scope) => json_record("context-scope", scope),
        QueryResult::FavoriteMutation(result) => json_record("favorite-mutation", result),
        QueryResult::FavoriteRelocation(result) => json_record("favorite-relocation", result),
        QueryResult::FavoritesImportStarted(result) => {
            json_record("favorites-import-started", result)
        }
        QueryResult::FavoritesImportPreview(result) => {
            json_record("favorites-import-preview", result)
        }
        QueryResult::FavoritesImportConnectionMatches(result) => {
            json_record("favorites-import-connection-matches", result)
        }
        QueryResult::FavoritesImportApplied(result) => {
            json_record("favorites-import-applied", result)
        }
        QueryResult::FavoritesImportCancelled(result) => {
            json_record("favorites-import-cancelled", result)
        }
        QueryResult::FavoritesExported(result) => json_record("favorites-exported", result),
        QueryResult::FavoriteTargetResolution(result) => {
            json_record("favorite-target-resolution", result)
        }
        QueryResult::FolderDestination(result) => json_record("folder-destination", result),
        QueryResult::TransferDestination(result) => json_record("transfer-destination", result),
        QueryResult::FolderOpen(result) => json_record("folder-open", result),
        QueryResult::MissingFolderCreation(result) => {
            json_record("missing-folder-creation", result)
        }
        QueryResult::FolderCompletion(result) => json_record("folder-completion", result),
        QueryResult::RecentFoldersCleared(result) => json_record("recent-folders-cleared", result),
        QueryResult::FolderQuickMenu(result) => json_record("folder-quick-menu", result),
        // Place answers carry per-side and per-entry outcomes (a pending remote
        // side is `pending_connection`, never `opened`), tab IDs, the
        // not-attempted count and the Undo-open receipt flag.
        QueryResult::PairOpen(result) => json_record("pair-open", result),
        QueryResult::GroupOpen(result) => json_record("group-open", result),
        QueryResult::GroupOpenStatus(result) => json_record("group-open-status", result),
        QueryResult::UndoOpen(result) => json_record("undo-open", result),
        QueryResult::GitIndexOutcome(outcome) => json_record("git-index", outcome),
        QueryResult::GitWorktreeOpened(outcome) => json_record("git-worktree-opened", outcome),
        QueryResult::Revealed { .. } => json_record("revealed", &revealed_fields(result)?),
        _ => Ok(String::new()),
    }
}

/// The fields of a [`QueryResult::Revealed`] reply, shaped as the API
/// serializes them (`missing` only when the walk-up applied).
fn revealed_fields(result: &QueryResult) -> Result<serde_json::Value, CliError> {
    let mut value = serde_json::to_value(result)
        .map_err(|error| CliError::Msg(format!("encode reveal JSON: {error}")))?;
    value
        .get_mut("Revealed")
        .map(serde_json::Value::take)
        .ok_or_else(|| CliError::Msg("expected a Revealed reply".to_owned()))
}

/// A `queue reveal` refusal as one plain sentence; other errors keep the
/// usual API rendering.
fn reveal_refusal(job: JobId, which: RevealWhich, error: CliApiError) -> CliError {
    let reason = match error.kind {
        ApiErrorKind::UnknownJob => "it is not in history".to_owned(),
        ApiErrorKind::NothingToReveal => match which {
            RevealWhich::Source => "it has no source".to_owned(),
            RevealWhich::Destination => "it has no destination".to_owned(),
        },
        ApiErrorKind::RevealUnavailable => escape_cli_controls(&error.reason),
        _ => return CliError::Api(error),
    };
    CliError::Msg(format!("{job} cannot be revealed: {reason}"))
}

fn format_connections(ws: &mut Workspace, ctx: &DispatchContext) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Connections)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let infos = match result {
        QueryResult::Connections(infos) => infos,
        other => unreachable!(
            "Query::Connections always answers with QueryResult::Connections, got {other:?}"
        ),
    };
    let mut out = String::new();
    for info in &infos {
        out.push_str(&json_record("connection", info)?);
    }
    Ok(out)
}

/// One saved record addressed by its stable id through
/// [`Query::ConnectionRecord`].
///
/// `None` is a successful "no such record" (see that query's doc comment), so
/// absence prints `(none)` rather than failing a script that asks about a
/// record it just forgot — the same shape `query job` uses for an evicted job.
fn format_connection_record(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    id: &str,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ConnectionRecord { id: id.to_owned() },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let record = match result {
        QueryResult::ConnectionRecord(record) => record,
        other => unreachable!(
            "Query::ConnectionRecord always answers with QueryResult::ConnectionRecord, got \
             {other:?}"
        ),
    };
    match record {
        Some(info) => json_record("connection", &info),
        None => Ok("connection: (none)\n".to_owned()),
    }
}

/// One bounded attempt page — or the `ReAnchor` answer — as one JSON line.
fn format_connection_attempts(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    query: quickthorn_api::ConnectionAttemptWindow,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ConnectionAttempts { query },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let attempts = match result {
        QueryResult::ConnectionAttempts(attempts) => attempts,
        other => unreachable!(
            "Query::ConnectionAttempts always answers with QueryResult::ConnectionAttempts, got \
             {other:?}"
        ),
    };
    json_record("connection-attempts", &attempts)
}

/// One attempt by its caller-named id.
///
/// `(none)` is a normal polling outcome — settled and evicted, or never
/// admitted — not a failed transport, exactly as [`Query::ConnectionAttempt`]
/// documents.
fn format_connection_attempt(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    attempt: u64,
    generation: Option<u64>,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ConnectionAttempt {
            attempt,
            generation,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::ConnectionAttempt(snapshot) => snapshot,
        other => unreachable!(
            "Query::ConnectionAttempt always answers with QueryResult::ConnectionAttempt, got \
             {other:?}"
        ),
    };
    match snapshot {
        Some(snapshot) => json_record("connection-attempt", &snapshot),
        None => Ok("connection-attempt: (none)\n".to_owned()),
    }
}

/// Subscribe one more anonymous observer to a pending attempt's shared
/// transport, answering how many subscribers it now serves.
fn format_connection_attempt_subscribe(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    attempt: u64,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::ConnectionAttemptSubscribe { attempt },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let subscribers = match result {
        QueryResult::ConnectionAttemptSubscribers { subscribers } => subscribers,
        other => unreachable!(
            "Query::ConnectionAttemptSubscribe always answers with \
             QueryResult::ConnectionAttemptSubscribers, got {other:?}"
        ),
    };
    json_record(
        "connection-attempt-subscribers",
        &serde_json::json!({ "attempt": attempt, "subscribers": subscribers }),
    )
}

/// Persisted directory shortcuts through [`Query::Hotlist`]. JSON records
/// keep names and paths exact even when either contains spaces or punctuation.
fn format_hotlist(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    query: Query,
) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, query)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let entries = match result {
        QueryResult::Hotlist(entries) => entries,
        other => {
            unreachable!("Query::Hotlist always answers with QueryResult::Hotlist, got {other:?}")
        }
    };
    json_record("hotlist", &entries)
}

/// Locations registry through [`Query::Locations`] — same wire as desktop.
fn format_locations(ws: &mut Workspace, ctx: &DispatchContext) -> Result<String, CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::Locations)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let infos = match result {
        QueryResult::Locations(infos) => infos,
        other => unreachable!(
            "Query::Locations always answers with QueryResult::Locations, got {other:?}"
        ),
    };
    let mut out = String::new();
    for loc in &infos {
        out.push_str(&json_record("location", loc)?);
    }
    Ok(out)
}

/// Latest cached discovery snapshot through the same bounded wire query used
/// by frontends. Candidate and error records coexist on partial failure.
fn format_discovered_locations(
    ws: &mut Workspace,
    ctx: &DispatchContext,
) -> Result<String, CliError> {
    let result = handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::DiscoveredLocations,
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::DiscoveredLocations(snapshot) => snapshot,
        other => unreachable!(
            "Query::DiscoveredLocations always answers with QueryResult::DiscoveredLocations, got {other:?}"
        ),
    };
    let mut out = String::new();
    for candidate in &snapshot.candidates {
        out.push_str(&json_record("discovered-location", candidate)?);
    }
    for error in &snapshot.errors {
        out.push_str(&json_record("discovery-error", error)?);
    }
    Ok(out)
}

/// One Location line (e.g. after `connections connect` or `smb-assist --open`).
/// Field values are space-free by convention in fixtures; roots may still
/// contain spaces and are therefore last.
fn format_location_line(loc: &quickthorn_core::Location) -> String {
    format!(
        "location: id={} kind={} label={} root={}\n",
        loc.id,
        format_location_kind(loc.kind),
        loc.label,
        loc.root.display()
    )
}

/// Run a scripted `quickthorn-cli workspace --root <DIR>` session (Tasks 8.1-8.3):
/// open one real [`Workspace`] with both panes' initial tab at `root`, then
/// read newline-delimited directives from `input` against it, one line at a
/// time, printing as each query runs:
///
/// - `exec <command-id>` / `exec <command-id> <json>` — dispatch a
///   registered command through `Command::Execute`. On success, waits
///   (bounded) for every currently open tab to finish enumerating before the
///   next directive runs, so a `query` right after (e.g. after `nav.enter`
///   or `tab.new`) never races a still-landing enumeration.
/// - `exec-nowait <command-id>` — same dispatch, but skips the listing wait
///   (and queue settle). Used with `query listing-status` / `query window`
///   to prove mid-hang queries stay non-blocking under `--hang-list`.
/// - `exec-refused <command-id> [<json>]` — dispatch a command the script
///   expects core to refuse: the refusal is printed as
///   `refused: {"id":…,"error":…}` (the error text names the typed kind) and
///   the script continues, so a following `query` can show the refusal left
///   state alone. A command that is accepted fails the script.
/// - `navigate <JSON-encoded VPathRepr string>` — dispatch typed
///   [`Command::Navigate`] and wait for its listing to complete.
/// - `wait` — block until every open tab's listing is `complete` and any F3
///   or quick-view background search has settled.
/// - `query window <pane>` — one `name\tsize` line per content entry
///   (`Row.size`; directories stay `0` until `select.toggle_size` lands a
///   recursive total). The parent entry, when present, is `name\tsize\tparent`
///   (the real row is `..\t0\tparent`). Followed by `window: <json>`
///   containing exact `total`, `offset`,
///   `row_count`, and `complete` facts from that same fresh [`WindowResult`].
///   One-shot `ls` still prints names only.
/// - `query pane-chrome <pane>` — one `pane-chrome: <json>` record containing
///   side/provider/path/sort/filter/saved-folder state and the typed breadcrumb array for the
///   internally resolved active opaque tab. Chrome has no listing rows/total.
/// - `query favorites-quick-menu <pane>` — one `folder-quick-menu: <json>` record
///   from a single capture of the named pane and tab, without changing active side.
/// - `query selection-summary <pane>` — one `selection-summary: <json>` record
///   of bounded counts/bytes/revision for the pane's active tab. Never names
///   or ids.
/// - `query selection <pane>` — `selection: <name> <name> …` sorted, or
///   `selection: (none)`.
/// - `query cursor <pane>` — `cursor: <name>`, or `cursor: (none)` when
///   absent (unset, or filtered out of the active view).
/// - `query path <pane>` — `path: <vpath>` for the pane's active tab.
/// - `query listing-status <pane>` — `enumeration_phase:` / `listing_error:`
///   from the pane's active window (Slow / Failed / ListingTimeout, …).
/// - `query locations` — one `location: <json>` [`quickthorn_api::LocationInfo`]
///   DTO per Location via [`Query::Locations`] (not the discarding
///   `locations.list` handler).
/// - `query connections` — one `connection: <json>` non-secret
///   [`quickthorn_api::ConnectionInfo`] DTO per saved connection, including separate
///   credential presence / connected / availability facts and the shared
///   mounted-Location id.
/// - `query find` — one full VPath per line from the active find session via
///   [`Query::Find`]; errors when no session is active.
///   After `exec find.start`, the session waits for find completion before
///   the next directive (same budget as listing wait).
/// - `query find-status [--session N]` — one `find-status: <json>`
///   [`quickthorn_api::FindStatus`] (session, counts, phase, typed `outcome`,
///   submitted criteria; never hit rows) via [`Query::FindStatus`]; naming a
///   replaced `--session` fails with `StaleFindSession`.
/// - `query find-skipped [--session N] [--offset N] [--len N]` — one
///   `find-skipped: <json>` [`quickthorn_api::FindSkippedPage`]: skipped entries
///   with typed reasons (unreadable, invalid encoding, binary, over limit,
///   unknown metadata, listing failed, root failed), paged (≤ 200 per page,
///   ≤ 10 000 retained) via [`Query::FindSkipped`].
/// - `query find-results [--session N] [--view G] [--offset N] [--len N]` —
///   one `find-results: <json>` [`quickthorn_api::FindResultsPage`]: a page of the
///   session's refined view (`exec find.refine {"filter":…,"sort":…,
///   "descending":…}`), each hit with its stable id, plus filtered and
///   collected counts, the view generation and the result cursor, via
///   [`Query::FindResults`] (default 50 rows, at most 500). Nothing is
///   walked again. `exec find.set_cursor {"session":S,"hit":H}` and
///   `exec find.jump {"session":S,"hit":H}` act on a hit by id.
/// - `query find-preview --session S --hit H` — one `find-preview: <json>`
///   [`quickthorn_api::FindPreview`]: the hit's bounded text context (at most
///   [`quickthorn_api::FIND_PREVIEW_SCAN_MAX_BYTES`] read; the first content match's
///   line with context lines and spans), whether the file changed since the
///   search, or why it has no text; via [`Query::FindPreview`].
/// - `query view` — text / hex / image meta from the active viewer session via
///   [`Query::View`] (uses the offset last set by `exec view.goto`, default 0;
///   window length 50)
/// - `query quick-view` — same shapes from the quick-view preview session via
///   [`Query::QuickView`] (offset 0; window length 50); errors when quick view
///   has no preview
/// - `query tab-history` — active tab back/forward stacks via
///   [`Query::TabHistory`] (`back: <path>` / `forward: <path>` per entry, or
///   `(none)` when empty)
/// - `query hotlist [JSON paging fields]` — one bounded typed `hotlist:` page
///   with stable IDs, typed targets and revision from [`Query::Hotlist`]
/// - `[query] edit-sessions [--json]` — current editor copies from
///   [`Query::EditSessions`], stored in `edit-sessions/` beside the settings file.
/// - `edit-session-sync <id> [--force]` settles the write-back job before the
///   next directive. `edit-session-discard <id>` drops local changes;
///   `edit-session-close <id> [--force]` removes the private copy.
///   `invoke edit_session.<action> {"id": …}` uses the same dispatch as `exec`.
///
/// Optional `drives_fixture` injects a JSON drive probe (see
/// [`load_drives_fixture`]) so locations list/open can be proven without a
/// real NAS.
///
/// Optional `hang_list` (`dev-fixtures`) opens a FakeVfs workspace whose named
/// subdirectory hangs inside `list` — product-loop proof for listing deadlines
/// without a real network mount.
///
/// Optional `sftp` defaults (`--sftp-*` / `QUICKTHORN_SFTP_*`) are merged into
/// `exec locations.connect` when the directive omits fields — so a fixture
/// product loop can `export QUICKTHORN_SFTP_HOST=…` and run
/// `exec locations.connect` with no JSON. Host-key defaults are also merged
/// into `exec connections.connect`. Connections always attach a store
/// (`--connections-store PATH` or default `data_dir()/connections.toml`) and
/// may run auto-reconnect unless `--no-auto-reconnect`.
///
/// Every directive goes through `quickthorn_core::dispatch` (`Command::Execute`,
/// `Query::Workspace`, `Query::ListWindow`) — see [`active_tab_id`] for why
/// even a per-pane "the active tab" lookup is resolved through
/// `Query::Workspace` rather than reaching into `Workspace` internals. A
/// failing directive (an unknown command id, an unwired command, an
/// out-of-range `cursor.to`, …) stops the session immediately and returns
/// the [`describe_api_error`]-formatted [`ApiError`] as this process's
/// error — exit non-zero, naming the offending target.
///
/// # Why this session has a queue (FINDING-11)
///
/// The six `file.*` commands — `F5`, `F6`, `Shift+F6`, `F7`, `F8`/`Delete`
/// (`file.trash`), and `Shift+Delete` (`file.delete_permanent`) — are
/// registered, bound, and dispatch through this exact `exec` grammar like
/// every other command. They submit to the workspace's attached engine, and
/// this session used to attach none, so every one of them failed with
/// `NoEngine`: the one code path that decides *which files a keystroke acts on*
/// had no driver anywhere in the repository. The desktop shell refuses file
/// operations by design until Phase 3B's queue UI, which left nothing at all.
///
/// P2 is that a headless-core capability nothing can drive is not finished, so
/// the session opens one. The queue lives only for this process, exactly as
/// `mkdir`/`delete`/`rename` do when nobody passes `--queue`: a script's whole
/// interest is what ends up on the filesystem, and a journal that outlived the
/// run would have nobody to resume it. Its provider comes from
/// [`open_engine`], the same construction every queue subcommand uses.
///
/// Adding it changes nothing for a script that does not dispatch a file
/// operation: the grammar is unchanged, the queue starts empty, and
/// [`settle_workspace_queue`] returns immediately when there is nothing in it.
pub fn run_workspace(
    root: &Path,
    drives_fixture: Option<&Path>,
    hang_list: Option<&str>,
    sftp: &SftpConnectDefaults,
    connections: &WorkspaceConnectionsOptions,
    input: impl BufRead,
) -> Result<(), CliError> {
    run_workspace_with_queue(
        root,
        None,
        drives_fixture,
        &WorkspaceFixtures::default(),
        hang_list,
        sftp,
        connections,
        input,
    )
}

/// Injectable stores and fixture seams for a scripted workspace session.
///
/// Omitting network fixtures leaves the native OS services in place.
/// The suggestions store uses the shared core default when not overridden.
#[derive(Debug, Clone, Default, Args)]
pub struct WorkspaceFixtures {
    /// Managed settings directory for this workspace (defaults to Quickthorn's data directory).
    #[arg(long = "managed-config-dir", value_name = "DIR")]
    pub managed_config: Option<PathBuf>,
    /// Suggestions TOML path; defaults to the shared core resolver.
    #[arg(long, value_name = "PATH")]
    pub suggestions_store: Option<PathBuf>,
    /// Inject the UTC calendar day for deterministic product loops.
    #[cfg(feature = "dev-fixtures")]
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = suggestions::parse_today)]
    pub today: Option<i64>,
    /// Inject the client's local calendar date for dynamic targets, independently of --today (UTC suggestions).
    #[cfg(feature = "dev-fixtures")]
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = dynamic_cli::parse_local_date)]
    pub fixed_local_date: Option<quickthorn_core::LocalDate>,
    /// JSON system name-index fixture for scripted Find searches.
    #[cfg(feature = "dev-fixtures")]
    #[arg(long = "name-index-fixture", value_name = "FILE")]
    pub name_index: Option<PathBuf>,
    /// JSON SMB browse fixture (`{"host": ["Share", …]}`) injected as the
    /// workspace SMB service, so `locations.browse_shares` can be proven
    /// without a real server. Omitted → the native OS service. See
    /// [`load_smb_fixture`].
    #[arg(long = "smb-fixture", value_name = "FILE")]
    pub smb: Option<PathBuf>,
    /// JSON discovery fixture (`FakeDiscovery`, the same file
    /// `locations discover --discovery-fixture` takes) injected as the
    /// workspace discovery probe. Omitted → native multicast.
    #[arg(long = "discovery-fixture", value_name = "FILE")]
    pub discovery: Option<PathBuf>,
    /// Directory for the file-backed credential fixture. Its
    /// `credentials.json` names every stored account (never a secret), so a
    /// product loop can assert the keychain half of an attempt. Making that
    /// `credentials.json` path a *directory* models a refused OS keychain
    /// portably — a read-only directory would not, since Windows does not
    /// enforce the read-only attribute on directory contents. Implies
    /// `--fake-credentials`.
    #[arg(long, value_name = "DIR")]
    pub credential: Option<PathBuf>,
    /// Directory for the scripted system-opener fixture. Its `invoked` file
    /// records the exact mount argv each OS mount attempt was handed, and an
    /// invoke parks until `<DIR>/release` exists — so a product loop can cancel
    /// the intent while the mount is genuinely still in flight.
    #[arg(long, value_name = "DIR")]
    pub opener: Option<PathBuf>,
}

macro_rules! dispatch_releasing_project_probe {
    ($ws:ident, $ctx:expr, $command:expr, $settle:expr, $groups:ident) => {{
        let command = $command;
        if let Some(ticket) = dynamic_cli::project_open_ticket(&mut $ws, &$ctx.registry, &command)
            .map_err(|error| CliError::Msg(describe_api_error(&error)))?
        {
            let probed = ticket.probe();
            finish_project_folder_open(&mut $ws, probed, $settle)
        } else {
            match $groups.execute(&mut $ws, &$ctx, command, $settle)? {
                WorkspaceCommandRun::Finished(result) => {
                    result.map(|result| result.map(|result| *result))
                }
                WorkspaceCommandRun::ProjectPlace {
                    ticket,
                    wait_folders,
                } => {
                    let probed = ticket.probe();
                    finish_project_folder_open(&mut $ws, probed, wait_folders)
                }
            }
        }
    }};
}

fn print_workspace_api_query(
    ws: &mut Workspace,
    ctx: &DispatchContext,
    query: Query,
) -> Result<(), CliError> {
    let result = handle_query(Some(ws), &ctx.registry, &ctx.keymap, query)
        .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
    print!("{}", json_record("result", &result)?);
    Ok(())
}

/// [`run_workspace`] with an optional durable operation queue.
#[allow(clippy::too_many_arguments)]
pub fn run_workspace_with_queue(
    root: &Path,
    queue: Option<&Path>,
    drives_fixture: Option<&Path>,
    fixtures: &WorkspaceFixtures,
    hang_list: Option<&str>,
    sftp: &SftpConnectDefaults,
    connections: &WorkspaceConnectionsOptions,
    input: impl BufRead,
) -> Result<(), CliError> {
    // Bound BEFORE the workspace, and therefore dropped after it: locals drop
    // in reverse declaration order, and `ws` owns the `Arc<Engine>` whose
    // journal holds an open file inside this directory and whose `Drop` lets
    // workers finish the item they are on. Removing the directory first is
    // invisible on Linux, where an unlink against an open inode succeeds — and
    // on Windows it is a sharing violation that `TempDir::drop` swallows,
    // leaking a queue directory into `%TEMP%` on every invocation.
    // `QueueSession` orders its fields for the same reason (`ws` first,
    // `_ephemeral` last).
    let ephemeral_queue = match queue {
        Some(_) => None,
        None => Some(ephemeral_queue_dir()?),
    };
    let queue_dir = match (queue, ephemeral_queue.as_ref()) {
        (Some(queue), _) => queue,
        (None, Some(queue)) => queue.path(),
        (None, None) => {
            return Err(CliError::Msg(
                "workspace has neither a named nor temporary queue".to_owned(),
            ))
        }
    };
    let drives = match drives_fixture {
        Some(path) => load_drives_fixture(path)?,
        None => DriveCache::native(),
    };
    let session_store = connections
        .session_store
        .clone()
        .map(quickthorn_core::SessionStore::at);
    // Resolved BEFORE the workspace opens: `apply_workspace_connections`
    // attaches this same store below, and the keymap must be composed from
    // it rather than from the platform default path (group-2 review,
    // REJECT-1).
    let settings_store = settings_store_from_flag(connections.settings_store.clone())?;
    let (mut ws, mut ctx, restore_report) = match hang_list {
        Some(name) => {
            let (mut ws, ctx) =
                open_workspace_pair_with_hang_list(name, drives, Some(&settings_store))?;
            if let Some(store) = session_store {
                ws.set_session_store(store);
            }
            apply_workspace_connections(&mut ws, sftp, connections, fixtures)?;
            let auto_reconnect = if connections.no_auto_reconnect {
                Default::default()
            } else {
                ws.run_auto_reconnect(&auto_reconnect_opts_from_sftp(sftp))
            };
            (
                ws,
                ctx,
                quickthorn_core::WorkspaceRestoreReport {
                    auto_reconnect,
                    tab_failures: Vec::new(),
                },
            )
        }
        None => open_workspace_from_session(
            root,
            drives,
            session_store,
            Some(&settings_store),
            sftp,
            connections,
            fixtures,
        )?,
    };
    report_workspace_restore(&restore_report);
    if let Some(dir) = &fixtures.managed_config {
        ws.set_managed_store(quickthorn_core::managed::ManagedStore::at(dir));
    }
    #[cfg(feature = "dev-fixtures")]
    if let Some(date) = fixtures.fixed_local_date {
        ws.set_local_calendar(Arc::new(dynamic_cli::FixedCalendar(date)));
    }
    #[cfg(feature = "dev-fixtures")]
    if let Some(path) = fixtures.name_index.as_deref() {
        find_index_cli::inject_fixture(&mut ws, path)?;
    }
    // Fixture seams, injected before any directive runs so the very first
    // browse/discover a script dispatches already reaches them.
    if let Some(path) = fixtures.smb.as_deref() {
        ws.set_smb_network(Arc::new(load_smb_fixture(path)?));
    }
    if let Some(path) = fixtures.discovery.as_deref() {
        ws.set_discovery_probe(Arc::new(FakeDiscovery::from_json_path(path).map_err(
            |error| {
                CliError::Msg(format!(
                    "cannot load discovery fixture {}: {error}",
                    path.display()
                ))
            },
        )?));
    }
    // The scripted opener must be installed before any attempt worker can run,
    // because it is what holds an OS mount open for the "cancel while in
    // flight" loop (task 4.3).
    if let Some(dir) = fixtures.opener.as_deref() {
        ws.set_system_opener(load_scripted_opener(dir)?);
    }
    let hotlist_store = hotlist_store_from_flag(connections.hotlist_store.clone())?;
    ws.attach_hotlist_store(hotlist_store)
        .map_err(hotlist_cli_error)?;
    // Construction owns Workspace directly: settle the observed epoch before
    // the first piped activation, with every sidecar wait off a shared lock.
    if let Some(health) = ws.favorite_health_flush_handle() {
        let _ = health.flush(std::time::Duration::from_secs(3));
        ws.poll_favorite_health();
    }
    ws.attach_saved_search_store(saved_searches_store_from_flag(
        connections.saved_searches_store.clone(),
    )?);
    let today = None;
    #[cfg(feature = "dev-fixtures")]
    let today = fixtures.today.or(today);
    // An unresolvable default path is an initial load failure: browsing
    // continues without suggestions (folder-suggestions spec). The standalone
    // suggestions and settings commands still fail on it.
    // Recents use the learned-folder eligibility rules, which read the drive
    // cache: hydrate it whenever recents are kept, not only when learning.
    let recents = settings_store
        .load()
        .map_or(true, |settings| settings.navigation.record_recent_folders);
    let learning = match suggestions::store_path(fixtures.suggestions_store.clone()) {
        Ok(path) => suggestions::attach(&mut ws, path, settings_store, today, true)?,
        Err(error) => {
            eprintln!(
                "suggestions: <platform data dir>/{}: {error}; inactive for this process, retry at next start",
                quickthorn_core::suggestions::FILE_NAME
            );
            false
        }
    };
    if learning || recents {
        // Hydrate once at open when visits are kept. Visits only read the
        // cache; with recents off the cache stays cold.
        let _ = ws.drives().read();
    }
    let engine = open_engine(queue_dir, &ws, None)?;
    ws.attach_engine(Arc::new(engine));
    wait_workspace_ready(&mut ws, &ctx)?;
    // The watermark [`settle_workspace_queue`] carries across directives, so a
    // job's clean-but-noteworthy line is printed once rather than once per
    // directive that follows it.
    let mut reported_through: Option<JobId> = None;
    let mut groups = dynamic_cli::PendingGroups::default();

    for line in input.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        groups.reap(&mut ws)?;
        match edit_sessions_cli::parse_directive(trimmed)? {
            Directive::Quit => break,
            Directive::WaitFileTool { request_id } => {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                loop {
                    let result = handle_query(
                        Some(&mut ws),
                        &ctx.registry,
                        &ctx.keymap,
                        Query::FileTool {
                            request_id,
                            offset: 0,
                            len: quickthorn_api::MAX_FILE_TOOL_ROWS,
                        },
                    )
                    .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                    let QueryResult::FileTool(window) = &result else {
                        return Err(CliError::Msg("Expected file-tool status".into()));
                    };
                    if !matches!(
                        window.state,
                        quickthorn_api::FileToolState::Pending
                            | quickthorn_api::FileToolState::Launching
                    ) {
                        print!("{}", json_record("result", &result)?);
                        if window.state == quickthorn_api::FileToolState::Failed {
                            return Err(CliError::Msg(
                                window
                                    .error
                                    .clone()
                                    .unwrap_or_else(|| "File-tool work failed".into()),
                            ));
                        }
                        break;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(CliError::Msg(
                            "File-tool work is still pending; wait timed out".into(),
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            Directive::CommandRefused { command } => {
                let command = dynamic_cli::group_intent(command)?;
                let result =
                    match dynamic_cli::project_open_ticket(&mut ws, &ctx.registry, &command) {
                        Ok(Some(ticket)) => {
                            let probed = ticket.probe();
                            finish_project_folder_open(&mut ws, probed, false).map_err(|error| {
                                quickthorn_api::ApiError::from(
                                    quickthorn_core::CoreError::InvalidArguments {
                                        id: "folders.open".into(),
                                        message: error.to_string(),
                                    },
                                )
                            })
                        }
                        Ok(None) => {
                            let result = dynamic_cli::dispatch(
                                &mut ws,
                                &ctx.registry,
                                Some(&ctx.keymap),
                                command,
                            );
                            let pending = ws.take_pending_executable_launch();
                            quickthorn_core::merge_pending_executable_launch(result, pending)
                        }
                        Err(error) => Err(error),
                    };
                match result {
                    Err(error) => print!("{}", json_record("command-refused", &error)?),
                    Ok(_) => {
                        return Err(CliError::Msg(
                            "`command-refused` was accepted; the script expected core to refuse it"
                                .into(),
                        ))
                    }
                }
            }
            Directive::Command { command, settle } => {
                let refresh_keymap = matches!(
                    &command,
                    Command::RebindKey { .. }
                        | Command::UnbindKey { .. }
                        | Command::ResetKeymap { .. }
                        | Command::UpdateSettings {
                            preset: Some(_),
                            ..
                        }
                );
                let result = dispatch_releasing_project_probe!(ws, ctx, command, settle, groups)?;
                if refresh_keymap {
                    ctx =
                        DispatchContext::with_stores(ws.settings_store(), ws.user_keymap_store())?;
                }
                if let Some(result) = result {
                    print!("{}", json_record("result", &result)?);
                }
                if settle {
                    settle_workspace_queue(&mut ws, &ctx, &mut reported_through)?;
                    wait_workspace_ready(&mut ws, &ctx)?;
                }
            }
            Directive::QueryApi { query } => print_workspace_api_query(&mut ws, &ctx, query)?,
            Directive::QueryEditSessions { json } => {
                edit_sessions_cli::print_sessions(&mut ws, &ctx, json)?
            }
            Directive::QueryDynamic { query } => {
                let result = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, query)
                    .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                print!("{}", format_exec_result(&result)?);
            }
            Directive::EnteredFavorite { edit, args } => {
                let command = dynamic_cli::entered_command(&ws, edit, args)?;
                if let Some(result) =
                    dispatch_releasing_project_probe!(ws, ctx, command, true, groups)?
                {
                    print!("{}", format_exec_result(&result)?);
                }
            }
            Directive::QueryDestination { pane, row } => {
                let tab_id = active_tab_id(&mut ws, &ctx, pane)?;
                let tab = ws.column(pane).active();
                let mut destination = quickthorn_api::FileDestination {
                    pane,
                    tab: tab_id,
                    path: tab
                        .file()
                        .map_err(|error| CliError::Msg(error.to_string()))?
                        .path()
                        .to_string()
                        .into(),
                    source_id: None,
                    row: None,
                };
                if let Some(row_name) = row {
                    let window = window_for_pane(&mut ws, &ctx, pane)?;
                    let index = window
                        .rows
                        .iter()
                        .position(|candidate| candidate.name == row_name)
                        .ok_or_else(|| {
                            CliError::Msg(format!(
                                "query destination: no row named `{row_name}` in {pane:?}'s current window"
                            ))
                        })?;
                    destination.source_id = Some(window.source_id);
                    destination.row = Some(quickthorn_api::DestinationRow {
                        index: index as u64,
                        generation: window.generation,
                        entry_token: window.rows[index].entry_token.clone(),
                    });
                }
                print!("{}", json_record("destination", &destination)?);
            }
            Directive::QueryExport { pane } => {
                let tab = active_tab_id(&mut ws, &ctx, pane)?;
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::ExportFiles {
                        source_id: window.source_id,
                        pane,
                        tab,
                        generation: window.generation,
                        fallback_index: None,
                        require_native: false,
                    },
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::FileExport(export) = result else {
                    return Err(CliError::Msg(
                        "export query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("export", &export)?);
            }
            Directive::QueryPropertiesRoute { pane } => {
                let tab = active_tab_id(&mut ws, &ctx, pane)?;
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::PropertiesRoute {
                        source: quickthorn_api::FileSource {
                            source_id: window.source_id,
                            pane,
                            tab,
                            generation: window.generation,
                            fallback_index: None,
                        },
                        // A scripted session holds no UI lock, and "would this
                        // machine open the system dialog" is the whole
                        // question here — so this is the caller that pays for
                        // the bounded availability probe. The desktop asks the
                        // same query without it; see the field's doc comment.
                        probe_support: true,
                    },
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::PropertiesRoute(route) = result else {
                    return Err(CliError::Msg(
                        "properties-route query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("properties-route", &route)?);
            }
            Directive::QueryShellMenuRoute { pane } => {
                let tab = active_tab_id(&mut ws, &ctx, pane)?;
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::ShellMenuRoute {
                        source: quickthorn_api::FileSource {
                            source_id: window.source_id,
                            pane,
                            tab,
                            generation: window.generation,
                            fallback_index: None,
                        },
                        probe_support: true,
                    },
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::ShellMenuRoute(route) = result else {
                    return Err(CliError::Msg(
                        "shell-menu-route query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("shell-menu-route", &route)?);
            }
            Directive::Exec { id, args } => {
                let args = if id == "locations.connect" {
                    merge_locations_connect_args(args, sftp)?
                } else if id == "connections.connect" {
                    merge_connections_connect_args(args, sftp)?
                } else {
                    args
                };
                // `select.toggle_size` returns before the background walk
                // finishes — capture whether we need to wait for its
                // generation bump (directory cursor) before the next query.
                let size_wait = if id == "select.toggle_size" {
                    let pane = active_pane_side(&mut ws, &ctx)?;
                    let window = window_for_pane(&mut ws, &ctx, pane)?;
                    let cursor_is_dir = window
                        .cursor_index
                        .and_then(|idx| window.rows.get(idx as usize))
                        .is_some_and(|row| row.is_dir);
                    cursor_is_dir.then_some((pane, window.generation))
                } else {
                    None
                };
                let outcome = dispatch_releasing_project_probe!(
                    ws,
                    ctx,
                    Command::Execute {
                        id,
                        args,
                        binding_chord: None,
                    },
                    true,
                    groups
                )?;
                if let Some(result) = outcome {
                    print!("{}", format_exec_result(&result)?);
                }
                // A file operation returns once the job is *queued*; the next
                // directive must see what it did, not race it.
                settle_workspace_queue(&mut ws, &ctx, &mut reported_through)?;
                wait_workspace_ready(&mut ws, &ctx)?;
                // `find.start` returns while the walk is still running — wait
                // so `query find` / `find.jump` see completed hits.
                wait_find_ready(&ws)?;
                // Viewer searches publish work independently of the command
                // gateway. Normal `exec` keeps script order deterministic;
                // `exec-nowait` below remains the progress-observation path.
                wait_viewer_searches_ready(&ws)?;
                if let Some((pane, generation_before)) = size_wait {
                    wait_dir_size_ready(&mut ws, &ctx, pane, generation_before)?;
                }
            }
            Directive::ExecNoWait { id, args } => {
                let args = if id == "locations.connect" {
                    merge_locations_connect_args(args, sftp)?
                } else if id == "connections.connect" {
                    merge_connections_connect_args(args, sftp)?
                } else {
                    args
                };
                let outcome = dispatch_releasing_project_probe!(
                    ws,
                    ctx,
                    Command::Execute {
                        id,
                        args,
                        binding_chord: None,
                    },
                    false,
                    groups
                )?;
                if let Some(result) = outcome {
                    print!("{}", format_exec_result(&result)?);
                }
            }
            Directive::ExecRefused { id, args } => {
                let command = Command::Execute {
                    binding_chord: None,
                    id: id.clone(),
                    args,
                };
                let result =
                    match dynamic_cli::project_open_ticket(&mut ws, &ctx.registry, &command) {
                        Ok(Some(ticket)) => {
                            let probed = ticket.probe();
                            finish_project_folder_open(&mut ws, probed, true)
                        }
                        Ok(None) => {
                            match execute_workspace_command_inner(
                                &mut ws,
                                command,
                                true,
                                Some(&ctx),
                            )? {
                                WorkspaceCommandRun::Finished(result) => {
                                    result.map(|result| result.map(|result| *result))
                                }
                                WorkspaceCommandRun::ProjectPlace {
                                    ticket,
                                    wait_folders,
                                } => {
                                    let probed = ticket.probe();
                                    finish_project_folder_open(&mut ws, probed, wait_folders)
                                }
                            }
                        }
                        Err(error) => Err(CliError::Msg(describe_api_error(&error))),
                    };
                match result {
                    Err(error) => print!(
                        "{}",
                        json_record(
                            "refused",
                            &serde_json::json!({ "id": id, "error": error.to_string() })
                        )?
                    ),
                    Ok(_) => {
                        return Err(CliError::Msg(format!(
                        "`exec-refused {id}` was accepted; the script expected core to refuse it"
                    )))
                    }
                }
            }
            Directive::Navigate { path } => {
                handle_command(&mut ws, &ctx.registry, Command::Navigate { path })
                    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                wait_workspace_ready(&mut ws, &ctx)?;
            }
            Directive::WaitUsage => {
                if !ws.wait_usage_settled(SESSION_COMPLETE_TIMEOUT) {
                    return Err(CliError::Msg(
                        "timed out waiting for space-usage scan to settle".into(),
                    ));
                }
            }
            Directive::WaitTree => wait_folder_tree(&mut ws)?,
            Directive::WaitTrash { pane } => {
                let tab = ws.column(pane).active().id();
                let ready = ws
                    .wait_trash_ready(tab, trash_bin::TRASH_READY_TIMEOUT)
                    .map_err(CliError::Core)?;
                if !ready {
                    return Err(CliError::Msg(
                        "timed out waiting for Trash inventory enumeration".into(),
                    ));
                }
            }
            Directive::WaitEnrichment { pane } => {
                let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
                while window_enrichment_pending(&window_for_pane(&mut ws, &ctx, pane)?) {
                    if Instant::now() >= deadline {
                        return Err(CliError::Msg(format!(
                            "timed out waiting for column cells and thumbnails on the {pane:?} pane"
                        )));
                    }
                    std::thread::sleep(WAIT_SLEEP_TICK);
                }
            }
            Directive::WaitGitMarkers { tab, after } => {
                // Subscriptions replay the recent backlog, including events
                // received between the last query and this directive.
                let events = ws.subscribe();
                let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
                loop {
                    if Instant::now() >= deadline {
                        return Err(CliError::Msg(format!(
                            "timed out waiting for Git markers on tab {} after generation {after}",
                            tab.get()
                        )));
                    }
                    match events.try_recv().and_then(to_api_event) {
                        Some(
                            event @ Event::GitMarkersChanged {
                                tab: changed,
                                generation,
                            },
                        ) if changed == tab && generation > after => {
                            print!("{}", json_record("event", &event)?);
                            break;
                        }
                        Some(_) => {}
                        None => std::thread::sleep(WAIT_SLEEP_TICK),
                    }
                }
            }
            Directive::Wait => {
                groups.wait(&mut ws)?;
                wait_workspace_ready(&mut ws, &ctx)?;
                wait_viewer_searches_ready(&ws)?;
                let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
                while ws.pdf_preview_pending() {
                    if Instant::now() >= deadline {
                        return Err(CliError::Msg("timed out waiting for PDF preview".into()));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Directive::FlushSession => {
                handle_command(&mut ws, &ctx.registry, Command::SessionFlush)
                    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
            }
            Directive::QueryProjectPlaces { pane } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::ProjectPlaces { pane },
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::ProjectPlaces(snapshot) = result else {
                    return Err(CliError::Msg(
                        "project-places query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("project-places", &snapshot)?);
            }
            Directive::QueryGitRevisions => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::GitRevisions,
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::GitRevisions(answer) = result else {
                    return Err(CliError::Msg(
                        "git-revisions query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("git-revisions", &answer)?);
            }
            Directive::QueryGitStagePrompt => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::GitStagePrompt,
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::GitStagePrompt(prompt) = result else {
                    return Err(CliError::Msg(
                        "git-stage-prompt query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("git-stage-prompt", &prompt)?);
            }
            Directive::QueryGitWorktrees => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::GitWorktrees,
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::GitWorktrees(answer) = result else {
                    return Err(CliError::Msg(
                        "git-worktrees query returned an unexpected result".into(),
                    ));
                };
                print!("{}", json_record("git-worktrees", &answer)?);
            }
            Directive::GitStageConfirm { confirmed } => {
                let outcome = dispatch_releasing_project_probe!(
                    ws,
                    ctx,
                    Command::ConfirmGitStage { confirmed },
                    true,
                    groups
                )?;
                if let Some(result) = outcome {
                    print!("{}", format_exec_result(&result)?);
                }
                settle_workspace_queue(&mut ws, &ctx, &mut reported_through)?;
                wait_workspace_ready(&mut ws, &ctx)?;
                wait_find_ready(&ws)?;
                wait_viewer_searches_ready(&ws)?;
            }
            Directive::QueryWindow { pane } => {
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                print!("{}", format_window_with_sizes(&window));
                let mut meta = serde_json::json!({
                    "total": window.total,
                    "offset": 0,
                    "row_count": window.rows.len(),
                    "complete": window.complete,
                });
                if window.view_mode != quickthorn_api::PaneViewMode::Details {
                    meta["view_mode"] = serde_json::json!(window.view_mode);
                }
                if let Some(groups) = &window.timeline {
                    meta["timeline"] = serde_json::json!(groups);
                }
                if let Some(sections) = &window.sections {
                    meta["sections"] = serde_json::json!(sections);
                }
                if let Some(usage) = &window.usage {
                    meta["usage"] = serde_json::to_value(usage).map_err(|error| {
                        CliError::Msg(format!("encode space usage window: {error}"))
                    })?;
                }
                if let Some(columns) = &window.columns {
                    meta["columns"] = serde_json::to_value(columns)
                        .map_err(|error| CliError::Msg(format!("encode column cells: {error}")))?;
                }
                if let Some(thumbnails) = &window.thumbnails {
                    meta["thumbnails"] = serde_json::to_value(thumbnails).map_err(|error| {
                        CliError::Msg(format!("encode thumbnail states: {error}"))
                    })?;
                }
                print!("{}", json_record("window", &meta)?);
                io::stdout().flush()?;
            }
            Directive::QueryPaneChrome { pane } => {
                print!("{}", format_pane_chrome(&mut ws, &ctx, pane)?);
            }
            Directive::QueryFavoritesQuickMenu { pane } => {
                let context = ws.capture_folder_context(Some(pane));
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::FolderQuickMenu { context },
                )
                .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                print!("{}", format_exec_result(&result)?);
            }
            Directive::QuerySelectionSummary { pane } => {
                print!("{}", format_selection_summary(&mut ws, &ctx, pane)?);
            }
            Directive::QuerySelection { pane } => {
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let mut names: Vec<&str> = window
                    .rows
                    .iter()
                    .filter(|row| row.selected)
                    .map(|row| row.name.as_str())
                    .collect();
                names.sort_unstable();
                if names.is_empty() {
                    println!("selection: (none)");
                } else {
                    println!("selection: {}", names.join(" "));
                }
            }
            Directive::QueryPendingCut { pane } => {
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let mut names: Vec<&str> = window
                    .rows
                    .iter()
                    .filter(|row| row.pending_cut)
                    .map(|row| row.name.as_str())
                    .collect();
                names.sort_unstable();
                if names.is_empty() {
                    println!("pending-cut: (none)");
                } else {
                    println!("pending-cut: {}", names.join(" "));
                }
            }
            Directive::QueryRestorePrevious { pane } => {
                let available = restore_previous_available(&mut ws, &ctx, pane)?;
                println!(
                    "restore-previous: {}",
                    if available {
                        "available"
                    } else {
                        "unavailable"
                    }
                );
            }
            Directive::QueryReconciliation { pane } => {
                let tab = active_tab_id(&mut ws, &ctx, pane)?;
                match ws.last_operation_reconciliation(tab) {
                    // Counts, the job the retryable items stay discoverable
                    // on, and the cursor rule that fired — never a path or a
                    // captured source set (repo rule P1).
                    Some(report) => print!(
                        "{}",
                        json_record(
                            "reconciliation",
                            &serde_json::json!({
                                "job": report.job.get(),
                                "outcome": format!("{:?}", report.outcome),
                                "succeeded": report.succeeded,
                                "retained": report.retained,
                                "cleared": report.cleared,
                                "captured_cursor_index": report.captured_cursor_index,
                                "cursor_outcome": format!("{:?}", report.cursor_outcome),
                            }),
                        )?
                    ),
                    None => println!("reconciliation: (none)"),
                }
            }
            Directive::QueryCursor { pane } => {
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                let name = window
                    .cursor_index
                    .and_then(|idx| window.rows.get(idx as usize))
                    .map(|row| row.name.as_str());
                match name {
                    Some(name) => println!("cursor: {name}"),
                    None => println!("cursor: (none)"),
                }
            }
            Directive::QueryPath { pane } => {
                let path = path_for_pane(&mut ws, &ctx, pane)?;
                println!("path: {path}");
            }
            Directive::QueryTree { query } => {
                let result = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, query)
                    .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                let QueryResult::FolderTree(window) = result else {
                    unreachable!("Query::FolderTree answers FolderTree")
                };
                print!("{}", json_record("tree", &window)?);
            }
            Directive::QueryArchiveIndex { archive } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::ArchiveIndexStatus { archive },
                )
                .map_err(|error| CliError::Api(error.into()))?;
                let QueryResult::ArchiveIndexStatus(status) = result else {
                    unreachable!("archive index query returned {result:?}");
                };
                print!("{}", json_record("archive-index", &status)?);
            }
            Directive::QueryListingStatus { pane } => {
                let window = window_for_pane(&mut ws, &ctx, pane)?;
                print!("{}", format_listing_status(&window));
            }
            Directive::QueryLocations => {
                print!("{}", format_locations(&mut ws, &ctx)?);
            }
            Directive::QueryLocationCapabilities { path } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::LocationCapabilities { path },
                )
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                let QueryResult::LocationCapabilities(caps) = result else {
                    unreachable!(
                        "Query::LocationCapabilities always answers LocationCapabilities, got {result:?}"
                    );
                };
                print!("{}", json_record("location-capabilities", &caps)?);
            }
            Directive::QueryNetworkShares => {
                println!(
                    "{}",
                    serde_json::to_string(&query_workspace(&mut ws, Query::NetworkShares)?)
                        .map_err(|e| CliError::Msg(e.to_string()))?
                );
            }
            Directive::QueryNetworkCatalogue { view, query } => {
                let result = query_workspace(&mut ws, Query::NetworkCatalogue { view, query })?;
                let QueryResult::NetworkCatalogue(catalogue) = result else {
                    unreachable!("Query::NetworkCatalogue answers NetworkCatalogue")
                };
                print!("{}", json_record("network-catalogue", &catalogue)?);
            }
            Directive::QueryDiscoveryStatus { subscriber } => {
                let result = query_workspace(&mut ws, Query::DiscoveryStatus { subscriber })?;
                let QueryResult::DiscoveryStatus(status) = result else {
                    unreachable!("Query::DiscoveryStatus answers DiscoveryStatus")
                };
                print!("{}", json_record("discovery-status", &status)?);
            }
            Directive::QueryDiscoveredLocations => {
                print!("{}", format_discovered_locations(&mut ws, &ctx)?);
            }
            Directive::QueryConnections => {
                print!("{}", format_connections(&mut ws, &ctx)?);
            }
            Directive::QueryConnectionRecord { id } => {
                print!("{}", format_connection_record(&mut ws, &ctx, &id)?);
            }
            Directive::QueryConnectionAttempts { query } => {
                print!("{}", format_connection_attempts(&mut ws, &ctx, query)?);
            }
            Directive::QueryConnectionAttempt {
                attempt,
                generation,
            } => {
                print!(
                    "{}",
                    format_connection_attempt(&mut ws, &ctx, attempt, generation)?
                );
            }
            Directive::QueryConnectionAttemptSubscribe { attempt } => {
                print!(
                    "{}",
                    format_connection_attempt_subscribe(&mut ws, &ctx, attempt)?
                );
            }
            Directive::QueryHotlist { query } => {
                print!("{}", format_hotlist(&mut ws, &ctx, query)?);
            }
            Directive::QueryFolders { query } => {
                let result = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, query)
                    .map_err(|error| CliError::Msg(describe_api_error(&error)))?;
                match result {
                    QueryResult::FolderSuggestions(page) => {
                        print!("{}", json_record("folder-suggestions", &page)?)
                    }
                    QueryResult::FolderSearch(page) => print!("{}", json_record("folders", &page)?),
                    QueryResult::FolderContext(context) => {
                        print!("{}", json_record("folder-context", &context)?)
                    }
                    QueryResult::PlaceAvailability(availability) => {
                        print!("{}", json_record("place-availability", &availability)?)
                    }
                    _ => unreachable!("folder query has a typed folder result"),
                }
            }
            Directive::QuerySavedSearches => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::SavedSearches,
                )
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                let QueryResult::SavedSearches(entries) = result else {
                    unreachable!("Query::SavedSearches answers SavedSearches")
                };
                for entry in &entries {
                    print!("{}", json_record("saved-searches", entry)?);
                }
            }
            Directive::QuerySavedSearch { name } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::SavedSearch { name },
                )
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                let QueryResult::SavedSearch(draft) = result else {
                    unreachable!("Query::SavedSearch answers SavedSearch")
                };
                print!("{}", json_record("saved-search", &draft)?);
            }
            Directive::QueryRecentSearches => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::RecentSearches,
                )
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                let QueryResult::RecentSearches(list) = result else {
                    unreachable!("Query::RecentSearches answers RecentSearches")
                };
                print!("{}", json_record("recent-searches", &list)?);
            }
            Directive::QueryRecentSearch { index } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::RecentSearch { index },
                )
                .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
                let QueryResult::RecentSearch(draft) = result else {
                    unreachable!("Query::RecentSearch answers RecentSearch")
                };
                print!("{}", json_record("recent-search", &draft)?);
            }
            Directive::QueryFind => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::Find {
                        offset: 0,
                        len: u32::MAX,
                    },
                )
                .map_err(|e| {
                    if matches!(e.kind, ApiErrorKind::NoFindSession) {
                        CliError::Msg(
                            "query find: no active find session (start one with exec find.start)"
                                .into(),
                        )
                    } else {
                        CliError::Msg(describe_api_error(&e))
                    }
                })?;
                let window = match result {
                    QueryResult::Find(find) => find.window,
                    other => unreachable!(
                        "Query::Find always answers with QueryResult::Find, got {other:?}"
                    ),
                };
                if window.enumeration_phase == EnumerationPhase::Failed {
                    let detail = match window.listing_error.as_ref() {
                        Some(err) => describe_api_error(err),
                        None => "Failed".to_owned(),
                    };
                    return Err(CliError::Msg(format!("find failed: {detail}")));
                }
                print!("{}", format_window(&window));
            }
            Directive::QueryFindStatus { session } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::FindStatus { session },
                )
                .map_err(|e| {
                    if matches!(e.kind, ApiErrorKind::NoFindSession) {
                        CliError::Msg(
                            "query find-status: no active find session (start one with exec find.start)"
                                .into(),
                        )
                    } else {
                        CliError::Msg(describe_api_error(&e))
                    }
                })?;
                let QueryResult::FindStatus(status) = result else {
                    unreachable!("Query::FindStatus answers FindStatus")
                };
                print!("{}", json_record("find-status", &status)?);
            }
            Directive::QueryFindSkipped {
                session,
                offset,
                len,
            } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::FindSkipped {
                        session,
                        offset,
                        len,
                    },
                )
                .map_err(|e| {
                    if matches!(e.kind, ApiErrorKind::NoFindSession) {
                        CliError::Msg(
                            "query find-skipped: no active find session (start one with exec find.start)"
                                .into(),
                        )
                    } else {
                        CliError::Msg(describe_api_error(&e))
                    }
                })?;
                let QueryResult::FindSkipped(page) = result else {
                    unreachable!("Query::FindSkipped answers FindSkipped")
                };
                print!("{}", json_record("find-skipped", &page)?);
            }
            Directive::QueryFindResults {
                session,
                view,
                offset,
                len,
            } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::FindResults {
                        session,
                        view,
                        offset,
                        len,
                    },
                )
                .map_err(|e| {
                    if matches!(e.kind, ApiErrorKind::NoFindSession) {
                        CliError::Msg(
                            "query find-results: no active find session (start one with exec find.start)"
                                .into(),
                        )
                    } else {
                        CliError::Msg(describe_api_error(&e))
                    }
                })?;
                let QueryResult::FindResults(page) = result else {
                    unreachable!("Query::FindResults answers FindResults")
                };
                print!("{}", json_record("find-results", &page)?);
            }
            Directive::QueryFindPreview { session, hit } => {
                let result = handle_query(
                    Some(&mut ws),
                    &ctx.registry,
                    &ctx.keymap,
                    Query::FindPreview { session, hit },
                )
                .map_err(|e| {
                    if matches!(e.kind, ApiErrorKind::NoFindSession) {
                        CliError::Msg(
                            "query find-preview: no active find session (start one with exec find.start)"
                                .into(),
                        )
                    } else {
                        CliError::Msg(describe_api_error(&e))
                    }
                })?;
                let QueryResult::FindPreview(preview) = result else {
                    unreachable!("Query::FindPreview answers FindPreview")
                };
                print!("{}", json_record("find-preview", &preview)?);
            }
            Directive::QueryView => {
                let offset = ws.viewer_offset();
                let out = format_active_view(&mut ws, &ctx, offset, 50)?;
                print!("{out}");
            }
            Directive::QueryQuickView => {
                let out = format_quick_view(&mut ws, &ctx, 0, 50)?;
                print!("{out}");
            }
            Directive::QueryTabHistory => {
                print!("{}", format_tab_history(&mut ws, &ctx)?);
            }
            Directive::QuerySession => {
                print!("{}", format_session(&mut ws, &ctx)?);
            }
        }
        // Workspace scripts can be driven interactively. Flush every
        // directive's complete output so callers can synchronize on state
        // before sending the next directive.
        io::stdout().flush()?;
    }
    groups.cancel(&mut ws)?;
    ws.poll_folder_work();
    if let Some(health) = ws.favorite_health_flush_handle() {
        // State failures are nonfatal and remain separately observable.
        let _ = health.flush(std::time::Duration::from_secs(3));
        ws.poll_favorite_health();
    }
    ws.flush_suggestions().map_err(suggestions::store_error)?;
    // Flush on orderly workspace end so a clean exit does not rely solely on
    // Drop / debounce (session-store P2 headless contract). Surface I/O
    // failures — a silent Ok after a failed write is a false success.
    if ws.session_store().is_some() {
        handle_command(&mut ws, &ctx.registry, Command::SessionFlush)
            .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    }
    Ok(())
}

/// Attach connections store / settings store / fake credentials and
/// leave auto-reconnect to the caller so it can order it before restore.
///
/// Always attaches both stores: `--connections-store PATH` /
/// `--settings-store PATH` when set, otherwise [`ConnectionStore::open_default`]
/// (missing file → empty list) / [`quickthorn_core::SettingsStore::open_default`]
/// (missing file → defaults).
fn apply_workspace_connections(
    ws: &mut Workspace,
    sftp: &SftpConnectDefaults,
    connections: &WorkspaceConnectionsOptions,
    fixtures: &WorkspaceFixtures,
) -> Result<(), CliError> {
    // The file-backed fixture replaces the keychain port entirely: a loop that
    // asserts what was (or was not) stored must not also inherit the seeded
    // in-memory store, or every account would read as present.
    if let Some(dir) = fixtures.credential.as_deref() {
        std::fs::create_dir_all(dir).map_err(|e| {
            CliError::Msg(format!(
                "cannot create credential fixture {}: {e}",
                dir.display()
            ))
        })?;
        let store = FixtureCredentialStore {
            path: dir.join(CREDENTIAL_FIXTURE_FILE),
        };
        ws.set_credential_store(Arc::new(store) as Arc<dyn CredentialStore>);
    } else if connections.fake_credentials {
        let fake = Arc::new(FakeCredentialStore::new());
        seed_fake_credentials_from_sftp(fake.as_ref(), sftp)?;
        ws.set_credential_store(fake as Arc<dyn CredentialStore>);
    }

    let store = connection_store_from_flag(connections.connections_store.clone())?;
    ws.set_connection_store(store);
    ws.set_folder_connection_options(auto_reconnect_opts_from_sftp(sftp));
    ws.set_settings_store(settings_store_from_flag(
        connections.settings_store.clone(),
    )?);
    Ok(())
}

fn report_workspace_restore(report: &quickthorn_core::WorkspaceRestoreReport) {
    for nickname in &report.auto_reconnect.connected_nicknames {
        println!("auto-reconnect: nickname={nickname}");
    }
    for message in report.failure_messages() {
        eprintln!("{message}");
    }
}

fn auto_reconnect_opts_from_sftp(sftp: &SftpConnectDefaults) -> AutoReconnectOptions {
    AutoReconnectOptions {
        insecure_accept_any_host_key: sftp.insecure_accept_any_host_key,
        accept_new_host_key: sftp.accept_new_host_key,
        known_hosts_path: sftp.known_hosts_path.clone(),
    }
}

fn seed_fake_credentials_from_sftp(
    store: &FakeCredentialStore,
    sftp: &SftpConnectDefaults,
) -> Result<(), CliError> {
    let (Some(host), Some(user), Some(pass)) = (
        sftp.host.as_ref(),
        sftp.username.as_ref(),
        sftp.password.as_ref(),
    ) else {
        return Ok(());
    };
    let port = sftp.port.unwrap_or(22);
    let account = sftp_account(user, host, port);
    store
        .set(SFTP_SERVICE, &account, pass.as_ref())
        .map_err(|e| CliError::Msg(format!("fake credential seed failed: {e}")))?;
    Ok(())
}

fn connection_store_from_flag(store: Option<PathBuf>) -> Result<ConnectionStore, CliError> {
    match store {
        Some(path) => Ok(ConnectionStore::at(path)),
        None => ConnectionStore::open_default().map_err(CliError::from),
    }
}

fn settings_store_from_flag(
    store: Option<PathBuf>,
) -> Result<quickthorn_core::SettingsStore, CliError> {
    match store {
        Some(path) => Ok(quickthorn_core::SettingsStore::at(path)),
        None => quickthorn_core::SettingsStore::open_default()
            .map_err(quickthorn_core::CoreError::from)
            .map_err(CliError::from),
    }
}

/// `--keymap-store PATH`, else the platform `data_dir()/keymap.toml`
/// (missing file → no overrides). Same shape as the other three store
/// flags, and the seam `keymap` subcommands need to be drivable headless
/// against a fixture rather than the developer's own bindings.
fn user_keymap_store_from_flag(
    store: Option<PathBuf>,
) -> Result<quickthorn_core::UserKeymapStore, CliError> {
    match store {
        Some(path) => Ok(quickthorn_core::UserKeymapStore::at(path)),
        None => quickthorn_core::UserKeymapStore::open_default().map_err(CliError::from),
    }
}

fn hotlist_store_from_flag(store: Option<PathBuf>) -> Result<HotlistStore, CliError> {
    match store.or_else(|| std::env::var_os("QUICKTHORN_HOTLIST_FILE").map(PathBuf::from)) {
        Some(path) => Ok(HotlistStore::at(path)),
        None => HotlistStore::open_default()
            .map_err(quickthorn_core::CoreError::from)
            .map_err(hotlist_cli_error),
    }
}

fn saved_searches_store_from_flag(store: Option<PathBuf>) -> Result<SavedSearchStore, CliError> {
    match store {
        Some(path) => Ok(SavedSearchStore::at(path)),
        None => SavedSearchStore::open_default().map_err(|error| {
            CliError::Msg(describe_api_error(&ApiError::from(
                quickthorn_core::CoreError::from(error),
            )))
        }),
    }
}

fn hotlist_cli_error(error: quickthorn_core::CoreError) -> CliError {
    CliError::Msg(describe_api_error(&ApiError::from(error)))
}

/// Format one saved connection for `connections list` stdout from the wire
/// [`ConnectionInfo`] shape. Status flags (`connected`, `credential_present`)
/// are intentionally omitted — the CLI list line predates them and scripts
/// assert the nickname/host/port/user fields only. SMB rows print `share`
/// and omit unused SFTP fields; neither kind prints a password field.
fn format_connection_info(c: &ConnectionInfo) -> String {
    match c.kind {
        quickthorn_api::ConnectionKind::Ftp|quickthorn_api::ConnectionKind::Ftps|quickthorn_api::ConnectionKind::WebDav=>format!(
            "connection: nickname={} kind={} host={} port={} user={} remote_root={} unencrypted={} bearer={} tls_mode={:?}\n",
            c.nickname,c.kind.as_str(),c.host,c.port,c.username,c.remote_root.as_deref().unwrap_or("/"),
            c.transport.unencrypted.unwrap_or(false),c.transport.bearer.unwrap_or(false),c.transport.tls_mode),
        quickthorn_api::ConnectionKind::Sftp => {
            let remote_root = c.remote_root.as_deref().unwrap_or("/");
            // A password record keeps the legacy line; other methods add it.
            let auth = match (c.auth, c.key_file.as_deref()) {
                (quickthorn_api::SftpAuthMethod::Password, _) => String::new(),
                (quickthorn_api::SftpAuthMethod::Agent, _) => " auth=agent".to_owned(),
                (quickthorn_api::SftpAuthMethod::Key, key_file) => {
                    format!(" auth=key key_file={}", key_file.unwrap_or_default())
                }
            };
            format!(
                "connection: nickname={} kind=sftp host={} port={} user={} remote_root={} auto_reconnect={}{auth}\n",
                c.nickname, c.host, c.port, c.username, remote_root, c.auto_reconnect
            )
        }
        quickthorn_api::ConnectionKind::Smb => {
            let share = c.share.as_deref().unwrap_or("");
            format!(
                "connection: nickname={} kind=smb host={} share={} auto_reconnect={}\n",
                c.nickname, c.host, share, c.auto_reconnect
            )
        }
    }
}

/// Drive `quickthorn-cli connections` subcommands.
pub fn run_connections(action: ConnectionsAction) -> Result<(), CliError> {
    match action {
        ConnectionsAction::List { store } => {
            let (mut ws, ctx, _root) = open_connections_workspace(store)?;
            let result = handle_query(
                Some(&mut ws),
                &ctx.registry,
                &ctx.keymap,
                Query::Connections,
            )
            .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
            let infos = match result {
                QueryResult::Connections(infos) => infos,
                other => unreachable!(
                    "Query::Connections always answers with QueryResult::Connections, got {other:?}"
                ),
            };
            for c in &infos {
                print!("{}", format_connection_info(c));
            }
            Ok(())
        }
        ConnectionsAction::Save {
            tls_mode,
            unencrypted,
            bearer,
            nickname,
            kind,
            host,
            user,
            port,
            remote_root,
            share,
            auto_reconnect,
            auth,
            key_file,
            store,
        } => {
            let store = connection_store_from_flag(store)?;
            let auth = quickthorn_core::SavedAuth::from_wire(
                auth.into(),
                key_file.map(|path| path.to_string_lossy().into_owned()),
            )?;
            let fields = quickthorn_api::RemoteFields {
                tls_mode: tls_mode.map(|s| {
                    if s == "implicit" {
                        quickthorn_api::TlsMode::Implicit
                    } else {
                        quickthorn_api::TlsMode::Explicit
                    }
                }),
                unencrypted: unencrypted.then_some(true),
                bearer: bearer.then_some(true),
                base_path: None,
            };
            let protocol =
                ConnectionKind::with_fields(ConnectionKind::from(kind).as_str(), &fields)?;
            let port = if port == 0 {
                protocol.default_port()
            } else {
                port
            };
            let saved = match kind {
                CliConnectionKind::Sftp
                | CliConnectionKind::Ftp
                | CliConnectionKind::Ftps
                | CliConnectionKind::WebDav => {
                    let username = user.ok_or_else(|| {
                        CliError::Msg(format!(
                            "--user is required for --kind {}",
                            protocol.as_str()
                        ))
                    })?;
                    SavedConnection {
                        id: String::new(),
                        nickname: nickname.clone(),
                        kind: protocol,
                        host,
                        port,
                        username,
                        remote_root,
                        share: None,
                        auto_reconnect,
                        auth,
                    }
                }
                CliConnectionKind::Smb => {
                    let share = share.ok_or_else(|| {
                        CliError::Msg("--share is required for --kind smb".to_owned())
                    })?;
                    SavedConnection {
                        id: String::new(),
                        nickname: nickname.clone(),
                        kind: ConnectionKind::Smb,
                        host,
                        port: 0,
                        username: user.unwrap_or_default(),
                        remote_root: None,
                        share: Some(share),
                        auto_reconnect,
                        auth: Default::default(),
                    }
                }
            };
            store.save(saved)?;
            println!("saved: nickname={nickname}");
            Ok(())
        }
        ConnectionsAction::Delete { nickname, store } => {
            let store = connection_store_from_flag(store)?;
            store.delete(&nickname)?;
            println!("deleted: nickname={nickname}");
            Ok(())
        }
        ConnectionsAction::Connect {
            nickname,
            store,
            password,
            insecure_accept_any_host_key,
            accept_new_host_key,
            known_hosts,
            root,
            drives_fixture,
        } => {
            let out = run_connections_connect(
                &nickname,
                store,
                password.as_ref(),
                insecure_accept_any_host_key,
                accept_new_host_key,
                known_hosts.as_deref(),
                root.as_deref(),
                drives_fixture.as_deref(),
                None,
            )?;
            print!("{out}");
            Ok(())
        }
    }
}

/// Drive `quickthorn-cli settings` / `quickthorn-cli settings set` (phase-7-ux-polish
/// task 3.1).
pub fn run_settings(
    store: Option<PathBuf>,
    saved_searches_store: Option<PathBuf>,
    action: Option<SettingsAction>,
) -> Result<(), CliError> {
    settings_cli::run(
        store,
        saved_searches_store,
        None,
        action,
        settings_cli::SettingsOutput::default(),
    )
}

/// Show the current settings via `Query::Settings`.
///
/// The wire query requires a live workspace (the settings store handle
/// hangs off it), so this opens one on a throwaway temp root — the same
/// short-lived-workspace pattern as [`run_connections_connect`] — with the
/// store attached at `--store` (default `data_dir()/settings.toml`).
pub fn run_settings_show(store: Option<PathBuf>) -> Result<String, CliError> {
    let (mut ws, ctx, _root) = open_settings_workspace(store)?;
    let result = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Settings)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let snapshot = match result {
        QueryResult::Settings(snapshot) => snapshot,
        other => {
            unreachable!("Query::Settings always answers with QueryResult::Settings, got {other:?}")
        }
    };
    let (git_enabled, git_dim_ignored, vcs_badge_position) = git_settings(&mut ws, &ctx)?;
    Ok(format!(
        "settings: ui.theme={} ui.first_run_seen={} ui.pane_split_percent={} \
         ui.fn_bar_hidden={} ui.command_dock={} ui.folder_tree={} ui.context_menu={} ui.mouse_back_button={} ui.right_click_selects={} ui.exact_sizes={} ui.date_format={} ui.time_format={} ui.folder_brackets={} ui.confirm_drop={} ui.keep_marks={} ui.rename_selects_extension={} ui.density={} ui.icon_size={} ui.cursor_style={} \
         ui.selection_style={} ui.selection_opacity={} ui.row_hover={} ui.row_hover_color={} ui.background={} ui.accent={} ui.system_dark_theme={} ui.file_icon_set={} ui.toolbar_icon_set={} ui.folder_color={:?} ui.native_app_icons={} ui.icon_pack={:?} ui.pinned_commands={:?} ui.column_widths={} \
         ui.auto_view={} ui.thumbnail_size={} ui.thumbnail_cache_max_mb={} ui.default_column_set={} \
         keymap.preset={} keymap.quick_search={} tools.editor={:?} tools.shell={:?} tools.terminal={:?} \
         tools.open_created_file_in_editor={} tools.editor_line_args={} \
         viewer.default_mode={} viewer.wrap_f3={} viewer.wrap_quick_view={} \
         viewer.maximized_f3={} \
         panel.show_hidden={} panel.sort_key={} \
         panel.sort_direction={} safety.confirm_permanent_delete={} safety.confirm_trash={} safety.offer_elevated_retry={} \
         find.record_recent_searches={} find.use_system_index={} favorites.record_health={} navigation.record_recent_folders={} \
         navigation.folder_suggestions={} navigation.suggest_network_folders={} \
         navigation.suggest_removable_folders={} navigation.suggestion_exclusions={:?} \
         navigation.project_places={} history.keep_days={} history.keep_jobs={} \
         ops.undo_max_steps={} ops.undo_backup_max_mb={} archive.remember_passwords={} \
         performance.write_mode={} performance.ntfs_mft_scan={} clipboard.clear_after={} clipboard.skip_history={} updates.check={} \
         vcs.git={} vcs.git_dim_ignored={} vcs.badge_position={} vcs.svn={} vcs.quick_actions={}\n",
        theme_choice_str(snapshot.ui.theme),
        snapshot.ui.first_run_seen,
        snapshot.ui.pane_split_percent,
        snapshot.ui.fn_bar_hidden,
        snapshot.ui.command_dock,
        snapshot.ui.folder_tree.as_str(),
        snapshot.ui.context_menu.as_str(),
        snapshot.ui.mouse_back_button.as_str(),
        snapshot.ui.right_click_selects,
        snapshot.ui.exact_sizes,
        snapshot.ui.date_format,
        snapshot.ui.time_format.as_str(),
        snapshot.ui.folder_brackets,
        snapshot.ui.confirm_drop,
        snapshot.ui.keep_marks,
        snapshot.ui.rename_selects_extension,
        density_choice_str(snapshot.ui.density),
        icon_size_choice_str(snapshot.ui.icon_size),
        cursor_style_choice_str(snapshot.ui.cursor_style),
        selection_style_choice_str(snapshot.ui.selection_style),
        snapshot.ui.selection_opacity,
        snapshot.ui.row_hover,
        snapshot.ui.row_hover_color.as_str(),
        snapshot.ui.background.as_str(),
        snapshot.ui.accent,
        snapshot.ui.system_dark_theme.as_str(),
        snapshot.ui.file_icon_set.as_str(),
        snapshot.ui.toolbar_icon_set.as_str(),
        snapshot.ui.folder_color,
        snapshot.ui.native_app_icons,
        snapshot.ui.icon_pack,
        snapshot.ui.pinned_commands,
        snapshot.ui.column_widths.map_or_else(
            || "auto".to_owned(),
            |w| format!("{},{},{}", w.ext, w.size, w.modified)
        ),
        snapshot.ui.auto_view,
        snapshot.ui.thumbnail_size.as_str(),
        snapshot.ui.thumbnail_cache_max_mb,
        snapshot.ui.default_column_set.as_str(),
        keymap_preset_str(snapshot.keymap.preset),
        match snapshot.keymap.quick_search {
            quickthorn_api::QuickSearchMode::Typing => "typing",
            quickthorn_api::QuickSearchMode::CtrlAlt => "ctrl_alt",
            quickthorn_api::QuickSearchMode::Off => "off",
            quickthorn_api::QuickSearchMode::CommandLine => "command_line",
        },
        snapshot.tools.editor,
        snapshot.tools.shell.as_deref().unwrap_or(""),
        snapshot.tools.terminal.as_deref().unwrap_or(""),
        snapshot.tools.open_created_file_in_editor,
        serde_json::json!(snapshot.tools.editor_line_args),
        viewer_default_mode_str(snapshot.viewer.default_mode),
        snapshot.viewer.wrap_f3,
        snapshot.viewer.wrap_quick_view,
        snapshot.viewer.maximized_f3,
        snapshot.panel.show_hidden,
        sort_key_str(snapshot.panel.sort_key),
        sort_direction_str(snapshot.panel.sort_direction),
        snapshot.safety.confirm_permanent_delete,
        snapshot.safety.confirm_trash,
        snapshot.safety.offer_elevated_retry,
        snapshot.find.record_recent_searches,
        match snapshot.find.use_system_index {
            quickthorn_api::FindIndexSetting::Off => "off",
            quickthorn_api::FindIndexSetting::Auto => "auto",
        },
        snapshot.favorites.record_health,
        snapshot.navigation.record_recent_folders,
        snapshot.navigation.folder_suggestions,
        snapshot.navigation.suggest_network_folders,
        snapshot.navigation.suggest_removable_folders,
        snapshot.navigation.suggestion_exclusions,
        snapshot.navigation.project_places,
        snapshot.history.keep_days,
        snapshot.history.keep_jobs,
        snapshot.ops.undo_max_steps,
        snapshot.ops.undo_backup_max_mb,
        snapshot.archive.remember_passwords.as_str(),
        snapshot.performance.write_mode.as_str(),
        snapshot.performance.ntfs_mft_scan,
        snapshot.clipboard.clear_after.as_str(),
        snapshot.clipboard.skip_history,
        snapshot.updates.check,
        git_enabled,
        git_dim_ignored,
        vcs_badge_position.as_str(),
        svn_enabled(&mut ws, &ctx)?,
        vcs_quick_actions_enabled(&mut ws, &ctx)?,
    ))
}

/// Git preferences reported by the core through `Query::GitSettings`.
fn git_settings(
    ws: &mut Workspace,
    ctx: &DispatchContext,
) -> Result<(bool, bool, quickthorn_api::VcsBadgePosition), CliError> {
    match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::GitSettings)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::GitSettings {
            enabled,
            dim_ignored,
            badge_position,
            ..
        } => Ok((enabled, dim_ignored, badge_position)),
        other => unreachable!("Query::GitSettings answers with GitSettings, got {other:?}"),
    }
}

/// `[vcs] svn` as core reports it (`Query::SvnSettings`).
fn svn_enabled(ws: &mut Workspace, ctx: &DispatchContext) -> Result<bool, CliError> {
    match handle_query(Some(ws), &ctx.registry, &ctx.keymap, Query::SvnSettings)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::SvnSettings { enabled, .. } => Ok(enabled),
        other => unreachable!("Query::SvnSettings answers with SvnSettings, got {other:?}"),
    }
}

/// `[vcs] quick_actions` as core reports it (`Query::VcsQuickActionsSettings`).
fn vcs_quick_actions_enabled(ws: &mut Workspace, ctx: &DispatchContext) -> Result<bool, CliError> {
    match handle_query(
        Some(ws),
        &ctx.registry,
        &ctx.keymap,
        Query::VcsQuickActionsSettings,
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::VcsQuickActionsSettings(settings) => Ok(settings.enabled),
        other => unreachable!(
            "Query::VcsQuickActionsSettings answers with VcsQuickActionsSettings, got {other:?}"
        ),
    }
}

/// Valid `settings set` field names, in the order `run_settings_show` prints
/// them — shared by the unknown-field refusal so the two never drift apart.
const SETTINGS_FIELD_NAMES: &str =
    "ui.theme, ui.first_run_seen, ui.pane_split_percent, ui.fn_bar_hidden, ui.command_dock, ui.folder_tree, ui.context_menu, ui.mouse_back_button, ui.right_click_selects, ui.exact_sizes, ui.date_format, ui.time_format, ui.folder_brackets, ui.confirm_drop, ui.keep_marks, ui.rename_selects_extension, ui.density, \
     ui.icon_size, ui.cursor_style, ui.selection_style, ui.selection_opacity, ui.row_hover, ui.row_hover_color, ui.background, ui.accent, ui.system_dark_theme, ui.file_icon_set, ui.toolbar_icon_set, ui.folder_color, ui.native_app_icons, ui.icon_pack, ui.pinned_commands, ui.column_widths, \
     ui.auto_view, ui.thumbnail_size, ui.thumbnail_cache_max_mb, ui.default_column_set, \
     keymap.preset, keymap.quick_search, tools.editor, tools.shell, tools.terminal, tools.editor_rules, tools.editor_line_args, tools.open_created_file_in_editor, tools.remote_edit_sync_mode, tools.remote_edit_max_bytes, viewer.default_mode, viewer.wrap_f3, viewer.wrap_quick_view, \
     viewer.maximized_f3, \
     panel.show_hidden, panel.sort_key, panel.sort_direction, safety.confirm_permanent_delete, safety.confirm_trash, safety.offer_elevated_retry, \
     find.record_recent_searches, find.use_system_index, archive.remember_passwords, performance.write_mode, performance.ntfs_mft_scan, clipboard.clear_after, clipboard.skip_history, updates.check, favorites.record_health, navigation.record_recent_folders, \
     navigation.folder_suggestions, navigation.suggest_network_folders, \
     navigation.suggest_removable_folders, navigation.suggestion_exclusions, \
     navigation.project_places, transfer.verify, transfer.speed_limit, history.keep_days, history.keep_jobs, ops.undo_max_steps, ops.undo_backup_max_mb, vcs.git, vcs.git_dim_ignored, vcs.badge_position, vcs.svn, vcs.quick_actions";

/// Parse a settings boolean value strictly (`true`/`false`), naming `field`
/// on refusal. Shared by every boolean settings field rather than repeating
/// the same parse at each key.
fn parse_string_array_value(field: &str, value: &str) -> Result<Vec<String>, CliError> {
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|_| {
        CliError::Msg(format!(
            "invalid value `{value}` for {field}: expected a JSON array of strings"
        ))
    })?;
    let serde_json::Value::Array(items) = parsed else {
        return Err(CliError::Msg(format!(
            "invalid value `{value}` for {field}: expected a JSON array of strings"
        )));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            serde_json::Value::String(entry) => out.push(entry),
            other => {
                return Err(CliError::Msg(format!(
                    "invalid entry `{other}` for {field}: expected a string"
                )));
            }
        }
    }
    Ok(out)
}

fn parse_suggestion_exclusions_value(value: &str) -> Result<Vec<String>, CliError> {
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|_| {
        CliError::Msg(format!(
            "invalid value `{value}` for navigation.suggestion_exclusions: expected a JSON array of strings"
        ))
    })?;
    let serde_json::Value::Array(items) = parsed else {
        return Err(CliError::Msg(format!(
            "invalid value `{value}` for navigation.suggestion_exclusions: expected a JSON array of strings"
        )));
    };
    let mut patterns = Vec::with_capacity(items.len());
    for item in items {
        match item {
            serde_json::Value::String(pattern) => patterns.push(pattern),
            other => {
                return Err(CliError::Msg(format!(
                    "invalid entry `{other}` for navigation.suggestion_exclusions: expected a string"
                )));
            }
        }
    }
    let home = {
        let path = quickthorn_core::suggestions::SuggestionRoots::from_process().home;
        let text = path.to_string_lossy();
        if text.is_empty() {
            "/".to_owned()
        } else {
            text.into_owned()
        }
    };
    let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    if let Err(err) = quickthorn_core::suggestions::compile_exclusions(&refs, &home) {
        return Err(CliError::Msg(match err {
            quickthorn_core::suggestions::SuggestionStoreError::InvalidPattern { entry } => {
                format!(
                "invalid value `{entry}` for navigation.suggestion_exclusions: pattern is not valid"
            )
            }
            quickthorn_core::suggestions::SuggestionStoreError::ExclusionLimit { max } => format!(
                "invalid value for navigation.suggestion_exclusions: at most {max} patterns"
            ),
            other => format!("invalid value for navigation.suggestion_exclusions: {other}"),
        }));
    }
    Ok(patterns)
}

fn parse_settings_bool(field: &str, value: &str) -> Result<bool, CliError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(CliError::Msg(format!(
            "invalid value `{other}` for {field}: expected `true` or `false`"
        ))),
    }
}

/// Set one settings field via `Command::UpdateSettings`.
///
/// `field` is one of [`SETTINGS_FIELD_NAMES`]; anything else is refused
/// naming the valid fields. The enumerated fields (`ui.theme`,
/// `keymap.preset`, `viewer.default_mode`, `panel.sort_key`,
/// `panel.sort_direction`) are passed through as plain strings, unvalidated
/// by the CLI — core's typed refusal (`SettingsUnknownTheme` /
/// `SettingsInvalidChoice`) is what rejects an out-of-set value and leaves
/// the stored settings untouched, so the CLI never duplicates the schema's
/// accepted sets. `tools.editor` is freeform. Boolean values are parsed
/// strictly via [`parse_settings_bool`].
pub fn run_settings_set(
    field: &str,
    value: &str,
    store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_settings_set_with(field, value, store, None)
}

/// [`run_settings_set`] with the saved-searches store the workspace attaches
/// (`--saved-searches-store`; default `data_dir()/saved-searches.json`):
/// `find.record_recent_searches false` clears that store's recent-searches
/// history before the setting is saved, and says so.
pub fn run_settings_set_with(
    field: &str,
    value: &str,
    store: Option<PathBuf>,
    saved_searches_store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_settings_set_with_suggestions(field, value, store, saved_searches_store, None)
}

fn run_settings_set_with_suggestions(
    field: &str,
    value: &str,
    store: Option<PathBuf>,
    saved_searches_store: Option<PathBuf>,
    suggestions_store: Option<PathBuf>,
) -> Result<String, CliError> {
    settings_cli::set(
        field,
        value,
        store,
        saved_searches_store,
        suggestions_store,
        settings_cli::SettingsOutput::default(),
    )
}

fn parse_history_limit(field: &str, value: &str, expected: &str) -> Result<u32, CliError> {
    value.parse().map_err(|_| {
        quickthorn_core::CoreError::SettingsInvalidChoice {
            key: field.to_owned(),
            value: value.to_owned(),
            expected: expected.to_owned(),
        }
        .into()
    })
}

/// The command that saves one `settings set` field.
fn settings_command(field: &str, value: &str) -> Result<Command, CliError> {
    if let Some(command) = edit_sessions_cli::settings_command(field, value)? {
        return Ok(command);
    }
    match ops_settings_command(field, value)? {
        Some(command) => Ok(command),
        None => settings_update_command(field, value),
    }
}

/// `ops.*` undo stack limits, as an `UpdateSettings` carrying only that
/// field. Core checks the range; a non-number is refused here.
fn ops_settings_command(field: &str, value: &str) -> Result<Option<Command>, CliError> {
    let (key, max) = match field {
        "ops.undo_max_steps" => ("undo_max_steps", quickthorn_core::UNDO_MAX_STEPS_LIMIT),
        "ops.undo_backup_max_mb" => (
            "undo_backup_max_mb",
            quickthorn_core::UNDO_BACKUP_MAX_MB_LIMIT,
        ),
        _ => return Ok(None),
    };
    let limit = parse_history_limit(field, value, &format!("1..={max}"))?;
    serde_json::from_value(serde_json::json!({"UpdateSettings": {"ops": {key: limit}}}))
        .map(Some)
        .map_err(|error| CliError::Msg(error.to_string()))
}

fn settings_update_command(field: &str, value: &str) -> Result<Command, CliError> {
    if field == "ui.folder_tree" {
        let layout = quickthorn_core::parse_folder_tree_layout(value)
            .map_err(quickthorn_core::CoreError::from)?;
        return Ok(Command::SetFolderTreeLayout { layout });
    }
    if field == "vcs.badge_position" {
        let position = match value {
            "right" => quickthorn_api::VcsBadgePosition::Right,
            "left" => quickthorn_api::VcsBadgePosition::Left,
            _ => {
                return Err(CliError::Msg(format!(
                    "invalid value `{value}` for vcs.badge_position: expected right or left"
                )));
            }
        };
        return Ok(Command::SetVcsBadgePosition { position });
    }
    if field == "ui.pinned_commands" {
        let pinned_commands = parse_string_array_value(field, value)?;
        return Ok(Command::SetPinnedCommands { pinned_commands });
    }
    if matches!(
        field,
        "vcs.git" | "vcs.git_dim_ignored" | "vcs.svn" | "vcs.quick_actions"
    ) {
        // Use the same guarded commands as the desktop and TUI switches.
        let enabled = parse_settings_bool(field, value)?;
        return Ok(match field {
            "vcs.git" => Command::SetGitEnabled { enabled },
            "vcs.git_dim_ignored" => Command::SetGitDimIgnored { enabled },
            "vcs.quick_actions" => Command::SetVcsQuickActionsEnabled { enabled },
            _ => Command::SetSvnEnabled { enabled },
        });
    }
    let mut transfer = quickthorn_api::TransferSettingsUpdate::default();
    let mut theme = None;
    let mut first_run_seen = None;
    let mut pane_split_percent = None;
    let mut column_widths = None;
    let mut fn_bar_hidden = None;
    let mut command_dock = None;
    let mut shell = None;
    let mut terminal = None;
    let mut preset = None;
    let mut quick_search = None;
    let mut editor = None;
    let mut editor_rules = None;
    let mut editor_line_args = None;
    let mut open_created_file_in_editor = None;
    let mut default_mode = None;
    let mut wrap_f3 = None;
    let mut wrap_quick_view = None;
    let mut maximized_f3 = None;
    let mut show_hidden = None;
    let mut sort_key = None;
    let mut sort_direction = None;
    let mut confirm_permanent_delete = None;
    let mut confirm_trash = None;
    let mut offer_elevated_retry = None;
    let mut density = None;
    let mut icon_size = None;
    let mut cursor_style = None;
    let mut selection_style = None;
    let mut selection_opacity = None;
    let mut record_recent_searches = None;
    let mut use_system_index = None;
    let mut remember_passwords = None;
    let mut context_menu = None;
    let mut mouse_back_button = None;
    let mut right_click_selects = None;
    let mut exact_sizes = None;
    let mut date_format = None;
    let mut time_format = None;
    let mut folder_brackets = None;
    let mut confirm_drop = None;
    let mut keep_marks = None;
    let mut rename_selects_extension = None;
    let mut row_hover = None;
    let mut row_hover_color = None;
    let mut background = None;
    let mut accent = None;
    let mut system_dark_theme = None;
    let mut file_icon_set = None;
    let mut toolbar_icon_set = None;
    let mut folder_color = None;
    let mut native_app_icons = None;
    let mut icon_pack = None;
    let mut auto_view = None;
    let mut thumbnail_size = None;
    let mut thumbnail_cache_max_mb = None;
    let mut default_column_set = None;
    let mut performance = quickthorn_api::PerformanceSettingsUpdate::default();
    let mut clipboard = quickthorn_api::ClipboardSettingsUpdate::default();
    let mut updates = None;
    let mut record_health = None;
    let mut record_recent_folders = None;
    let mut folder_suggestions = None;
    let mut suggest_network_folders = None;
    let mut suggest_removable_folders = None;
    let mut suggestion_exclusions = None;
    let mut project_places = None;
    let mut history_keep_days = None;
    let mut history_keep_jobs = None;

    match field {
        "ui.theme" => theme = Some(value.to_owned()),
        "ui.density" => density = Some(value.to_owned()),
        "ui.icon_size" => icon_size = Some(value.to_owned()),
        "ui.cursor_style" => cursor_style = Some(value.to_owned()),
        "ui.selection_style" => selection_style = Some(value.to_owned()),
        "ui.selection_opacity" => {
            selection_opacity = Some(value.parse::<i64>().map_err(|_| {
                CliError::Msg(format!(
                    "invalid value `{value}` for {field}: expected an integer"
                ))
            })?)
        }
        "ui.first_run_seen" => first_run_seen = Some(parse_settings_bool(field, value)?),
        "ui.pane_split_percent" => {
            pane_split_percent = Some(value.parse::<i64>().map_err(|_| {
                CliError::Msg(format!(
                    "invalid value `{value}` for {field}: expected an integer"
                ))
            })?)
        }
        "ui.column_widths" => {
            let invalid = || {
                CliError::Msg(format!(
                    "invalid value `{value}` for {field}: expected <ext>,<size>,<modified> \
                     as three non-negative integers"
                ))
            };
            let parts: Vec<u16> = value
                .split(',')
                .map(|part| part.trim().parse::<u16>().map_err(|_| invalid()))
                .collect::<Result<_, _>>()?;
            let [ext, size, modified] = parts[..] else {
                return Err(invalid());
            };
            column_widths = Some(quickthorn_api::ColumnWidths {
                ext,
                size,
                modified,
            });
        }
        "ui.command_dock" => command_dock = Some(parse_settings_bool(field, value)?),
        "ui.context_menu" => context_menu = Some(value.to_owned()),
        "ui.mouse_back_button" => mouse_back_button = Some(value.to_owned()),
        "ui.right_click_selects" => {
            right_click_selects = Some(parse_settings_bool(field, value)?);
        }
        "ui.exact_sizes" => {
            exact_sizes = Some(parse_settings_bool(field, value)?);
        }
        "ui.date_format" => date_format = Some(value.to_owned()),
        "ui.time_format" => time_format = Some(value.to_owned()),
        "ui.folder_brackets" => {
            folder_brackets = Some(parse_settings_bool(field, value)?);
        }
        "ui.confirm_drop" => {
            confirm_drop = Some(parse_settings_bool(field, value)?);
        }
        "ui.keep_marks" => {
            keep_marks = Some(parse_settings_bool(field, value)?);
        }
        "ui.rename_selects_extension" => {
            rename_selects_extension = Some(parse_settings_bool(field, value)?);
        }
        "ui.file_icon_set" => file_icon_set = Some(value.to_owned()),
        "ui.toolbar_icon_set" => toolbar_icon_set = Some(value.to_owned()),
        "ui.folder_color" => folder_color = Some(value.to_owned()),
        "ui.native_app_icons" => native_app_icons = Some(parse_settings_bool(field, value)?),
        "ui.icon_pack" => {
            icon_pack = Some(serde_json::from_str(value).map_err(|_| {
                CliError::Msg(
                    "ui.icon_pack expects a JSON object of file roles and SVG paths".into(),
                )
            })?)
        }
        "ui.row_hover" => row_hover = Some(parse_settings_bool(field, value)?),
        "ui.row_hover_color" => row_hover_color = Some(value.to_owned()),
        "ui.background" => background = Some(value.to_owned()),
        "ui.accent" => accent = Some(value.to_owned()),
        "ui.system_dark_theme" => system_dark_theme = Some(value.to_owned()),
        "ui.auto_view" => auto_view = Some(parse_settings_bool(field, value)?),
        "ui.thumbnail_size" => thumbnail_size = Some(value.to_owned()),
        "ui.thumbnail_cache_max_mb" => {
            thumbnail_cache_max_mb = Some(value.parse::<i64>().map_err(|_| {
                CliError::Msg(format!(
                    "invalid value `{value}` for {field}: expected an integer"
                ))
            })?)
        }
        "ui.default_column_set" => default_column_set = Some(value.to_owned()),
        "ui.fn_bar_hidden" => fn_bar_hidden = Some(parse_settings_bool(field, value)?),
        "keymap.preset" => preset = Some(value.to_owned()),
        "keymap.quick_search" => {
            quick_search = Some(match value {
                "typing" => quickthorn_api::QuickSearchMode::Typing,
                "ctrl_alt" => quickthorn_api::QuickSearchMode::CtrlAlt,
                "off" => quickthorn_api::QuickSearchMode::Off,
                "command_line" => quickthorn_api::QuickSearchMode::CommandLine,
                _ => {
                    return Err(CliError::Msg(
                        "keymap.quick_search expects typing, ctrl_alt, off or command_line".into(),
                    ))
                }
            })
        }
        "tools.shell" => shell = Some(value.to_owned()),
        "tools.terminal" => terminal = Some(value.to_owned()),
        "tools.editor" => editor = Some(value.to_owned()),
        "tools.editor_line_args" => {
            let args = if value == "unset" {
                None
            } else {
                serde_json::from_str::<Option<Vec<String>>>(value).map_err(|err| {
                    CliError::Msg(format!(
                        "{field} expects a JSON array of strings or null to clear it ({err})"
                    ))
                })?
            };
            editor_line_args = Some(args);
        }
        "tools.editor_rules" => {
            let parsed: Vec<quickthorn_api::EditorRuleSnapshot> =
                serde_json::from_str(value).map_err(|err| {
                    CliError::Msg(format!(
                        "invalid value `{value}` for tools.editor_rules: expected a JSON array of {{\"extensions\":[...],\"editor\":\"...\"}} ({err})"
                    ))
                })?;
            editor_rules = Some(parsed);
        }
        "tools.open_created_file_in_editor" => {
            open_created_file_in_editor = Some(parse_settings_bool(field, value)?);
        }
        "viewer.default_mode" => default_mode = Some(value.to_owned()),
        "viewer.wrap_f3" => wrap_f3 = Some(parse_settings_bool(field, value)?),
        "viewer.wrap_quick_view" => wrap_quick_view = Some(parse_settings_bool(field, value)?),
        "viewer.maximized_f3" => maximized_f3 = Some(parse_settings_bool(field, value)?),
        "panel.show_hidden" => show_hidden = Some(parse_settings_bool(field, value)?),
        "panel.sort_key" => sort_key = Some(value.to_owned()),
        "panel.sort_direction" => sort_direction = Some(value.to_owned()),
        "safety.confirm_permanent_delete" => {
            confirm_permanent_delete = Some(parse_settings_bool(field, value)?)
        }
        "safety.offer_elevated_retry" => {
            offer_elevated_retry = Some(parse_settings_bool(field, value)?)
        }
        "safety.confirm_trash" => confirm_trash = Some(parse_settings_bool(field, value)?),
        "find.record_recent_searches" => {
            record_recent_searches = Some(parse_settings_bool(field, value)?)
        }
        "find.use_system_index" => use_system_index = Some(Box::new(value.to_owned())),
        "archive.remember_passwords" => remember_passwords = Some(value.to_owned()),
        "clipboard.clear_after" => clipboard.clear_after = Some(value.to_owned()),
        "clipboard.skip_history" => {
            clipboard.skip_history = Some(parse_settings_bool(field, value)?)
        }
        "updates.check" => {
            updates = Some(quickthorn_api::UpdatesSettingsUpdate {
                check: Some(parse_settings_bool(field, value)?),
            })
        }
        "performance.write_mode" => performance.write_mode = Some(value.to_owned()),
        "performance.ntfs_mft_scan" => {
            performance.ntfs_mft_scan = Some(parse_settings_bool(field, value)?)
        }
        "favorites.record_health" => record_health = Some(parse_settings_bool(field, value)?),
        "navigation.record_recent_folders" => {
            record_recent_folders = Some(parse_settings_bool(field, value)?)
        }
        "navigation.folder_suggestions" => {
            folder_suggestions = Some(parse_settings_bool(field, value)?)
        }
        "navigation.suggest_network_folders" => {
            suggest_network_folders = Some(parse_settings_bool(field, value)?)
        }
        "navigation.suggest_removable_folders" => {
            suggest_removable_folders = Some(parse_settings_bool(field, value)?)
        }
        "navigation.suggestion_exclusions" => {
            suggestion_exclusions = Some(parse_suggestion_exclusions_value(value)?)
        }
        "navigation.project_places" => project_places = Some(parse_settings_bool(field, value)?),
        "transfer.verify" => transfer.verify = Some(parse_settings_bool(field, value)?),
        "transfer.speed_limit" => {
            transfer.speed_limit = Some(transfer_cli::parse_speed_limit(value)?);
        }
        "history.keep_days" => {
            history_keep_days = Some(parse_history_limit(field, value, "0..=3650")?)
        }
        "history.keep_jobs" => {
            history_keep_jobs = Some(parse_history_limit(field, value, "10..=100000")?)
        }
        other => {
            return Err(CliError::Msg(format!(
                "unknown settings field `{other}` (valid fields: {SETTINGS_FIELD_NAMES})"
            )));
        }
    };

    Ok(Command::UpdateSettings {
        quick_search,
        theme,
        first_run_seen,
        pane_split_percent,
        column_widths,
        fn_bar_hidden,
        dock: Box::new(quickthorn_api::SettingsUpdateExtras {
            context_menu,
            mouse_back_button,
            right_click_selects,
            exact_sizes,
            date_format,
            time_format,
            folder_brackets,
            confirm_drop,
            keep_marks,
            rename_selects_extension,
            row_hover,
            row_hover_color,
            background,
            accent,
            system_dark_theme,
            file_icon_set,
            toolbar_icon_set,
            folder_color,
            native_app_icons,
            icon_pack,
            auto_view,
            thumbnail_size,
            thumbnail_cache_max_mb,
            default_column_set,
            remember_passwords,
            performance: (performance != quickthorn_api::PerformanceSettingsUpdate::default())
                .then_some(performance),
            clipboard: (clipboard != quickthorn_api::ClipboardSettingsUpdate::default())
                .then_some(clipboard),
            updates,
            transfer: (transfer != quickthorn_api::TransferSettingsUpdate::default())
                .then_some(transfer),
            ops: None,
            cmdline: quickthorn_api::CmdlineSettingsUpdate {
                command_dock,
                shell,
                terminal,
            },
            editor_line_args,
            ..Default::default()
        }),
        preset,
        editor,
        editor_rules,
        open_created_file_in_editor,
        default_mode,
        wrap_f3,
        wrap_quick_view,
        maximized_f3,
        show_hidden,
        sort_key,
        sort_direction,
        confirm_permanent_delete,
        confirm_trash,
        offer_elevated_retry,
        density,
        icon_size,
        cursor_style,
        selection_style,
        selection_opacity,
        record_recent_searches,
        use_system_index,
        record_health,
        record_recent_folders,
        folder_suggestions,
        suggest_network_folders,
        suggest_removable_folders,
        suggestion_exclusions: suggestion_exclusions.map(Vec::into_boxed_slice),
        project_places,
        history_keep_days,
        history_keep_jobs,
        dry_run: None,
        pinned_commands: None,
    })
}

/// A short-lived workspace on a temp root with the connections store attached
/// — `Query::Connections` dispatch against it (same pattern as
/// [`open_settings_workspace`]).
fn open_connections_workspace(
    store: Option<PathBuf>,
) -> Result<(Workspace, DispatchContext, tempfile::TempDir), CliError> {
    let root = tempfile::tempdir()
        .map_err(|e| CliError::Msg(format!("temp root for connections list: {e}")))?;
    let marker = root.path().join(".quickthorn-cli-root");
    std::fs::write(&marker, b"")?;
    let conn_store = connection_store_from_flag(store)?;
    let (mut ws, ctx) = open_workspace_pair_with_drives(root.path(), DriveCache::native(), None)?;
    ws.set_connection_store(conn_store);
    Ok((ws, ctx, root))
}

/// A short-lived workspace on a temp root with the settings store attached
/// — `Query::Settings` / `Command::UpdateSettings` dispatch against it.
fn open_settings_workspace(
    store: Option<PathBuf>,
) -> Result<(Workspace, DispatchContext, tempfile::TempDir), CliError> {
    let root =
        tempfile::tempdir().map_err(|e| CliError::Msg(format!("temp root for settings: {e}")))?;
    // Seed a file so canonicalize succeeds on empty dirs where needed.
    let marker = root.path().join(".quickthorn-cli-root");
    std::fs::write(&marker, b"")?;
    let settings_store = settings_store_from_flag(store)?;
    let (mut ws, ctx) =
        open_workspace_pair_with_drives(root.path(), DriveCache::native(), Some(&settings_store))?;
    ws.set_settings_store(settings_store);
    Ok((ws, ctx, root))
}

/// Render a wire [`quickthorn_api::ThemeChoice`] with the settings file's own
/// spelling, so CLI output and a hand-edited `settings.toml` agree.
fn theme_choice_str(theme: quickthorn_api::ThemeChoice) -> &'static str {
    match theme {
        quickthorn_api::ThemeChoice::System => "system",
        quickthorn_api::ThemeChoice::Dark => "dark",
        quickthorn_api::ThemeChoice::Light => "light",
        quickthorn_api::ThemeChoice::NightQuickthorn => "night-quickthorn",
    }
}

fn density_choice_str(density: quickthorn_api::DensityChoice) -> &'static str {
    match density {
        quickthorn_api::DensityChoice::Compact => "compact",
        quickthorn_api::DensityChoice::Default => "default",
        quickthorn_api::DensityChoice::Comfortable => "comfortable",
    }
}

fn icon_size_choice_str(icon_size: quickthorn_api::IconSizeChoice) -> &'static str {
    match icon_size {
        quickthorn_api::IconSizeChoice::Small => "small",
        quickthorn_api::IconSizeChoice::Medium => "medium",
        quickthorn_api::IconSizeChoice::Large => "large",
    }
}

fn cursor_style_choice_str(cursor_style: quickthorn_api::CursorStyleChoice) -> &'static str {
    match cursor_style {
        quickthorn_api::CursorStyleChoice::Outline => "outline",
        quickthorn_api::CursorStyleChoice::Thin => "thin",
        quickthorn_api::CursorStyleChoice::Bar => "bar",
        quickthorn_api::CursorStyleChoice::Underline => "underline",
    }
}

fn selection_style_choice_str(
    selection_style: quickthorn_api::SelectionStyleChoice,
) -> &'static str {
    match selection_style {
        quickthorn_api::SelectionStyleChoice::Fill => "fill",
        quickthorn_api::SelectionStyleChoice::Square => "square",
        quickthorn_api::SelectionStyleChoice::Bar => "bar",
        quickthorn_api::SelectionStyleChoice::Minimal => "minimal",
    }
}

/// Render a wire [`quickthorn_api::KeymapPreset`] with the settings file's own
/// spelling — see [`theme_choice_str`].
fn keymap_preset_str(preset: quickthorn_api::KeymapPreset) -> &'static str {
    match preset {
        quickthorn_api::KeymapPreset::QuickthornDefault => "quickthorn-default",
        quickthorn_api::KeymapPreset::VanillaTc => "vanilla-tc",
    }
}

/// Render a wire [`quickthorn_api::ViewerDefaultMode`] with the settings file's
/// own spelling — see [`theme_choice_str`].
fn viewer_default_mode_str(mode: quickthorn_api::ViewerDefaultMode) -> &'static str {
    match mode {
        quickthorn_api::ViewerDefaultMode::Auto => "auto",
        quickthorn_api::ViewerDefaultMode::Text => "text",
        quickthorn_api::ViewerDefaultMode::Hex => "hex",
    }
}

/// Render a wire [`ApiSortKey`] with the settings file's own spelling — see
/// [`theme_choice_str`].
fn sort_key_str(key: ApiSortKey) -> &'static str {
    match key {
        ApiSortKey::Name => "name",
        ApiSortKey::Ext => "ext",
        ApiSortKey::Size => "size",
        ApiSortKey::Mtime => "mtime",
    }
}

/// Render a wire [`ApiSortDirection`] with the settings file's own spelling
/// — see [`theme_choice_str`].
fn sort_direction_str(direction: ApiSortDirection) -> &'static str {
    match direction {
        ApiSortDirection::Asc => "asc",
        ApiSortDirection::Desc => "desc",
    }
}

#[allow(clippy::too_many_arguments)]
fn run_connections_connect(
    nickname: &str,
    store: Option<PathBuf>,
    password: Option<&RedactedString>,
    insecure_accept_any_host_key: bool,
    accept_new_host_key: bool,
    known_hosts: Option<&Path>,
    root: Option<&Path>,
    drives_fixture: Option<&Path>,
    opener: Option<Arc<dyn SystemOpener>>,
) -> Result<String, CliError> {
    let store = connection_store_from_flag(store)?;
    let _ephemeral_root;
    let root_path = match root {
        Some(path) => path,
        None => {
            _ephemeral_root = tempfile::tempdir()
                .map_err(|e| CliError::Msg(format!("temp root for connections connect: {e}")))?;
            // Seed a file so canonicalize succeeds on empty dirs where needed.
            let marker = _ephemeral_root.path().join(".quickthorn-cli-root");
            std::fs::write(&marker, b"")?;
            _ephemeral_root.path()
        }
    };

    let drives = match drives_fixture {
        Some(path) => load_drives_fixture(path)?,
        None => DriveCache::native(),
    };
    let (mut ws, _ctx) = open_workspace_pair_with_drives(root_path, drives, None)?;
    if let Some(opener) = opener {
        ws.set_system_opener(opener);
    }
    ws.set_connection_store(store);

    if let Some(pass) = password {
        let saved = ws
            .connection_store()
            .ok_or_else(|| CliError::Msg("no connection store configured".into()))?
            .get(nickname)?;
        let fake = Arc::new(FakeCredentialStore::new());
        let (service, account) = saved.credential_key();
        fake.set(service, &account, pass.as_ref())
            .map_err(|e| CliError::Msg(format!("fake credential seed failed: {e}")))?;
        ws.set_credential_store(fake as Arc<dyn CredentialStore>);
    }

    let id = ws.connect_saved(
        nickname,
        &AutoReconnectOptions {
            insecure_accept_any_host_key,
            accept_new_host_key,
            known_hosts_path: known_hosts.map(Path::to_path_buf),
        },
    )?;
    let mut out = format!("connected: nickname={nickname} id={id}\n");
    for loc in ws.list_locations(false) {
        if loc.id == id {
            out.push_str(&format_location_line(&loc));
        }
    }
    Ok(out)
}

/// Start the embedded SFTP fixture server and print connection parameters.
///
/// Blocks until the process is killed (the e2e script starts this as a
/// background job and `kill`s it after the browse assertions). Offline —
/// listens on `127.0.0.1` with an ephemeral port; no Docker or public hosts.
///
/// On Unix, **SIGUSR1** calls [`FixtureServer::disconnect_clients`] without
/// stopping the accept loop and prints `SFTP_FIXTURE_DISCONNECT` (reconnect
/// e2e mid-transfer control). SIGINT/SIGTERM keep default terminate behaviour.
pub fn run_sftp_fixture() -> Result<(), CliError> {
    use quickthorn_vfs::sftp_fixture::{FixtureNode, FixtureServer, FIXTURE_PASS, FIXTURE_USER};
    use std::io::Write as _;

    const MARKER: &str = "remote-marker.txt";
    let server = FixtureServer::start(&[(MARKER, FixtureNode::File(b"e2e-ok"))]);
    let addr = server.addr();
    let root = server.root_path().display();
    // Key and agent sign-in: an accepted private key file, and a test agent
    // holding it (pass `agent=` as `SSH_AUTH_SOCK`).
    let key_file = server.client_key_path();
    let agent = server.start_agent();
    println!(
        "SFTP_FIXTURE host={} port={} user={} password={} marker={MARKER} root={root} key_file={} agent={}",
        addr.ip(),
        addr.port(),
        FIXTURE_USER,
        FIXTURE_PASS,
        key_file.display(),
        agent.socket().display()
    );
    io::stdout().flush()?;

    #[cfg(unix)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};

        static WANT_DISCONNECT: AtomicBool = AtomicBool::new(false);

        extern "C" fn on_sigusr1(_: libc::c_int) {
            WANT_DISCONNECT.store(true, Ordering::SeqCst);
        }

        // SAFETY: installs an async-signal-safe flag store; the main loop
        // performs disconnect_clients outside the handler.
        unsafe {
            libc::signal(libc::SIGUSR1, on_sigusr1 as *const () as usize);
        }

        loop {
            if WANT_DISCONNECT.swap(false, Ordering::SeqCst) {
                server.disconnect_clients();
                println!("SFTP_FIXTURE_DISCONNECT");
                io::stdout().flush()?;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(not(unix))]
    {
        let _keep = server;
        loop {
            std::thread::sleep(Duration::from_secs(60 * 60));
        }
    }
}

/// Resolve one chord against the effective keymap and print the resolved
/// command id (Task 8.4) — `"no binding"` for an unbound chord
/// (never an error: the keymap spec is explicit that an unbound chord
/// "returns no command and raises no error") and `"pending"` for a chord
/// that is a proper prefix of a longer binding (the shipped default map has
/// none today, but the shape is handled rather than assumed away).
///
/// Boundary-review follow-up: `Query::ResolveChord` now exists on the wire
/// specifically because chord resolution had none — `quickthorn-api`'s `Query`
/// enum had no keymap-related variant at all, so the keymap spec's "a
/// frontend forwards keys, it MUST NOT map them to behavior itself" rule
/// couldn't actually be obeyed over a real transport (there was no query TO
/// ask). This now dispatches through `handle_query` with `workspace: None`
/// — chord resolution depends only on the active keymap, not any open
/// directory — sending a length-1 `sequence` (this subcommand only ever
/// resolves one chord at a time; `Query::ResolveChord` itself accepts a
/// growing sequence for multi-key prefix chords, see its doc comment).
///
/// "Effective", not "shipped default": the map is the full composed stack —
/// shipped default, then the preset selected in `settings_store`, then the
/// overrides in `keymap_store`. Both stores are injectable so this
/// subcommand can be pointed at the same files another command wrote,
/// rather than always at the platform data dir. A store that cannot be read
/// is reported on stderr and its layer skipped; the chord still resolves
/// against the layers that did load, and this subcommand still exits 0.
pub fn run_keymap_resolve(
    chord_text: &str,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_keymap_resolve_variant(chord_text, settings_store, keymap_store, false)
}

fn run_keymap_resolve_variant(
    chord_text: &str,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
    terminal: bool,
) -> Result<String, CliError> {
    let settings = settings_store_from_flag(settings_store)?;
    let user = user_keymap_store_from_flag(keymap_store)?;
    let ctx = DispatchContext::with_stores_variant(Some(&settings), Some(&user), terminal)?;
    let result = handle_query(
        None,
        &ctx.registry,
        &ctx.keymap,
        Query::ResolveChord {
            sequence: vec![chord_text.to_string()],
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    let resolution = match result {
        QueryResult::ChordResolution(resolution) => resolution,
        other => unreachable!(
            "Query::ResolveChord always answers with QueryResult::ChordResolution, got {other:?}"
        ),
    };
    let line = match resolution {
        ChordResolution::Command { id, .. } => id,
        ChordResolution::Pending => "pending".to_string(),
        ChordResolution::Unbound => "no binding".to_string(),
    };
    Ok(format!("{line}\n"))
}

/// List the platform-default composition using one loaded favorite snapshot.
pub fn run_commands_list(query: Option<&str>) -> Result<String, CliError> {
    run_keymap_list_variant(query, None, None, None, false)
}

/// Both lists share the core catalog and this renderer. The legacy id/chords
/// column stays first, followed by JSON argument and target maps keyed by chord.
fn render_commands_query(
    context: &StandaloneBindings,
    query: Option<&str>,
) -> Result<String, CliError> {
    let metas = quickthorn_core::commands_snapshot(
        &context.dispatch.registry,
        &context.dispatch.keymap,
        context.favorites.as_ref(),
        query,
    );

    let mut out = String::new();
    for meta in metas {
        if meta.bindings.is_empty() {
            out.push_str(&format!("{} (unbound)", meta.id));
        } else {
            out.push_str(&format!("{} {}", meta.id, meta.bindings.join(" ")));
        }
        let args: std::collections::BTreeMap<_, _> = meta
            .binding_details
            .iter()
            .map(|detail| (&detail.chord, &detail.args))
            .collect();
        let targets: std::collections::BTreeMap<_, _> = meta
            .binding_details
            .iter()
            .map(|detail| (&detail.chord, &detail.target))
            .collect();
        let args = serde_json::to_string(&args).map_err(|error| {
            CliError::Msg(format!("could not serialize binding arguments: {error}"))
        })?;
        let targets = serde_json::to_string(&targets).map_err(|error| {
            CliError::Msg(format!("could not serialize binding targets: {error}"))
        })?;
        out.push_str(&format!("\targs={args}\ttargets={targets}\n"));
    }
    Ok(out)
}

/// List the caller's composition; the legacy wrapper uses the default favorites path.
pub fn run_keymap_list(
    query: Option<&str>,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_keymap_list_variant(query, settings_store, keymap_store, None, false)
}

fn run_keymap_list_variant(
    query: Option<&str>,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
    hotlist_store: Option<PathBuf>,
    terminal: bool,
) -> Result<String, CliError> {
    let context = StandaloneBindings::new(settings_store, keymap_store, hotlist_store, terminal)?;
    render_commands_query(&context, query)
}

/// Existing workspace-backed recovery path for unbinding and resetting overrides.
fn open_keymap_workspace(
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
) -> Result<(Workspace, DispatchContext, tempfile::TempDir), CliError> {
    let root =
        tempfile::tempdir().map_err(|e| CliError::Msg(format!("temp root for keymap: {e}")))?;
    let marker = root.path().join(".quickthorn-cli-root");
    std::fs::write(&marker, b"")?;
    let settings = settings_store_from_flag(settings_store)?;
    let user = user_keymap_store_from_flag(keymap_store)?;
    let ctx = DispatchContext::with_stores(Some(&settings), Some(&user))?;
    let (mut ws, _settings_only_ctx) =
        open_workspace_pair_with_drives(root.path(), DriveCache::native(), Some(&settings))?;
    ws.set_settings_store(settings);
    ws.set_user_keymap_store(user);
    Ok((ws, ctx, root))
}

/// Legacy argument-free wrapper around standalone core binding validation/write.
pub fn run_keymap_set(
    chord: &str,
    command: &str,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_keymap_set_variant(
        chord,
        command,
        serde_json::Value::Null,
        settings_store,
        keymap_store,
        None,
        false,
    )
}

fn run_keymap_set_variant(
    chord: &str,
    command: &str,
    args: serde_json::Value,
    settings_store: Option<PathBuf>,
    keymap_store: Option<PathBuf>,
    hotlist_store: Option<PathBuf>,
    terminal: bool,
) -> Result<String, CliError> {
    let context = StandaloneBindings::new(settings_store, keymap_store, hotlist_store, terminal)?;
    let variant = if terminal {
        quickthorn_core::KeymapVariant::Terminal
    } else {
        quickthorn_core::KeymapVariant::Base
    };
    let (displaced, details, _) = quickthorn_core::rebind_key_detailed(
        context.sources(),
        variant,
        &context.dispatch.registry,
        context.favorites.as_ref(),
        chord,
        command,
        args,
    )
    .map_err(hotlist_cli_error)?;
    let mut out = if displaced.is_empty() {
        format!("bound: {chord} -> {command}\n")
    } else {
        format!(
            "bound: {chord} -> {command} (displaced: {})\n",
            displaced.join(", ")
        )
    };
    if !details.is_empty() {
        out.push_str(&json_record("displaced-bindings", &details)?);
    }
    Ok(out)
}

/// Unbind `chord` (Task 8.2) — `Command::UnbindKey`. Masks the chord in the
/// user overrides store: it resolves to no command afterward regardless of
/// the shipped default or preset beneath it (see [`Command::UnbindKey`]'s
/// doc comment for how that differs from `reset`).
pub fn run_keymap_unset(chord: &str, keymap_store: Option<PathBuf>) -> Result<String, CliError> {
    let (mut ws, ctx, _root) = open_keymap_workspace(None, keymap_store)?;
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::UnbindKey {
            chord: chord.to_owned(),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    Ok(format!("unbound: {chord}\n"))
}

/// Reset one chord's override, or every override when `chord` is `None`
/// (Task 8.2) — `Command::ResetKeymap`.
pub fn run_keymap_reset(
    chord: Option<&str>,
    keymap_store: Option<PathBuf>,
) -> Result<String, CliError> {
    let (mut ws, ctx, _root) = open_keymap_workspace(None, keymap_store)?;
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::ResetKeymap {
            chord: chord.map(str::to_owned),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;
    match chord {
        Some(c) => Ok(format!("reset: {c}\n")),
        None => Ok("reset: all\n".to_owned()),
    }
}

/// Select a keymap preset (Task 8.2) — a thin delegate to
/// [`run_settings_set`] (`"keymap.preset"`), not a parallel implementation.
/// See [`KeymapAction::Preset`]'s doc comment for why.
pub fn run_keymap_preset(
    preset: &str,
    settings_store: Option<PathBuf>,
) -> Result<String, CliError> {
    run_settings_set("keymap.preset", preset, settings_store)
}

/// Enumerate mounted drives/mount roots via `quickthorn-platform`, one root and its
/// available/total capacity per line.
///
/// Predates `quickthorn-api` entirely — there is no wire-level drives/mounts
/// concept (`Query` has no such variant), and `MountTable` (the `quickthorn-vfs`
/// type the real local-disk `ls`/`sort`/`filter`/`watch` resolve paths
/// through) exposes no public enumeration of its own mounts, only
/// `resolve`. `quickthorn_platform::drives::DriveCache` is the actual source of
/// truth `MountTable::platform_local` itself builds from, so this calls it
/// directly rather than inventing a resolve-every-plausible-root workaround
/// through `MountTable`.
fn parse_drive_kind_arg(raw: &str) -> Result<VolumeKind, String> {
    match raw {
        "system" => Ok(VolumeKind::System),
        "local" => Ok(VolumeKind::Local),
        "network" => Ok(VolumeKind::Network),
        other => Err(format!(
            "unknown kind `{other}` (expected system|local|network)"
        )),
    }
}

fn format_binary_bytes(bytes: u64, show_fraction_for_exact_value: bool) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

    let mut unit_index = 0usize;
    let mut divisor = 1u64;
    while unit_index + 1 < UNITS.len() && bytes >= divisor.saturating_mul(1024) {
        unit_index += 1;
        divisor = divisor.saturating_mul(1024);
    }

    if unit_index == 0 {
        return format!("{bytes} B");
    }
    if !show_fraction_for_exact_value && bytes.is_multiple_of(divisor) {
        return format!("{} {}", bytes / divisor, UNITS[unit_index]);
    }
    format!("{:.1} {}", bytes as f64 / divisor as f64, UNITS[unit_index])
}

fn drive_space_text(entry: &DriveEntry) -> String {
    match (entry.available_bytes, entry.total_bytes) {
        (Some(available), Some(total)) => format!(
            "{} free of {}",
            format_binary_bytes(available, true),
            format_binary_bytes(total, false)
        ),
        _ => "space unknown".to_owned(),
    }
}

/// Enumerate drive roots, optionally filtered by [`VolumeKind`].
///
/// When `require_network` is set, only network entries are considered and an
/// empty result is a hard error (operator verify for assisted OS mounts).
pub fn run_drives(
    kind: Option<VolumeKind>,
    require_network: bool,
    drives_fixture: Option<&Path>,
) -> Result<String, CliError> {
    let cache = match drives_fixture {
        Some(path) => load_drives_fixture(path)?,
        None => DriveCache::native(),
    };
    let snapshot = cache.read();
    let filter = if require_network {
        Some(VolumeKind::Network)
    } else {
        kind
    };
    let mut out = String::new();
    let mut matched = 0usize;
    for entry in &snapshot.entries {
        if let Some(want) = filter {
            if entry.kind != want {
                continue;
            }
        }
        matched += 1;
        out.push_str(&entry.root.display().to_string());
        out.push('\t');
        out.push_str(&drive_space_text(entry));
        out.push('\t');
        out.push_str(entry.media.as_str());
        out.push('\n');
    }
    for err in &snapshot.errors {
        // Degrades rather than fails the process (`DriveSnapshot`'s own
        // contract: a single unqueryable candidate must not discard the
        // ones that did enumerate) — still surfaced, not silently dropped.
        eprintln!("warning: {err}");
    }
    if require_network && matched == 0 {
        return Err(CliError::Msg(
            "no network mounts found — mount the share with the OS \
             (e.g. mount.cifs / Finder / Map Network Drive), then re-run \
             `quickthorn-cli drives --kind network`"
                .to_owned(),
        ));
    }
    Ok(out)
}

/// Browse the LAN discovery composite once and print product candidates.
///
/// Uses [`FakeDiscovery`] when `discovery_fixture` is set (CI / product loop);
/// otherwise [`LanDiscoveryProbe`]. Optional `drives_fixture` supplies network
/// Locations for SMB correlation. Discover never registers Locations.
pub fn run_discover(
    discovery_fixture: Option<&Path>,
    drives_fixture: Option<&Path>,
    timeout_ms: u64,
) -> Result<String, CliError> {
    let probe: Arc<dyn DiscoveryProbe> = match discovery_fixture {
        Some(path) => Arc::new(FakeDiscovery::from_json_path(path).map_err(|e| {
            CliError::Msg(format!(
                "cannot load discovery fixture {}: {e}",
                path.display()
            ))
        })?),
        None => Arc::new(LanDiscoveryProbe::new()),
    };

    let network = match drives_fixture {
        Some(path) => {
            let cache = load_drives_fixture(path)?;
            locations_from_snapshot(&cache.read())
                .into_iter()
                .filter(|l| l.kind == LocationKind::Network)
                .collect::<Vec<_>>()
        }
        None => Vec::new(),
    };

    let snapshot = probe.browse(Duration::from_millis(timeout_ms));
    let result = normalize_discovered_result(DiscoverServicesResult {
        candidates: candidates_from_services(&snapshot.services, &network),
        errors: snapshot.errors,
    });
    for err in &result.errors {
        eprintln!("warning: {err}");
    }

    let mut out = String::new();
    for candidate in result.candidates {
        out.push_str(&format_discovered_candidate(&candidate));
        out.push('\n');
    }
    Ok(out)
}

/// Render the shared SMB assistance plan and optionally run the same Open
/// sequence as `locations.open_smb_assist` (no pane): planner mount argv,
/// refresh Locations, success only when a matching network Location is listed.
pub fn run_smb_assist(
    host: &str,
    share: &str,
    open: bool,
    opener: Arc<dyn SystemOpener>,
    drives_fixture: Option<&Path>,
) -> Result<String, CliError> {
    let plan = plan_smb_mount(host, share)?;
    let mut output = format!(
        "os: {}\nurl: {}\ncommand: {}\n",
        plan.os, plan.url, plan.command
    );
    if !open {
        return Ok(output);
    }

    let drives = match drives_fixture {
        Some(path) => load_drives_fixture(path)?,
        None => DriveCache::native(),
    };
    let root = tempfile::tempdir()
        .map_err(|e| CliError::Msg(format!("temp root for smb-assist --open: {e}")))?;
    let marker = root.path().join(".quickthorn-cli-root");
    std::fs::write(&marker, b"")?;
    let (mut ws, ctx) = open_workspace_pair_with_drives(root.path(), drives, None)?;
    ws.set_system_opener(opener);
    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            binding_chord: None,
            id: "locations.open_smb_assist".into(),
            args: serde_json::json!({ "host": host, "share": share }),
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;

    let mut named = false;
    for loc in ws.list_locations(false) {
        if loc.kind != LocationKind::Network {
            continue;
        }
        if loc
            .smb_identity
            .as_ref()
            .is_some_and(|identity| identity.matches_endpoint(host, share))
        {
            output.push_str(&format_location_line(&loc));
            named = true;
        }
    }
    if !named {
        return Err(CliError::Msg(format!(
            "SMB share `{share}` on `{host}` did not appear as a network Location"
        )));
    }
    Ok(output)
}

fn format_discovered_candidate(c: &quickthorn_core::DiscoveredLocationCandidate) -> String {
    let kind = match c.kind {
        DiscoveredKind::Smb => "smb",
        DiscoveredKind::Sftp => "sftp",
        DiscoveredKind::OsMount => "os_mount",
        DiscoveredKind::External => "external",
    };
    match c.kind {
        DiscoveredKind::Sftp => format!(
            "discovered: kind={kind} instance={} host={} port={} hint={}",
            c.instance_name, c.host, c.port, c.hint
        ),
        DiscoveredKind::Smb => {
            let location_id = c.location_id.as_deref().unwrap_or("none");
            format!(
                "discovered: kind={kind} instance={} host={} port={} location_id={location_id} hint={}",
                c.instance_name, c.host, c.port, c.hint
            )
        }
        DiscoveredKind::OsMount | DiscoveredKind::External => format!(
            "discovered: kind={kind} advisory=true instance={} host={} port={} hint={}",
            c.instance_name, c.host, c.port, c.hint
        ),
    }
}

/// Env var scaling every strict §3 budget for `bench --check` (default
/// `1.0`; ≈3 on shared CI runners per design decision 8) — see
/// [`bench_multiplier`].
///
/// `#[cfg(feature = "dev-fixtures")]` (fix-round brief finding 6): `bench`
/// itself only exists behind that feature (see [`run_bench`]'s two
/// definitions below), so without it this constant — and every other
/// bench-only item in this section — is otherwise dead code, which
/// `cargo build -p quickthorn-cli --no-default-features` warned on before this
/// gate existed.
#[cfg(feature = "dev-fixtures")]
const BENCH_MULTIPLIER_ENV: &str = "QUICKTHORN_BENCH_MULTIPLIER";

/// Strict Phase-1 budgets (docs/ARCHITECTURE.md §3, "warm" numbers) that
/// `quickthorn-cli bench` measures against, before `QUICKTHORN_BENCH_MULTIPLIER` scaling.
#[cfg(feature = "dev-fixtures")]
const BENCH_BUDGET_ENUMERATE: Duration = Duration::from_millis(150);
#[cfg(feature = "dev-fixtures")]
const BENCH_BUDGET_RESORT: Duration = Duration::from_millis(50);
#[cfg(feature = "dev-fixtures")]
const BENCH_BUDGET_FILTER: Duration = Duration::from_millis(30);
/// First 50-row History window over 100,000 finished jobs, filtered by path
/// text or by status. Typing in the History path box is the §3 type-to-filter
/// interaction, so both share its 30 ms budget (see `docs/benchmarks.md`
/// § History filter).
#[cfg(feature = "dev-fixtures")]
const BENCH_BUDGET_HISTORY_PATH: Duration = Duration::from_millis(30);
#[cfg(feature = "dev-fixtures")]
const BENCH_BUDGET_HISTORY_STATUS: Duration = Duration::from_millis(30);

/// One measured metric from the `bench` suite: an id (`enumerate`/
/// `re-sort`/`filter-keystroke`), how long it took, and the strict budget it
/// is judged against (before `QUICKTHORN_BENCH_MULTIPLIER` scaling).
#[cfg(feature = "dev-fixtures")]
struct BenchMeasurement {
    id: &'static str,
    elapsed: Duration,
    strict_budget: Duration,
}

#[cfg(feature = "dev-fixtures")]
impl BenchMeasurement {
    fn effective_budget(&self, multiplier: f64) -> Duration {
        self.strict_budget.mul_f64(multiplier)
    }

    fn exceeds_budget(&self, multiplier: f64) -> bool {
        self.elapsed > self.effective_budget(multiplier)
    }

    /// Stable, greppable, single-line, parseable report of this measurement:
    ///
    /// ```text
    /// enumerate: 123.456 ms (budget 150.000 ms x 3.00 = 450.000 ms) OK
    /// ```
    ///
    /// The token right after `"<id>: "` is always the measured milliseconds
    /// as a plain decimal — the one field meant for machine parsing; the
    /// rest is human-readable context. (The format is unchanged by the
    /// min-of-N sampling [`run_bench`] does under `--check`: that changes
    /// which timing lands in `elapsed`, not how it is rendered.) Ends in
    /// `OK` or `OVER BUDGET`
    /// regardless of `--check` (`--check` only decides whether an `OVER
    /// BUDGET` line also fails the process — see [`run_bench`]).
    fn report_line(&self, multiplier: f64) -> String {
        let measured_ms = self.elapsed.as_secs_f64() * 1000.0;
        let strict_ms = self.strict_budget.as_secs_f64() * 1000.0;
        let effective_ms = self.effective_budget(multiplier).as_secs_f64() * 1000.0;
        let verdict = if self.exceeds_budget(multiplier) {
            "OVER BUDGET"
        } else {
            "OK"
        };
        format!(
            "{id}: {measured_ms:.3} ms (budget {strict_ms:.3} ms x {multiplier:.2} = {effective_ms:.3} ms) {verdict}",
            id = self.id,
        )
    }

    /// stderr line for a violated budget under `--check` — names the metric
    /// and both numbers, as the spec scenario requires.
    fn violation_line(&self, multiplier: f64) -> String {
        let measured_ms = self.elapsed.as_secs_f64() * 1000.0;
        let effective_ms = self.effective_budget(multiplier).as_secs_f64() * 1000.0;
        format!(
            "budget violated: `{id}` measured {measured_ms:.3} ms, exceeding the effective budget {effective_ms:.3} ms (strict budget x {multiplier:.2})",
            id = self.id,
        )
    }
}

/// Parse [`BENCH_MULTIPLIER_ENV`] (default `1.0` when unset); non-numeric or
/// `<= 0` is a typed error, per the `--check` semantics in the task spec.
#[cfg(feature = "dev-fixtures")]
fn bench_multiplier() -> Result<f64, CliError> {
    let raw = match std::env::var(BENCH_MULTIPLIER_ENV) {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(1.0),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(CliError::Msg(format!(
                "{BENCH_MULTIPLIER_ENV} must be valid UTF-8"
            )));
        }
    };
    let multiplier: f64 = raw.trim().parse().map_err(|_| {
        CliError::Msg(format!(
            "{BENCH_MULTIPLIER_ENV} must be a positive number, got `{raw}`"
        ))
    })?;
    if !multiplier.is_finite() || multiplier <= 0.0 {
        return Err(CliError::Msg(format!(
            "{BENCH_MULTIPLIER_ENV} must be a positive number, got `{raw}`"
        )));
    }
    Ok(multiplier)
}

/// How many times `bench --check` measures each metric before judging it,
/// taking the MINIMUM of the samples (see [`run_bench`]).
///
/// Final-review finding 4: a single sample is not a trustworthy input to a
/// gate. `docs/benchmarks.md` records a 7.6x swing (141 ms vs 1070 ms) for
/// the identical workload on the same machine — larger than the 3x
/// `QUICKTHORN_BENCH_MULTIPLIER` CI applies to absorb runner noise — and states
/// that absolute timings "are only trustworthy as a minimum-of-N". The
/// minimum, not the mean or median, because every source of error here is
/// additive (scheduler preemption, a competing build, page-cache misses,
/// CPU frequency scaling): the fastest observed run is the closest estimate
/// of the work's real cost, so noise can only ever make the gate more
/// lenient, never spuriously red.
///
/// 3, not more: each sample re-runs a full 100k-entry enumeration, so the
/// gate's own wall-clock scales linearly with this number, and 3 already
/// makes a single unlucky sample non-fatal. The expensive part (materializing
/// the stress tree) is done ONCE, outside the sampling loop.
#[cfg(feature = "dev-fixtures")]
const BENCH_CHECK_SAMPLES: usize = 3;

/// One full pass of the three budgeted measurements against an
/// already-materialized stress tree, returned in the fixed order
/// `[enumerate, re-sort, filter-keystroke]`.
///
/// Split out of [`run_bench`] so the sampling loop can repeat exactly the
/// measured window and nothing else — fixture materialization and the warm-up
/// pass stay outside it.
#[cfg(feature = "dev-fixtures")]
fn measure_bench_sample(
    provider: &Arc<dyn VfsProvider + Send + Sync>,
    relative: &VPath,
) -> Result<[Duration; 3], CliError> {
    let enumerate_start = Instant::now();
    let session = ListingSession::open(Arc::clone(provider), relative.clone())?;
    wait_for_session_complete(&session)?;
    let enumerate = enumerate_start.elapsed();

    // Name+Desc, not Ext/Size/Mtime: `materialize_stress_tree`'s fixture is
    // uniform in size (0 bytes) and extension (`.dat`), so sorting by either
    // would tie-break straight back to name-ascending — i.e. the *current*
    // default order, an anti-no-op violation in disguise. Reversing the one
    // column that actually varies (name) guarantees a genuinely different
    // final order while still measuring a full `rebuild_view`.
    //
    // Calls `session.set_sort` directly rather than
    // `quickthorn_api::Command::SetSort` + `quickthorn_core::dispatch::handle_command`
    // (group 7 moved that onto a `Workspace`, which this bare-session bench
    // has none of — see `query_window_output`'s doc comment for the same
    // reasoning): `handle_command`'s `SetSort` arm does nothing more than
    // this same call, so the measured cost is identical either way.
    let resort_start = Instant::now();
    session.set_sort(
        quickthorn_core::SortKey::Name,
        quickthorn_core::SortDirection::Desc,
    );
    let resort = resort_start.elapsed();

    // Matches exactly the first stress-tree entry's name (see
    // `materialize_stress_tree`'s `stress_{i:06}.dat` naming) — a genuine
    // subset match (1 of `entries`, guaranteed regardless of scale) rather
    // than a pattern that happens to match everything, so this exercises
    // the same narrowing work a real type-to-filter keystroke would.
    let filter_start = Instant::now();
    session.set_filter("stress_000000");
    let filter = filter_start.elapsed();

    Ok([enumerate, resort, filter])
}

#[cfg(feature = "dev-fixtures")]
fn prepare_bench_worktree(root: &Path, entries: usize) -> Result<(), CliError> {
    let git = |args: &[&str]| -> Result<(), CliError> {
        let mut command = std::process::Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        let output = command
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join(".git/unused-global-config"))
            .args(args)
            .output()
            .map_err(|error| {
                CliError::Msg(format!("could not run Git for bench --check: {error}"))
            })?;
        if !output.status.success() {
            return Err(CliError::Msg(format!(
                "Git could not prepare the benchmark worktree: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    };
    git(&["init", "--quiet", "--template="])?;
    std::fs::create_dir_all(root.join(".git/info"))?;
    // Keep a few changes in the scan while reusing the 100k-file listing.
    std::fs::write(
        root.join(".git/info/exclude"),
        "/listing/stress_*.dat\n!/listing/stress_000001.dat\n!/listing/stress_000002.dat\n",
    )?;
    if entries > 0 {
        let edited = "listing/stress_000000.dat";
        git(&["add", "--force", "--", edited])?;
        std::fs::write(root.join(edited), "modified\n")?;
    }
    Ok(())
}

#[cfg(feature = "dev-fixtures")]
fn measure_git_listing(
    settings: &quickthorn_core::SettingsStore,
    ctx: &DispatchContext,
    idle: &VPath,
    listing: &VPath,
    entries: usize,
) -> Result<[Duration; 2], CliError> {
    // Navigate one pane so the listing is built once. Each sample has a
    // fresh workspace and Git cache, with the OS directory cache warmed.
    let mounts = MountTable::platform_local();
    let mut ws =
        Workspace::new_with_settings(mounts, idle.clone(), idle.clone(), Some(settings.clone()))?;
    let tab = active_tab_id(&mut ws, ctx, PaneSide::Left)?;
    let start = Instant::now();
    ws.navigate(PaneSide::Left, listing.clone())?;
    let mut first = None;
    let deadline = start + SESSION_COMPLETE_TIMEOUT;
    loop {
        let window = query_list_window(&mut ws, ctx, tab, 0, 50)?;
        let elapsed = start.elapsed();
        if window.total > 0 || window.complete {
            first.get_or_insert(elapsed);
        }
        if window.complete {
            if window.listing_error.is_some() || window.total != entries as u64 {
                return Err(CliError::Msg(
                    "Git benchmark did not list the full fixture".into(),
                ));
            }
            // Confirm the sample ran Git even if the listing finished first.
            // Waiting here is outside both recorded timings.
            let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
            let mut git = window.git;
            loop {
                match git.as_deref().map(|git| git.state) {
                    Some(quickthorn_api::GitScanState::Current) => break,
                    Some(quickthorn_api::GitScanState::Pending) if Instant::now() < deadline => {}
                    _ => {
                        return Err(CliError::Msg(format!(
                            "Git benchmark scan did not finish: {git:?}"
                        )))
                    }
                }
                std::thread::sleep(WAIT_SLEEP_TICK);
                git = query_list_window(&mut ws, ctx, tab, 0, 50)?.git;
            }
            return Ok([first.unwrap_or(elapsed), elapsed]);
        }
        if Instant::now() >= deadline {
            return Err(CliError::Msg(
                "timed out waiting for the Git benchmark listing".into(),
            ));
        }
        std::thread::sleep(WAIT_SLEEP_TICK);
    }
}

/// Run the listing measurements against a stress tree of `entries` files
/// and print one stable `BenchMeasurement::report_line` per metric. With
/// `check`, also measure listing inside a Git worktree and report any
/// metric that exceeded its `QUICKTHORN_BENCH_MULTIPLIER`-scaled budget.
///
/// Sampling: with `check`, each metric is measured `BENCH_CHECK_SAMPLES`
/// times and the MINIMUM is both reported and judged (see that constant for
/// why). Without `check` — the exploratory mode, where there is no pass/fail
/// verdict to protect — a single sample is taken, exactly as before. Either
/// way the output format is unchanged: one `BenchMeasurement::report_line`
/// per metric, whose millisecond token is now "the fastest of N" rather than
/// "the one and only".
#[cfg(feature = "dev-fixtures")]
pub fn run_bench(check: bool, entries: usize) -> Result<(), CliError> {
    let multiplier = bench_multiplier()?;
    run_bench_inner(check, entries, multiplier)
}

#[cfg(feature = "dev-fixtures")]
fn run_bench_inner(check: bool, entries: usize, multiplier: f64) -> Result<(), CliError> {
    if cfg!(debug_assertions) {
        eprintln!("note: this is a debug build; the numbers below are not budget-meaningful");
    }

    let dir = tempfile::tempdir()?;
    let root = dir.path().join("worktree");
    let listing = if check {
        root.join("listing")
    } else {
        dir.path().to_path_buf()
    };
    std::fs::create_dir_all(&listing)?;
    quickthorn_testkit::materialize_stress_tree(&listing, entries)?;
    let (provider, relative) = resolve_local_path(&listing)?;

    // Untimed warm-up pass: budgets are "warm" (docs/ARCHITECTURE.md §3), so
    // prime the OS cache before the timed enumerate below.
    {
        let warm = ListingSession::open(Arc::clone(&provider), relative.clone())?;
        wait_for_session_complete(&warm)?;
    }

    let samples = if check { BENCH_CHECK_SAMPLES } else { 1 };
    // `Duration::MAX` as the identity for `min`, so the loop needs no
    // special-casing of the first iteration; `samples >= 1` always, so it is
    // never the value actually reported.
    let mut best = [Duration::MAX; 3];
    for _ in 0..samples {
        let sample = measure_bench_sample(&provider, &relative)?;
        for (slot, measured) in best.iter_mut().zip(sample) {
            *slot = (*slot).min(measured);
        }
    }

    let mut measurements = vec![
        BenchMeasurement {
            id: "enumerate",
            elapsed: best[0],
            strict_budget: BENCH_BUDGET_ENUMERATE,
        },
        BenchMeasurement {
            id: "re-sort",
            elapsed: best[1],
            strict_budget: BENCH_BUDGET_RESORT,
        },
        BenchMeasurement {
            id: "filter-keystroke",
            elapsed: best[2],
            strict_budget: BENCH_BUDGET_FILTER,
        },
    ];
    if check {
        prepare_bench_worktree(&root, entries)?;
        let idle = dir.path().join("idle");
        std::fs::create_dir(&idle)?;
        let idle = canonicalize_to_vpath(&idle)?;
        let listing = canonicalize_to_vpath(&listing)?;
        let settings = quickthorn_core::SettingsStore::at(dir.path().join("settings.toml"));
        let mut values = quickthorn_core::Settings::default();
        values.vcs.git = true;
        settings
            .save(&values)
            .map_err(quickthorn_core::CoreError::from)?;
        let ctx = DispatchContext::with_stores(Some(&settings), None)?;
        let mut best = [Duration::MAX; 2];
        for _ in 0..samples {
            for (slot, elapsed) in best.iter_mut().zip(measure_git_listing(
                &settings, &ctx, &idle, &listing, entries,
            )?) {
                *slot = (*slot).min(elapsed);
            }
        }
        for (id, elapsed) in ["git-first-window", "git-enumerate"].into_iter().zip(best) {
            measurements.push(BenchMeasurement {
                id,
                elapsed,
                strict_budget: BENCH_BUDGET_ENUMERATE,
            });
        }
    }
    measurements.push(BenchMeasurement {
        id: "file-colors-window",
        elapsed: file_colors_bench::measure(samples)?,
        strict_budget: Duration::from_millis(5),
    });
    let history = history_bench::measure(entries, samples)?;
    measurements.push(BenchMeasurement {
        id: "history-filter-path",
        elapsed: history.path,
        strict_budget: BENCH_BUDGET_HISTORY_PATH,
    });
    measurements.push(BenchMeasurement {
        id: "history-filter-status",
        elapsed: history.status,
        strict_budget: BENCH_BUDGET_HISTORY_STATUS,
    });
    for m in &measurements {
        println!("{}", m.report_line(multiplier));
    }

    if check {
        let violations: Vec<&BenchMeasurement> = measurements
            .iter()
            .filter(|m| m.exceeds_budget(multiplier))
            .collect();
        if !violations.is_empty() {
            for v in &violations {
                eprintln!("{}", v.violation_line(multiplier));
            }
            return Err(CliError::Msg(format!(
                "{} of {} budgets exceeded",
                violations.len(),
                measurements.len()
            )));
        }
    }
    Ok(())
}

/// Target for the favorite-places `newest-file` landing's one pass over a
/// 100 000-entry listing. A measurement target only: `bench --newest-file`
/// reports against it but never fails on it and is not a P1 gate.
const BENCH_TARGET_NEWEST_FILE: Duration = Duration::from_millis(30);

/// Rows for the `newest-file` scenario: `entries` rows with distinct mtimes
/// in a scrambled order, every 10th row a folder carrying a NEWER mtime than
/// any file, and every 17th file with no mtime. The decoys mean a pass that
/// admitted folders or mtime-less rows would choose a different row than the
/// one returned alongside (the newest eligible file's name).
fn newest_file_bench_rows(entries: usize) -> (Vec<quickthorn_api::Row>, Option<String>) {
    // Row `i` takes rank `i / 2` when even and `entries - 1 - i / 2` when
    // odd: a bijection onto `0..entries`, so file mtimes are distinct but
    // not in name order (the even half climbs, so the running best is
    // replaced often, the conservative case for the pass).
    let mut newest: Option<(i64, String)> = None;
    let rows = (0..entries)
        .map(|i| {
            let is_dir = i % 10 == 0;
            let scrambled = if i % 2 == 0 {
                i / 2
            } else {
                entries - 1 - i / 2
            } as i64;
            let (name, mtime) = if is_dir {
                (
                    format!("dir_{i:06}"),
                    Some(1_700_000_000 + entries as i64 + scrambled),
                )
            } else if i % 17 == 0 {
                (format!("item_{i:06}.dat"), None)
            } else {
                (format!("item_{i:06}.dat"), Some(1_700_000_000 + scrambled))
            };
            if !is_dir {
                if let Some(mtime) = mtime {
                    if newest.as_ref().is_none_or(|(best, _)| mtime > *best) {
                        newest = Some((mtime, name.clone()));
                    }
                }
            }
            quickthorn_api::Row {
                name,
                size: 0,
                is_dir,
                is_symlink: false,
                is_hidden: false,
                mtime,
                selected: false,
                pending_cut: false,
                dir_size_computed: false,
                dir_size_pending: false,
                is_parent: false,
                match_line: None,
                match_column: None,
                entry_token: None,
                file_color: None,
                content_identity: None,
                entry_kind: None,
            }
        })
        .collect();
    (rows, newest.map(|(_, name)| name))
}

/// `quickthorn-cli bench --newest-file`: time the `newest-file` landing's one pass
/// ([`quickthorn_core::ListingTable::newest_file_in_view`]) over a settled
/// `entries`-row listing, `iterations` times after one untimed warm-up, and
/// print one `newest-file:` line with min / median / p95. The listing build
/// is outside the timed window. Always exits 0 on a slow number — a target,
/// not a gate — but errors if the pass picked the wrong file or compared a
/// number of rows other than the view length, so the number is never for a
/// no-op.
fn run_bench_newest_file(entries: usize, iterations: usize) -> Result<(), CliError> {
    if iterations == 0 {
        return Err(CliError::Msg("--iterations must be at least 1".into()));
    }
    if cfg!(debug_assertions) {
        eprintln!("note: this is a debug build; the numbers below are not budget-meaningful");
    }
    let (rows, expected) = newest_file_bench_rows(entries);
    let table = quickthorn_core::ListingTable::from_rows(rows);

    let check = |table: &quickthorn_core::ListingTable| -> Result<u64, CliError> {
        let (id, visited) = table.newest_file_in_view();
        let chosen = id
            .and_then(|id| table.get(id))
            .map(|row| row.name().to_owned());
        if chosen != expected || visited != entries as u64 {
            return Err(CliError::Msg(format!(
                "newest-file pass chose {chosen:?} after {visited} rows; expected {expected:?} after {entries}"
            )));
        }
        Ok(visited)
    };
    let visited = check(&table)?;

    let mut samples: Vec<Duration> = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        std::hint::black_box(table.newest_file_in_view());
        samples.push(start.elapsed());
    }
    check(&table)?;
    samples.sort();

    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let min = samples[0];
    let median = samples[(samples.len() - 1) / 2];
    let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
    let verdict = if p95 > BENCH_TARGET_NEWEST_FILE {
        "OVER TARGET"
    } else {
        "WITHIN TARGET"
    };
    println!(
        "newest-file: min={:.3} ms median={:.3} ms p95={:.3} ms iterations={iterations} entries={entries} visited={visited} chosen=ok target={:.3} ms (measurement, not a gate) {verdict}",
        ms(min),
        ms(median),
        ms(p95),
        ms(BENCH_TARGET_NEWEST_FILE),
    );
    Ok(())
}

#[cfg(not(feature = "dev-fixtures"))]
pub fn run_bench(_check: bool, _entries: usize) -> Result<(), CliError> {
    Err(CliError::Msg(
        "`bench` requires the `dev-fixtures` feature".into(),
    ))
}

/// Initial busy-spin window for [`wait_for_session_complete`]'s hybrid poll
/// (fix-round brief finding 5). Short enough that it can never meaningfully
/// add to a slow real-directory wait, long enough to catch an
/// already-or-near-instantly-complete session (an empty directory — e.g.
/// `bench --entries 0` — or any small real one on the `ls`/`sort`/`filter`
/// hot path) without ever paying a coarser sleep tick for it.
const WAIT_SPIN_WINDOW: Duration = Duration::from_millis(2);

/// Sleep granularity once [`WAIT_SPIN_WINDOW`] elapses. Deliberately 1 ms,
/// not the previous flat 5 ms: on Windows, whose default timer resolution is
/// ~15.6 ms, `thread::sleep` rounds up to that tick regardless of the
/// requested duration, so a coarser poll interval risks costing a large
/// fraction of a tight §3 budget (e.g. "re-sort < 50 ms") in pure wait
/// overhead on every single invocation, for zero benefit once the spin
/// window has already caught the fast case.
const WAIT_SLEEP_TICK: Duration = Duration::from_millis(1);

/// Poll [`ListingSession::is_complete`] until it reports `true` or
/// [`SESSION_COMPLETE_TIMEOUT`] elapses, without ever blocking on provider
/// I/O directly (`is_complete` only reads an atomic flag) — see that
/// constant's doc comment for why a cap exists at all.
///
/// Hybrid two-regime poll (fix-round brief finding 5), not a single
/// fixed-interval sleep: this helper sits on every `ls`/`sort`/`filter`
/// invocation's hot path, and `bench --entries 0` measured it as
/// essentially the ENTIRE reported "enumerate" time for an empty directory —
/// a flat sleep-based poll's own granularity was dominating the
/// measurement, not real work. For the first [`WAIT_SPIN_WINDOW`],
/// [`std::thread::yield_now`] re-checks as fast as the scheduler allows (no
/// sleep-tick cost for the common fast case); after that window, this falls
/// back to [`WAIT_SLEEP_TICK`] sleeps so a genuinely slow provider doesn't
/// burn a CPU core for the whole wait — this is NOT a busy-spin for the
/// entire duration, only for the short initial window.
///
/// `#[cfg(feature = "dev-fixtures")]`: boundary-review follow-up moved
/// `ls`/`sort`/`filter`/`workspace`'s readiness wait onto
/// [`WindowResult::complete`] (via [`wait_workspace_ready`]) instead of this
/// bare-`ListingSession` poll, so `bench` (also `dev-fixtures`-gated) is now
/// this function's only remaining caller — it measures the engine's raw
/// enumerate cost directly against a `ListingSession`, deliberately outside
/// `Workspace`/dispatch (see this module's doc comment).
#[cfg(feature = "dev-fixtures")]
fn wait_for_session_complete(session: &ListingSession) -> Result<(), CliError> {
    let deadline = Instant::now() + SESSION_COMPLETE_TIMEOUT;
    let spin_until = Instant::now() + WAIT_SPIN_WINDOW;
    while !session.is_complete() {
        if Instant::now() >= deadline {
            return Err(CliError::Msg(format!(
                "timed out after {SESSION_COMPLETE_TIMEOUT:?} waiting for the directory listing to complete"
            )));
        }
        if Instant::now() < spin_until {
            std::thread::yield_now();
        } else {
            std::thread::sleep(WAIT_SLEEP_TICK);
        }
    }
    Ok(())
}

/// Load `fixture` into a `FakeVfs` and list its root through
/// [`quickthorn_core::list_window`], format rows.
///
/// Calls the one-shot [`list_window`] free function directly rather than
/// building a wire-level `Query::ListWindow` (group 7 re-addressed that by
/// `TabId`, which a bare `FakeVfs` fixture with no `Workspace` has none of
/// — see [`query_window_output`]'s doc comment for the same reasoning).
#[cfg(feature = "dev-fixtures")]
pub fn run_ls_fake(fixture: &Path, offset: u64, len: u32) -> Result<String, CliError> {
    let vfs = load_ls_fixture(fixture)?;
    let root = VPath::parse("/").map_err(|e| CliError::Path(e.to_string()))?;

    let window = list_window(&vfs, &root, offset, len)?;
    Ok(format_window(&window))
}

#[cfg(feature = "dev-fixtures")]
fn load_ls_fixture(fixture: &Path) -> Result<quickthorn_testkit::FakeVfs, CliError> {
    let toml = std::fs::read_to_string(fixture)?;
    quickthorn_testkit::FakeVfs::from_toml(&toml)
        .map_err(|error| CliError::Fixture(error.to_string()))
}

#[cfg(feature = "dev-fixtures")]
fn open_ls_fake(fixture: Option<&Path>) -> Result<(Workspace, DispatchContext, TabId), CliError> {
    let fixture = fixture
        .ok_or_else(|| CliError::Msg("`--provider fake` requires `--fixture <toml>`".into()))?;
    let root = VPath::root();
    let mut ws = load_ls_fixture(fixture)?.into_workspace(root.clone(), root)?;
    let ctx = DispatchContext::with_stores(None, None)?;
    wait_workspace_ready(&mut ws, &ctx)?;
    let tab = active_tab_id(&mut ws, &ctx, PaneSide::Left)?;
    Ok((ws, ctx, tab))
}

#[cfg(not(feature = "dev-fixtures"))]
fn open_ls_fake(_fixture: Option<&Path>) -> Result<(Workspace, DispatchContext, TabId), CliError> {
    Err(CliError::Msg(
        "`--provider fake` requires the `dev-fixtures` feature".into(),
    ))
}

#[cfg(not(feature = "dev-fixtures"))]
pub fn run_ls_fake(_fixture: &Path, _offset: u64, _len: u32) -> Result<String, CliError> {
    Err(CliError::Msg(
        "`run_ls_fake` requires the `dev-fixtures` feature".into(),
    ))
}

/// Wire name of a find walk's outcome (`quickthorn_api::FindOutcome`, snake_case).
fn find_outcome_name(outcome: quickthorn_api::FindOutcome) -> &'static str {
    match outcome {
        quickthorn_api::FindOutcome::Unknown => "unknown",
        quickthorn_api::FindOutcome::Running => "running",
        quickthorn_api::FindOutcome::Stopped => "stopped",
        quickthorn_api::FindOutcome::Exhausted => "exhausted",
        quickthorn_api::FindOutcome::CompleteFromIndex => "complete_from_index",
        quickthorn_api::FindOutcome::Failed => "failed",
    }
}

fn format_find_window(window: &WindowResult) -> String {
    use std::fmt::Write as _;

    let mut out = String::new();
    for row in window.rows.iter().filter(|row| !row.is_parent) {
        out.push_str(&row.name);
        if let Some(line) = row.match_line {
            let _ = write!(out, "\t{line}");
            if let Some(column) = row.match_column {
                let _ = write!(out, ":{column}");
            }
        }
        out.push('\n');
    }
    out
}

fn format_window(window: &WindowResult) -> String {
    let mut out = String::new();
    for row in &window.rows {
        if row.is_parent {
            continue;
        }
        out.push_str(&row.name);
        out.push('\n');
    }
    out
}

/// Workspace `query window` rows. Content rows stay `name\tsize` so existing
/// scripts keep parsing. The parent entry adds a third field, `parent`.
fn format_window_with_sizes(window: &WindowResult) -> String {
    let mut out = String::new();
    for row in &window.rows {
        out.push_str(&row.name);
        out.push('\t');
        out.push_str(&row.size.to_string());
        if row.is_parent {
            out.push_str("\tparent");
        }
        out.push('\n');
    }
    out
}

/// Greppable enumeration phase / error for `query listing-status`.
fn format_listing_status(window: &WindowResult) -> String {
    let phase = match window.enumeration_phase {
        EnumerationPhase::Streaming => "Streaming",
        EnumerationPhase::Slow => "Slow",
        EnumerationPhase::Complete => "Complete",
        EnumerationPhase::Failed => "Failed",
        EnumerationPhase::Stalled => "Stalled",
        EnumerationPhase::Cancelled => "Cancelled",
    };
    let error = match window.listing_error.as_ref() {
        Some(err) => format!("{:?}", err.kind),
        None => "(none)".to_owned(),
    };
    format!("enumeration_phase: {phase}\nlisting_error: {error}\n")
}

// ------------------------------------------------------- the operation queue ---
//
// The layering exception this section replaces was scoped as temporary and
// said so: five subcommands reached `quickthorn-vfs` directly because `quickthorn-core`
// had no write path to dispatch to. Three of them — mkdir, delete, rename —
// are file-manager operations and now go through the engine.
//
// **`write` and `read` do not, and that is not a shortfall.** The engine's
// vocabulary is copy, move, delete, rename and mkdir; "take bytes from stdin
// and put them in a file" is none of those. They exist to exercise the
// *provider's* streaming write contract from a shell — which is what
// `--fail-after-bytes` is for — and inventing a `JobRequest::WriteBytes` to
// satisfy a comment would put a test affordance into the operation vocabulary
// permanently. The exception is therefore narrowed rather than closed, and
// `the_cli_reaches_the_provider_only_where_it_says_it_does` pins exactly which
// functions are allowed to.
//
// `soak remote-transfer` (`apps/quickthorn-cli/src/soak/remote_transfer.rs`,
// `dev-fixtures` only) extends the same narrowed exception a third way:
// once its cycle loop finishes, it reads every transferred file back over
// the SAME live SFTP mount (`VfsProvider::read`, real network I/O, subject
// to ADR-0036's transparent reconnect) and sha256-compares it against its
// source. That is deliberately not a second copy job back to local — a
// round-trip copy would prove the queue can move bytes twice, not that the
// bytes the FIRST copy job put on the remote are actually there; reading
// them back over the wire is what proves the transfer path rather than
// trusting the fixture's own on-disk copy. The engine's vocabulary has no
// word for "read back and hash" any more than it has one for "write stdin
// to a file", so this sits beside `run_read`/`run_write` in the pinned set
// rather than becoming a job. See that module's doc comment
// ("Verification: one-way transfer, real-network read-back") for the case
// in full.

/// Where a queue lives when the caller did not say.
///
/// There is deliberately no user-level default location yet. The frontend
/// that first needs one is the desktop shell in Phase 3B, which is also when
/// a platform data-directory dependency becomes worth adding; choosing one
/// here would be guessing at a consumer that does not exist. Until then a
/// one-shot command gets a queue beside nothing at all — see
/// [`QueueSession::open`].
///
/// `tempfile` is therefore a plain dependency, not a `dev-fixtures` one: this
/// is a production path in every build. It was optional once, and
/// `cargo check -p quickthorn-cli --no-default-features` failed on it (FINDING-3).
fn ephemeral_queue_dir() -> Result<tempfile::TempDir, CliError> {
    tempfile::tempdir().map_err(|err| CliError::Msg(format!("cannot make a queue: {err}")))
}

/// Build an engine over `workspace`'s shared mount table with a journal at
/// `dir`, reporting job events to that workspace's sink.
///
/// Constructing the engine here is the sanctioned half of the layering rule —
/// `Workspace::job_event_sink`'s own doc comment says it exists to be handed
/// to `Engine::open` at construction, and `attach_engine`'s says "`quickthorn-cli`'s
/// queue subcommands and the workspace's `file.*` commands are two callers of
/// one queue". *Driving* it is the other half, and that goes over the wire —
/// see [`QueueSession`].
///
/// The provider is [`Workspace::vfs_provider`] (task 1.4): the same Arc
/// interior the workspace resolves through, so archive mounts registered on
/// the workspace stay visible to queued copy/mkdir/delete jobs.
fn open_engine(
    dir: &Path,
    workspace: &Workspace,
    trash: Option<Arc<dyn quickthorn_platform::trash::Trash>>,
) -> Result<quickthorn_ops::Engine, CliError> {
    let policy = match workspace.settings_store() {
        Some(store) => store.load_history_retention(),
        // One-shot commands that did not attach a settings store use the
        // platform settings, just like the CLI's settings command.
        None => quickthorn_core::SettingsStore::open_default()
            .and_then(|store| store.load_history_retention()),
    }
    .unwrap_or(quickthorn_ops::RetentionPolicy::DEFAULT);
    let undo_limits = match workspace.settings_store() {
        Some(store) => store.load_undo_limits(),
        None => quickthorn_core::SettingsStore::open_default()
            .and_then(|store| store.load_undo_limits()),
    }
    .unwrap_or_default();
    let journal = quickthorn_ops::Journal::open_with(dir.join("queue.jsonl"), policy)
        .map_err(|err| CliError::Msg(err.to_string()))?;
    let provider = workspace.vfs_provider();
    let provider_identity = quickthorn_ops::ProviderIdentity::of(&*provider);
    let sink = workspace.job_event_sink();
    // Default trash is OsTrash inside Engine::open; tests inject FakeTrash via
    // `QueueSession::open_with_trash` so 4.2 can settle without a real bin.
    let engine = match provider_identity {
        Some(identity) => {
            quickthorn_ops::Engine::open_with_provider_identity(provider, identity, journal, sink)
        }
        None => quickthorn_ops::Engine::open(provider, journal, sink),
    }
    .map_err(|err| CliError::Msg(err.to_string()))?
    .with_undo_limits(undo_limits);
    Ok(match trash {
        Some(trash) => engine.with_trash(trash),
        None => engine,
    })
}

/// Where a job subcommand's queue lives, and whether it waits for the outcome.
///
/// [`Default`] is "a queue of this command's own, waited for" — exactly what
/// `mkdir`/`delete`/`rename` did before 10.8 gave them the flags.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueueOptions<'a> {
    /// An explicit queue directory (`--queue`), or `None` for one that lives
    /// only for this command.
    pub location: Option<&'a Path>,
    /// Whether the caller asked to wait (`--wait`).
    pub wait: bool,
}

impl QueueOptions<'_> {
    /// Whether this invocation waits for the job it submits.
    ///
    /// `--wait` says so, and so does having no `--queue`: a queue discarded
    /// when the process ends has nobody left to run the job afterwards, so
    /// submitting into one and returning would be a command that reported
    /// success for work that never happened.
    fn waits(self) -> bool {
        self.wait || self.location.is_none()
    }
}

/// A queue, and the workspace the wire addresses it through.
///
/// # Why a workspace at all
///
/// `quickthorn_core::handle_command`/`handle_query` answer the job surface from the
/// engine **attached to a workspace**, so a queue subcommand needs one even
/// though it never lists a directory. That is not free: [`Workspace`] has no
/// single-pane constructor (`docs/ARCHITECTURE.md` fixes "exactly two columns"
/// as an invariant), so opening one starts two live enumerations of the
/// working directory and two watchers, for a command that will look at neither
/// — the same cost [`open_workspace_pair`]'s doc comment records for `watch`,
/// paid here for a different reason.
///
/// **This is a new cost for `mkdir`, `delete` and `rename`,** which opened no
/// workspace at all before: they went straight from a resolved path to
/// `Engine::submit`. Their *surface* is unchanged, which is what task 10.1
/// promised, but each invocation now enumerates the working directory twice on
/// its way to the queue. The alternative was to leave three subcommands
/// driving the engine directly while the new ones went over the wire, which
/// would mean two answers to "what does a queued file operation look like"
/// differing only by which door it came in.
///
/// There is no cheaper honest option. The cheaper thing would be to call
/// `quickthorn_ops::Engine::pause` (and `job`, and `jobs`) directly, which is
/// exactly the gap task 9.12 closed: a queue subcommand that reached around
/// the wire would leave the wire surface with no shell-level driver, and P2
/// says an untested surface is an unfinished one. The enumeration is the price
/// of the subcommands being a real proof rather than a parallel implementation.
///
/// # What a session is, and is not
///
/// One session is one process's view of one queue — which is also the shape
/// Phase 3B's queue UI will hold. The engine runs its jobs on this process's
/// threads, so `pause`/`resume`/`resolve` reach a job that is live *here*. A
/// separate `quickthorn-cli` invocation opens a different engine over the same
/// journal, and can only see what the journal recorded; there is no daemon
/// behind the queue and this phase does not add one.
///
/// `cancel` is deliberately not in that list: it journals a terminal record, so
/// it means the same thing in the next process as in this one. [`Self::pause`]'s
/// doc comment argues the split in full.
pub struct QueueSession {
    // Keep the workspace off callers' stacks. Each queue command branch can
    // reserve a session in a debug build, enough to overflow Windows stacks.
    ws: Box<Workspace>,
    ctx: DispatchContext,
    /// Where the foreground wait kills this process, if it was asked to — see
    /// [`ABORT_AFTER_BYTES_ENV`].
    ///
    /// Always `None` in a build without `dev-fixtures`, because that build's
    /// [`abort_after_bytes`] refuses the variable outright rather than
    /// honouring it. The abort in [`Self::wait_for_settled`] is therefore
    /// unreachable there by construction, and needs no `#[cfg]` of its own.
    ///
    /// Read once, here, rather than at the moment it is acted on: a threshold
    /// that cannot be parsed must fail the command before it queues any work,
    /// not after a job is already running.
    abort_after_bytes: Option<u64>,
    /// Kept alive, unread: dropping the [`tempfile::TempDir`] removes the
    /// queue's directory, so an unnamed queue must outlive every command run
    /// against it.
    _ephemeral: Option<tempfile::TempDir>,
    #[cfg(test)]
    terminal_wait_observer: Option<Box<dyn Fn() + Send>>,
}

/// How many of a job's failures a foreground run reports before summarising
/// the rest. Bounded because a job over a hundred thousand entries must not
/// answer with a hundred thousand lines (ADR-0002).
const SETTLE_FAILURE_WINDOW: u32 = 20;

/// How long the foreground wait sits on the event stream before re-reading a
/// job it has heard nothing about.
///
/// A backstop, not a poll interval: the wait is driven by `Event::JobUpdated`,
/// and in the normal case a job that changes state wakes this within
/// microseconds. What this bounds is the abnormal case — an event that never
/// arrives — where the alternative is a CLI that hangs until it is killed.
/// Deliberately coarse: it costs one bounded `Query::Job` every quarter second
/// while a job runs, and nothing at all once it stops.
const JOB_EVENT_BACKSTOP: Duration = Duration::from_millis(250);

/// Makes the foreground wait kill its own process once the job it is waiting
/// on reports at least this many bytes done (`dev-fixtures` only).
///
/// # Why this exists
///
/// The spec requires that a foreground job killed mid-copy leaves no partial
/// destination and no orphan, and that the next invocation reports it. Proving
/// that through the product entry point needs a process that really dies while
/// a write is in flight, and nothing a shell can do produces one: `timeout -s
/// KILL 2 quickthorn-cli copy …` is a race against an unknown disk, and it was
/// measured passing vacuously — on a machine where the copy finishes inside the
/// timeout the kill never lands, and every assertion about orphans is trivially
/// true of a *completed* copy. A bigger file and a longer timeout move that coin
/// flip; they do not remove it.
///
/// So the kill is driven by the job's own progress instead of by the clock.
/// `quickthorn-ops` announces within-item progress in whole
/// [`quickthorn_ops::PROGRESS_STEP`] units, so the same byte count is reached on a
/// fast machine and a slow one and the kill lands at the same place on both.
///
/// # Why an abort, and why an env var
///
/// [`std::process::abort`] does **not** unwind, which the crash-simulation spec
/// requires explicitly: a `panic!` would run `WriteHandle::Drop`, which already
/// abandons the staging artefact cleanly, and would therefore prove nothing
/// about the case that produces orphans. The distinction between a panic and a
/// kill is the whole point of the exercise.
///
/// This is the CLI's analogue of `--fail-after-bytes` on `write` — same reason,
/// same `dev-fixtures` gate. It is spelled as an environment variable rather
/// than a flag because the only place that can act on it is the foreground
/// wait, several frames below the subcommand: a flag would have to be threaded
/// through [`QueueSession::submit_copy`], [`QueueSession::run`] and
/// [`QueueSession::settle`], putting a crash affordance into the session's own
/// job-submission surface. Task 10.2's argument was that a test affordance must
/// not enter the operation vocabulary; keeping it out of the API that *speaks*
/// that vocabulary is the same argument one layer up. `QUICKTHORN_BENCH_MULTIPLIER`
/// is the precedent for a machine-local CLI knob living in the environment.
const ABORT_AFTER_BYTES_ENV: &str = "QUICKTHORN_ABORT_AFTER_BYTES";

/// Read [`ABORT_AFTER_BYTES_ENV`], or `None` when it is unset.
///
/// Zero is refused along with everything unparseable. A threshold of zero would
/// fire on the first reading, before any byte has moved and therefore before a
/// write handle exists — which is not the case the scenario is about, and the
/// caller who asked for it would read the resulting clean queue as proof of an
/// invariant nobody tested. `write --fail-after-bytes 0` already covers "gave up
/// before writing anything", in-process, where it means something.
#[cfg(feature = "dev-fixtures")]
fn abort_after_bytes() -> Result<Option<u64>, CliError> {
    let raw = match std::env::var(ABORT_AFTER_BYTES_ENV) {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(CliError::Msg(format!(
                "{ABORT_AFTER_BYTES_ENV} must be valid UTF-8"
            )));
        }
    };
    let bytes: u64 = raw.trim().parse().map_err(|_| {
        CliError::Msg(format!(
            "{ABORT_AFTER_BYTES_ENV} must be a positive number of bytes, got `{raw}`"
        ))
    })?;
    if bytes == 0 {
        return Err(CliError::Msg(format!(
            "{ABORT_AFTER_BYTES_ENV} must be a positive number of bytes, got `{raw}`: \
             aborting before a single byte has moved would kill the process before any \
             write is in flight, which proves nothing about orphans"
        )));
    }
    Ok(Some(bytes))
}

/// The same question in a build without `dev-fixtures`, where the answer is
/// always `None` — and where a variable that *is* set is refused rather than
/// ignored.
///
/// Ignoring it would be the worse failure: a caller who set it, saw a clean
/// exit and a clean queue, and concluded the crash invariant holds would have
/// been told nothing at all. `--fail-after-bytes` refuses the same way.
#[cfg(not(feature = "dev-fixtures"))]
fn abort_after_bytes() -> Result<Option<u64>, CliError> {
    match std::env::var_os(ABORT_AFTER_BYTES_ENV) {
        Some(_) => Err(CliError::Msg(format!(
            "{ABORT_AFTER_BYTES_ENV} requires the `dev-fixtures` feature"
        ))),
        None => Ok(None),
    }
}

impl QueueSession {
    /// Open the queue at `location`, or a queue of this command's own when
    /// there is none, and attach it to a fresh workspace.
    ///
    /// An explicit `location` must already be a directory: creating one would
    /// mean guessing that a mistyped path was meant as a new queue, and the
    /// journal's own error names the path it could not open.
    pub fn open(location: Option<&Path>) -> Result<Self, CliError> {
        Self::open_inner(location, None, None)
    }

    fn open_for_queue_work(queue: &Path, settings_file: Option<PathBuf>) -> Result<Self, CliError> {
        let settings_file = settings_file
            .or_else(|| std::env::var_os("QUICKTHORN_SETTINGS_FILE").map(PathBuf::from));
        let settings = settings_store_from_flag(settings_file)?;
        Self::open_inner(Some(queue), None, Some(&settings))
    }

    /// Like [`Self::open`], but inject a trash backend.
    ///
    /// Production paths leave this unset so [`quickthorn_ops::Engine::open`] keeps
    /// its default [`quickthorn_platform::trash::OsTrash`]. Integration tests (task
    /// 4.2) pass [`quickthorn_platform::trash::FakeTrash`] here so trash settle can
    /// be proven without touching a real recycle bin.
    pub fn open_with_trash(
        location: Option<&Path>,
        trash: Arc<dyn quickthorn_platform::trash::Trash>,
    ) -> Result<Self, CliError> {
        Self::open_inner(location, Some(trash), None)
    }

    fn open_inner(
        location: Option<&Path>,
        trash: Option<Arc<dyn quickthorn_platform::trash::Trash>>,
        settings: Option<&quickthorn_core::SettingsStore>,
    ) -> Result<Self, CliError> {
        // Before anything is opened or queued: a mistyped crash threshold is a
        // crash that will never come, and the caller would read the clean exit
        // that follows as proof of an invariant nobody tested.
        let abort_after_bytes = abort_after_bytes()?;
        let ephemeral = match location {
            Some(_) => None,
            None => Some(ephemeral_queue_dir()?),
        };
        let dir = match (location, ephemeral.as_ref()) {
            (Some(named), _) => named,
            (None, Some(temporary)) => temporary.path(),
            (None, None) => {
                return Err(CliError::Msg(
                    "a queue with no location and no temporary directory".to_owned(),
                ))
            }
        };

        // The working directory only seeds the workspace's listing panes —
        // queue subcommands never read them. The engine shares the
        // workspace mount table (see `open_engine`), so a queue under
        // `%TEMP%` on another Windows drive than cwd still sees the paths
        // `wire_path` submits — and so do dynamic archive mounts.
        let cwd = std::env::current_dir()
            .map_err(|err| CliError::Msg(format!("cannot read the working directory: {err}")))?;
        let (mut ws, ctx) = open_workspace_pair_with_drives(&cwd, DriveCache::native(), settings)?;
        let engine = open_engine(dir, &ws, trash)?;
        ws.attach_engine(Arc::new(engine));
        Ok(Self {
            ws: Box::new(ws),
            ctx,
            abort_after_bytes,
            _ephemeral: ephemeral,
            #[cfg(test)]
            terminal_wait_observer: None,
        })
    }

    /// Dispatch one command, exactly as a transport would.
    fn send(&mut self, cmd: Command) -> Result<Option<QueryResult>, CliError> {
        quickthorn_core::handle_command_with_keymap(
            &mut self.ws,
            &self.ctx.registry,
            &self.ctx.keymap,
            cmd,
        )
        .map_err(|err| CliError::Api(err.into()))
    }

    /// Answer one query, exactly as a transport would.
    fn ask(&mut self, query: Query) -> Result<QueryResult, CliError> {
        handle_query(
            Some(&mut self.ws),
            &self.ctx.registry,
            &self.ctx.keymap,
            query,
        )
        .map_err(|err| CliError::Api(err.into()))
    }

    /// One job's state, through `Query::Job`.
    pub fn job(&mut self, id: JobId) -> Result<JobInfo, CliError> {
        match self.ask(Query::Job { job: id })? {
            QueryResult::Job(Some(info)) => Ok(info),
            QueryResult::Job(None) => Err(CliError::Msg(format!("{id} vanished from the queue"))),
            other => unreachable!("Query::Job always answers with QueryResult::Job, got {other:?}"),
        }
    }

    /// Current bounded global undo status through [`Query::Undo`].
    pub fn undo_status(&mut self) -> Result<quickthorn_api::UndoInfo, CliError> {
        match self.ask(Query::Undo)? {
            QueryResult::Undo(info) => Ok(info),
            other => {
                unreachable!("Query::Undo always answers with QueryResult::Undo, got {other:?}")
            }
        }
    }

    /// Queue `submission` under `conflict`, and answer with the id the wire
    /// reported.
    fn submit(
        &mut self,
        submission: JobSubmission,
        conflict: ConflictPolicy,
    ) -> Result<JobId, CliError> {
        match self.send(Command::SubmitJob {
            submission,
            conflict,
            error: quickthorn_api::ErrorPolicy::Continue,
        })? {
            Some(QueryResult::JobQueued(id)) => Ok(id),
            other => unreachable!("SubmitJob always answers with the queued id, got {other:?}"),
        }
    }

    /// Submit, and wait for the outcome if asked to.
    fn run(
        &mut self,
        submission: JobSubmission,
        conflict: ConflictPolicy,
        wait: bool,
    ) -> Result<JobId, CliError> {
        // Subscribe before dispatch. A tiny job can finish between `submit`
        // and `settle`; catching its final invalidation is what proves the
        // durable undo slot/barrier has been armed before this process exits.
        let events = wait.then(|| self.ws.subscribe());
        let id = self.submit(submission, conflict)?;
        if let Some(events) = events {
            self.settle_with_events(id, events, true)?;
        }
        Ok(id)
    }

    /// Block until `id` stops moving on its own, then turn its outcome into an
    /// exit status (task 10.6).
    ///
    /// A job that recorded a failure, one that was cancelled or failed
    /// outright, and one that stopped short of finishing (paused, or parked on
    /// a collision nobody answered) are all errors, so a script can depend on
    /// the result rather than on having read the output. A job that only
    /// *skipped* items is not: the caller asked for that, and
    /// [`JobInfo::is_clean_outcome`] makes the argument in full. It still says how many
    /// were skipped, because a caller who cannot tell would report a full copy.
    pub fn settle(&mut self, id: JobId) -> Result<(), CliError> {
        let events = self.ws.subscribe();
        self.settle_with_events(id, events, false)
    }

    fn settle_with_events(
        &mut self,
        id: JobId,
        events: EventSubscription,
        require_final_event: bool,
    ) -> Result<(), CliError> {
        let info = self.wait_for_settled(id, events, require_final_event)?;
        self.settled_outcome(&info)
    }

    fn settled_outcome(&mut self, info: &JobInfo) -> Result<(), CliError> {
        let id = info.id;
        if info.is_clean_outcome() {
            if info.skipped > 0 {
                // Zero exit, but never silently: the caller asked for the
                // skips, and still gets to hear how many there were.
                eprintln!("{id} skipped {} item(s)", info.skipped);
            }
            return Ok(());
        }
        let mut detail = format!("{id} ended {:?}", info.state);
        let window = self.errors(id, 0, SETTLE_FAILURE_WINDOW)?;
        for failure in &window.errors {
            detail.push_str(&format!(
                "\n  {}: {}",
                failure.path.as_str(),
                failure.reason
            ));
        }
        if window.total > window.errors.len() as u64 {
            detail.push_str(&format!(
                "\n  … and {} more",
                window.total - window.errors.len() as u64
            ));
        }
        if info.state == JobState::AwaitingDecision {
            detail.push_str(
                "\n  the job is waiting for a conflict decision — resolve it with \
                 `quickthorn-cli queue resolve`, or submit with --on-conflict",
            );
        }
        Err(CliError::Msg(detail))
    }

    /// Wait for `id` to reach a state it will not leave on its own, by
    /// **blocking on the event stream and re-reading the job**.
    ///
    /// # Why not `Engine::wait`
    ///
    /// `quickthorn_ops::Engine::wait` blocks on a condition variable inside the
    /// engine, which is an in-process handle with no wire equivalent: it
    /// cannot cross a socket, and ADR-0004 forbids a surface whose meaning
    /// depends on being in the same process. The transport-neutral shape is
    /// the one the architecture already commits to — an event is an
    /// *invalidation*, and `Query::Job` says where the job actually is. So
    /// this subscribes first, then queries, then waits for the next
    /// `Event::JobUpdated` and queries again. Subscribing before the first
    /// read is what closes the window: a job that settles in between is seen
    /// by the query, and one that settles after is announced to a subscription
    /// that already exists.
    ///
    /// Fresh foreground submissions also wait for the terminal generation's
    /// invalidation (or an authoritative non-busy undo query). The engine
    /// publishes that invalidation only after the durable undo slot or barrier
    /// is armed. Returning on the first terminal `Query::Job` alone leaves a
    /// small process-exit race in which the file changed but its undo record
    /// did not finish landing.
    ///
    /// The subscription is pumped on a thread of its own because
    /// `EventSubscription::recv` has no timeout, and an unbounded block on an
    /// event that never comes is a hang rather than a wait. Forwarding it onto
    /// a channel this thread can wait on with [`JOB_EVENT_BACKSTOP`] keeps the
    /// wake-up event-driven while making a lost event cost a quarter second
    /// rather than the whole process.
    ///
    /// "Stops moving on its own" is three states, not one, and matches
    /// `Engine::wait` exactly: terminal, `Paused`, and `AwaitingDecision` —
    /// the last two never settle without the caller doing something, and
    /// waiting forever on a job that is waiting for *you* is a hang.
    fn wait_for_settled(
        &mut self,
        id: JobId,
        events: EventSubscription,
        require_final_event: bool,
    ) -> Result<JobInfo, CliError> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Some(tagged) = events.recv() {
                if let Some(Event::JobUpdated { job, generation }) = to_api_event(tagged) {
                    if job == id && tx.send(generation).is_err() {
                        // Nobody is waiting any more.
                        return;
                    }
                }
            }
        });

        let mut finalized_generation = 0;
        loop {
            let info = self.job(id)?;
            if self
                .abort_after_bytes
                .is_some_and(|at| info.progress.bytes_done >= at)
            {
                // The simulated crash (`ABORT_AFTER_BYTES_ENV`). Nothing is
                // flushed, no destructor runs, and the write the engine's
                // worker has open on another thread is left exactly where it
                // was — which is the only state that produces the orphan
                // recovery has to clean up.
                //
                // Deliberately here rather than on a timer, and deliberately
                // after a *read of the job's own progress*: the job announces
                // its bytes on byte thresholds, so this lands at the same point
                // of the same item on every machine.
                std::process::abort();
            }
            if info.state.is_terminal() {
                let slot_finalized = !require_final_event
                    || finalized_generation >= info.generation
                    || self.undo_status()?.state != UndoState::Busy;
                if slot_finalized {
                    return Ok(info);
                }
                #[cfg(test)]
                if let Some(observer) = &self.terminal_wait_observer {
                    observer();
                }
            }
            if info.state == JobState::Paused || info.state == JobState::AwaitingDecision {
                return Ok(info);
            }
            match rx.recv_timeout(JOB_EVENT_BACKSTOP) {
                // Woken by the job, or by the backstop: either way, re-read.
                Ok(generation) => finalized_generation = finalized_generation.max(generation),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                // The pump is gone, so no event will ever arrive again. Keep
                // re-reading at the backstop's pace rather than spinning: the
                // job is still running even if nothing is announcing it.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(JOB_EVENT_BACKSTOP);
                }
            }
        }
    }

    /// A bounded window over one job's recorded failures.
    fn errors(
        &mut self,
        id: JobId,
        offset: u64,
        len: u32,
    ) -> Result<quickthorn_api::JobErrorWindow, CliError> {
        match self.ask(Query::JobErrors {
            job: id,
            offset,
            len,
        })? {
            QueryResult::JobErrors(window) => Ok(window),
            other => unreachable!(
                "Query::JobErrors always answers with QueryResult::JobErrors, got {other:?}"
            ),
        }
    }

    /// One job's engine-owned observation snapshot, through
    /// `Query::TransferDetail` — [`Self::show`] folds this into its bounded
    /// "detail" line, and it is `pub` in its own right so a caller (this
    /// crate's own tests included) can assert on the typed
    /// [`Observation`] rather than parse `show`'s text.
    ///
    /// # `current_item` is narrower than "the live job's item"
    ///
    /// `quickthorn_ops::Engine` clears [`Observation::current_item`] the instant an
    /// item stops moving, for every outcome alike — settled, skipped, failed,
    /// **or parked on a collision** — so it reads `None` at every boundary
    /// this entry point can deterministically catch a job at, even a job
    /// this exact session is running. It is only ever `Some` while an item is
    /// actively transferring, a window no one-shot command (and no CLI
    /// integration test without a byte-level gate to hold it open) can
    /// observe without racing the worker thread — see
    /// `apps/quickthorn-cli/tests/queue_ops.rs`'s module doc for why this crate's
    /// tests never try. A parked job's blocked path is
    /// [`JobInfo::parked_on`], a separate field this does not touch.
    ///
    /// # What this answers when this session's engine did not run the job
    ///
    /// `Query::TransferDetail` never fails just because a job is retained
    /// rather than live (`quickthorn_ops::Engine::observation`'s own doc comment):
    /// route, phase and the durable file-count totals still come back for a
    /// job this process only knows from the journal (recovered non-terminal,
    /// or simply completed by an earlier invocation). What does **not**
    /// come back is anything this process never had a worker sample —
    /// [`Observation::timing`]'s elapsed is [`ElapsedTime::Unavailable`] with
    /// no rate/ETA, and [`quickthorn_api::FileOutcomes::split_known`] is `false`
    /// (the durable journal keeps aggregate skip/fail *counts*, never which
    /// settled position was which, so a per-file split cannot be honestly
    /// reconstructed — see `quickthorn_ops::JobRecord::recovered`'s doc comment).
    /// This is the CLI-level proof of `design.md` decision 8's rule: a
    /// second process reports volatile observation unavailable rather than
    /// inventing cross-process live control, and no daemon closes the gap.
    pub fn detail(&mut self, id: JobId) -> Result<Observation, CliError> {
        match self.ask(Query::TransferDetail { job: id })? {
            QueryResult::TransferDetail(observation) => Ok(observation),
            other => unreachable!(
                "Query::TransferDetail always answers with QueryResult::TransferDetail, got {other:?}"
            ),
        }
    }

    /// A bounded page over one job's file outcomes, through
    /// `Query::FileOutcomeWindow` — capped at [`quickthorn_api::MAX_ROW_WINDOW_LEN`]
    /// by the shared API itself, before the engine is ever asked: a request
    /// over the cap answers [`ApiErrorKind::WindowLenExceeded`], the same
    /// typed refusal every other frontend on this API gets, never a
    /// CLI-specific message. A recovered job answers its structurally-known
    /// pending rows faithfully but reports a previously-settled position as
    /// [`quickthorn_api::FileOutcomeRow::Expired`] once this process has no record
    /// of it — see [`Self::detail`]'s doc comment for the same boundary.
    pub fn file_outcome_window(
        &mut self,
        id: JobId,
        offset: u64,
        len: u32,
    ) -> Result<quickthorn_api::FileOutcomeWindow, CliError> {
        match self.ask(Query::FileOutcomeWindow {
            job: id,
            offset,
            len,
        })? {
            QueryResult::FileOutcomeWindow(window) => Ok(window),
            other => unreachable!(
                "Query::FileOutcomeWindow always answers with QueryResult::FileOutcomeWindow, got {other:?}"
            ),
        }
    }

    /// Copy `sources` into the directory `destination`, as one job.
    ///
    /// Answers with the job's id whether or not it waited, so a caller that
    /// did not wait can name it later.
    pub fn submit_copy(
        &mut self,
        sources: &[PathBuf],
        destination: &Path,
        conflict: ConflictPolicy,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let submission = JobSubmission::Copy {
            options: Default::default(),
            sources: wire_paths(sources)?,
            destination: wire_path(destination)?,
        };
        self.run(submission, conflict, wait)
    }

    /// Move `sources` into the directory `destination`, as one job.
    pub fn submit_move(
        &mut self,
        sources: &[PathBuf],
        destination: &Path,
        conflict: ConflictPolicy,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let submission = JobSubmission::Move {
            options: Default::default(),
            sources: wire_paths(sources)?,
            destination: wire_path(destination)?,
        };
        self.run(submission, conflict, wait)
    }

    /// Create one directory, as a job.
    pub fn submit_mkdir(&mut self, path: &Path, wait: bool) -> Result<JobId, CliError> {
        let submission = JobSubmission::Mkdir {
            path: wire_path(path)?,
        };
        self.run(submission, ConflictPolicy::Fail, wait)
    }

    /// Create one empty file, as a job (`ConflictPolicy::Fail`).
    pub fn submit_new_file(&mut self, path: &Path, wait: bool) -> Result<JobId, CliError> {
        let submission = JobSubmission::CreateFile {
            path: wire_path(path)?,
        };
        self.run(submission, ConflictPolicy::Fail, wait)
    }

    /// Delete one path, as a job.
    pub fn submit_delete(
        &mut self,
        path: &Path,
        recursive: bool,
        read_only: quickthorn_api::ReadOnlyPolicy,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let submission = JobSubmission::Delete {
            targets: vec![wire_path(path)?],
            recursive,
            read_only,
        };
        self.run(submission, ConflictPolicy::Fail, wait)
            .map_err(|err| {
                // The one refusal a user hits routinely, and the one where naming
                // the remedy saves a round trip.
                let text = err.to_string();
                if text.contains("not empty") {
                    CliError::Msg(format!(
                        "{text} — pass --recursive to delete it and everything beneath it"
                    ))
                } else {
                    err
                }
            })
    }

    /// Move one path to the OS trash, as a job.
    pub fn submit_trash(&mut self, path: &Path, wait: bool) -> Result<JobId, CliError> {
        let submission = JobSubmission::Trash {
            targets: vec![wire_path(path)?],
        };
        self.run(submission, ConflictPolicy::Fail, wait)
    }

    /// Move `from` to `to` within one provider, as a job.
    pub fn submit_rename(
        &mut self,
        from: &Path,
        to: &Path,
        overwrite: bool,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let submission = JobSubmission::Rename {
            from: wire_path(from)?,
            to: wire_path(to)?,
        };
        let conflict = if overwrite {
            ConflictPolicy::Overwrite
        } else {
            ConflictPolicy::Fail
        };
        self.run(submission, conflict, wait).map_err(|err| {
            let text = err.to_string();
            if text.contains("already exists") {
                CliError::Msg(format!("{text} — pass --overwrite to replace it"))
            } else {
                err
            }
        })
    }

    /// Dispatch `file.change_attributes` through the core command gateway and
    /// optionally wait for its job to settle.
    pub(crate) fn submit_change_attributes(
        &mut self,
        args: quickthorn_api::ChangeAttributesArgs,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let events = wait.then(|| self.ws.subscribe());
        let before: std::collections::BTreeSet<u64> = match self.ask(Query::Jobs)? {
            QueryResult::Jobs(jobs) => jobs.into_iter().map(|job| job.id.get()).collect(),
            other => {
                unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}")
            }
        };
        let encoded = serde_json::to_value(args)
            .map_err(|err| CliError::Msg(format!("encode ChangeAttributesArgs: {err}")))?;
        self.send(Command::Execute {
            binding_chord: None,
            id: "file.change_attributes".into(),
            args: encoded,
        })?;
        let id = match self.ask(Query::Jobs)? {
            QueryResult::Jobs(jobs) => jobs
                .into_iter()
                .find(|job| job.verb == "change-attributes" && !before.contains(&job.id.get()))
                .map(|job| job.id)
                .ok_or_else(|| {
                    CliError::Msg(
                        "file.change_attributes succeeded without exposing its job".to_owned(),
                    )
                })?,
            other => {
                unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}")
            }
        };
        if let Some(events) = events {
            self.settle_with_events(id, events, true)?;
        }
        Ok(id)
    }

    /// Submit one `quickthorn_ops::JobRequest` directly onto the workspace's attached
    /// durable engine with an explicit conflict policy, waiting via the event
    /// stream when requested.
    pub(crate) fn submit_ops_request(
        &mut self,
        request: quickthorn_ops::JobRequest,
        conflict: ConflictPolicy,
        wait: bool,
    ) -> Result<JobId, CliError> {
        let (id, outcome) = self.submit_ops_request_with_outcome(request, conflict, wait)?;
        outcome?;
        Ok(id)
    }

    /// Submit, wait if asked to, and return the job's outcome beside its id, so
    /// a caller can still report on a job that ended badly.
    ///
    /// Subscribes before the submission, for the reason [`Self::run`] gives.
    fn submit_ops_request_with_outcome(
        &mut self,
        request: quickthorn_ops::JobRequest,
        conflict: ConflictPolicy,
        wait: bool,
    ) -> Result<(JobId, Result<(), CliError>), CliError> {
        let events = wait.then(|| self.ws.subscribe());
        let engine = self
            .ws
            .engine()
            .ok_or_else(|| CliError::Msg("no operation engine attached".to_owned()))?
            .clone();
        let spec = quickthorn_ops::JobSpec::new(request, conflict)
            .with_error_policy(quickthorn_api::ErrorPolicy::Continue);
        let id = engine
            .submit(spec)
            .map_err(|err| CliError::Msg(err.to_string()))?;
        let outcome = events.map_or(Ok(()), |events| self.settle_with_events(id, events, true));
        Ok((id, outcome))
    }

    /// Format a bounded JSON summary for one submitted or settled job.
    pub(crate) fn job_summary_json(&mut self, id: JobId) -> Result<String, CliError> {
        let info = self.job(id)?;
        let mut value = serde_json::json!({
            "job_id": id.get(),
            "verb": info.verb,
            "state": info.state,
            "items_done": info.progress.items_done,
            "items_total": info.progress.items_total,
            "bytes_done": info.progress.bytes_done,
            "skipped": info.skipped,
            "failure_count": info.failure_count,
        });
        if let Some(transfer) = info.transfer {
            let limits = self.detail(id)?;
            value["transfer"] = serde_json::json!(transfer);
            value["job_speed_limit"] = serde_json::json!(limits.job_speed_limit);
            value["global_speed_limit"] = serde_json::json!(limits.global_speed_limit);
            value["effective_speed_limit"] = serde_json::json!(limits.effective_speed_limit);
        }
        let rendered = serde_json::to_string(&value)
            .map_err(|err| CliError::Msg(format!("encode job summary JSON: {err}")))?;
        Ok(format!("{rendered}\n"))
    }

    /// Every job the queue holds, one [`job_line`] each.
    pub fn list_jobs(&mut self) -> Result<String, CliError> {
        let jobs = match self.ask(Query::Jobs)? {
            QueryResult::Jobs(jobs) => jobs,
            other => {
                unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}")
            }
        };
        Ok(jobs.iter().map(job_line).collect())
    }

    /// Fetch one History page through the same bounded query as the frontends.
    pub fn history_window(
        &mut self,
        filter: HistoryFilter,
        offset: u64,
        len: u32,
    ) -> Result<QueueWindow, CliError> {
        match self.ask(Query::QueueWindow {
            view: QueueView::History,
            offset,
            len,
            filter: Some(filter),
        })? {
            QueryResult::QueueWindow(window) => Ok(window),
            other => {
                unreachable!("Query::QueueWindow always answers with QueueWindow, got {other:?}")
            }
        }
    }

    fn retry_failed(
        &mut self,
        original: JobId,
        dry_run: bool,
        json: bool,
    ) -> Result<String, CliError> {
        use std::fmt::Write as _;

        let events = (!dry_run).then(|| self.ws.subscribe());
        let outcome = match self.send(Command::RetryFailed {
            job: original,
            dry_run,
        })? {
            Some(QueryResult::RetryFailed(outcome)) => outcome,
            other => unreachable!("RetryFailed always answers with RetryOutcome, got {other:?}"),
        };
        let output = if json {
            let encoded = serde_json::to_string(&outcome)
                .map_err(|error| CliError::Msg(format!("encode queue retry JSON: {error}")))?;
            if matches!(outcome, RetryOutcome::Refused(_)) {
                return Err(CliError::Json(encoded));
            }
            format!("{encoded}\n")
        } else {
            match &outcome {
                RetryOutcome::Submitted {
                    job,
                    covered,
                    total,
                } => {
                    format!("retried {original} as {job}: {covered} of {total} items\n")
                }
                RetryOutcome::DryRun { items, covered } => {
                    let mut output = String::new();
                    for item in items {
                        if let Some(source) = &item.source {
                            let _ = write!(output, "{} → ", escape_cli_controls(source.as_str()));
                        }
                        let _ = writeln!(output, "{}", escape_cli_controls(item.target.as_str()));
                    }
                    let total = self.job(original)?.failure_count;
                    let _ = writeln!(output, "would retry {covered} of {total} items");
                    output
                }
                RetryOutcome::Refused(reason) => {
                    let reason = match reason {
                        RetryRefusal::NotFinished => "it has not finished",
                        RetryRefusal::NotInHistory => "it is no longer in history",
                        RetryRefusal::NothingToRetry => "it has no failed items",
                        RetryRefusal::DetailsUnavailable => {
                            "its failed item details are unavailable"
                        }
                        RetryRefusal::Unsupported => "this operation does not support retry",
                    };
                    return Err(CliError::Msg(format!(
                        "{original} cannot be retried: {reason}"
                    )));
                }
            }
        };
        // A one-shot CLI owns its worker, so keep it alive as for a foreground copy.
        if let (RetryOutcome::Submitted { job, .. }, Some(events)) = (outcome, events) {
            if let Err(error) = self.settle_with_events(job, events, true) {
                return Err(CliError::RetryJob {
                    submitted: output,
                    error: Box::new(error),
                });
            }
        }
        Ok(output)
    }

    /// `queue reveal`: send [`Command::RevealJobPath`] to this session's
    /// workspace and print what it opened. Those panes belong to this process
    /// and end with it, so the reply is what reveal would show in Quickthorn, with
    /// the same path resolution and refusals.
    fn reveal(
        &mut self,
        job: JobId,
        which: RevealWhich,
        pane: Option<PaneSide>,
        json: bool,
    ) -> Result<String, CliError> {
        let reply = match self.send(Command::RevealJobPath { job, which, pane }) {
            Ok(Some(reply)) => reply,
            Ok(None) => unreachable!("RevealJobPath always answers with Revealed"),
            Err(CliError::Api(error)) => return Err(reveal_refusal(job, which, error)),
            Err(error) => return Err(error),
        };
        if json {
            return Ok(format!("{}\n", revealed_fields(&reply)?));
        }
        let QueryResult::Revealed {
            folder,
            item,
            missing,
        } = &reply
        else {
            unreachable!("RevealJobPath always answers with Revealed, got {reply:?}");
        };
        let name = item.as_str().rsplit('/').next().unwrap_or(item.as_str());
        let mut output = format!(
            "folder: {}\nitem: {}\n",
            escape_cli_controls(folder.as_str()),
            escape_cli_controls(name)
        );
        if let Some(missing) = missing {
            output.push_str(&format!(
                "missing: {}\n",
                escape_cli_controls(missing.as_str())
            ));
        }
        Ok(output)
    }

    /// One job in full: its line, a bounded "detail" line from the engine's
    /// observation snapshot, the collision it is parked on if any, and a
    /// bounded window of its recorded failures.
    ///
    /// # Live in this process, retained from another
    ///
    /// The "detail" line is [`Self::detail`] rendered as `key=value` text,
    /// unchanged whether this call is reached from a live `QueueSession`
    /// still running the job or from a fresh one-shot `queue show`
    /// invocation over a queue directory an earlier process already
    /// finished with — the two cases need no branch here because the
    /// engine's own `Query::TransferDetail` answer already tells the truth
    /// for each: `elapsed_ms=unavailable` (never real timing) for a job this
    /// session's engine never actually ran, real elapsed for one it did.
    /// `current_item=(none)` on the other hand is not a cross-process
    /// signal at all — see [`Self::detail`]'s doc comment for why it reads
    /// that way at *every* boundary this command can catch a job at,
    /// live session included. `design.md` decision 8
    /// (`workspace-operations-redesign`) is why the timing/split half
    /// behaves this way: no daemon keeps a second process's queue directory
    /// live, so a later process reporting anything else here would be
    /// inventing cross-process control that does not exist.
    pub fn show(&mut self, id: JobId) -> Result<String, CliError> {
        let info = self.job(id)?;
        let mut out = job_line(&info);
        out.push_str(&detail_line(&self.detail(id)?));
        if let Some(failure) = &info.parked_failure {
            out.push_str(&format!(
                "parked_failure source={} target={} origin={:?} reason={}\n",
                failure.source.as_ref().map(|p| p.as_str()).unwrap_or(""),
                failure.target.as_str(),
                failure.origin,
                failure.reason
            ));
        }
        out.push_str(&read_only_cli::decision_lines(&info));
        if let Some(conflict) = &info.parked_on {
            out.push_str(&format!(
                "conflict source={} target={} existing_is_dir={} existing_size={}\n",
                conflict
                    .source
                    .as_ref()
                    .map(|path| path.as_str())
                    .unwrap_or(""),
                conflict.target.as_str(),
                conflict.existing_is_dir,
                conflict.existing_size
            ));
        }
        let window = self.errors(id, 0, SETTLE_FAILURE_WINDOW)?;
        for failure in &window.errors {
            out.push_str(&format!(
                "failure path={} reason={}\n",
                failure.path.as_str(),
                failure.reason
            ));
        }
        if window.total > window.errors.len() as u64 {
            out.push_str(&format!(
                "failures_not_shown={}\n",
                window.total - window.errors.len() as u64
            ));
        }
        Ok(out)
    }

    /// Ask a job this session is running to stop at the next item boundary,
    /// and answer with what the job says about itself afterwards.
    ///
    /// The answer is a fresh `Query::Job`, never the command's own return
    /// value: a subcommand that printed "paused" because a command was
    /// accepted would be reporting its own request back to itself.
    ///
    /// # Why this refuses a queued job, where `cancel` does not
    ///
    /// A pause is a flag on a live job, and it is deliberately **not**
    /// durable: `quickthorn_ops`'s recovery puts every non-terminal job back as
    /// `Queued`, so a paused job cannot survive a restart and is not supposed
    /// to — "paused" describes a worker that is holding station, and after a
    /// restart there is no worker. `Cancelled` is the opposite: terminal, and
    /// journalled, so `queue cancel` means the same thing in the next process
    /// as in this one.
    ///
    /// That leaves one bad case, and it is the one this rejects. A queue
    /// reopened from its journal holds `Queued` jobs that nothing in this
    /// process will ever start (recovery restarts nothing until `queue
    /// recover --resume`). Sending `PauseJob` for one is accepted by the
    /// engine, sets a flag on a record no worker will read, and is thrown away
    /// when the process ends — while this function would go on to print the
    /// job's state as if it had answered. Refusing says the true thing
    /// instead, and names what the caller can do that *does* persist.
    ///
    /// `Running`, `AwaitingDecision` and `Paused` are all accepted: each names
    /// a job that is live in this session, including a parked one, whose
    /// worker reads the flag the moment the collision is answered.
    pub fn pause(&mut self, id: JobId) -> Result<String, CliError> {
        let before = self.job(id)?;
        match before.state {
            JobState::Running | JobState::AwaitingDecision | JobState::Paused => {}
            JobState::Queued => {
                return Err(CliError::Msg(format!(
                    "{id} is queued, not running, so pausing it here would change nothing that \
                     outlives this command: a job runs in the invocation that submitted it, and a \
                     queue reopened from its journal starts nothing until `queue recover \
                     --resume`. To stop it for good, use `queue cancel`, which is durable."
                )));
            }
            terminal => {
                return Err(CliError::Msg(format!(
                    "{id} already ended {terminal:?}, so there is nothing to pause"
                )));
            }
        }
        self.send(Command::PauseJob { job: id })?;
        self.show(id)
    }

    /// Let a paused job continue, and answer with its state afterwards.
    pub fn resume(&mut self, id: JobId) -> Result<String, CliError> {
        self.send(Command::ResumeJob { job: id })?;
        self.show(id)
    }

    /// Stop a job for good, and answer with its state afterwards.
    pub fn cancel(&mut self, id: JobId) -> Result<String, CliError> {
        self.send(Command::CancelJob { job: id })?;
        self.show(id)
    }

    /// Settle the collision a job is parked on, and answer with its state
    /// afterwards.
    pub fn resolve(
        &mut self,
        id: JobId,
        decision: ConflictDecision,
        apply_to_all: bool,
    ) -> Result<String, CliError> {
        self.send(Command::ResolveConflict {
            job: id,
            decision,
            apply_to_all,
            expected_generation: None,
        })?;
        self.show(id)
    }

    /// Answer the current collision. Raw name whitespace is significant.
    pub fn resolve_named(
        &mut self,
        id: JobId,
        name: String,
        expected_generation: Option<u64>,
    ) -> Result<String, CliError> {
        let events = self.ws.subscribe();
        self.send(Command::ResolveConflictNamed(
            quickthorn_api::NamedConflictResolution {
                job: id,
                name,
                expected_generation,
            },
        ))?;
        self.wait_for_settled(id, events, true)?;
        self.show(id)
    }

    /// Answer the current failure and keep this process alive until it settles
    /// or asks another question. Other recovered jobs remain unstarted.
    pub fn resolve_failure(
        &mut self,
        id: JobId,
        decision: quickthorn_api::FailureDecision,
        expected_generation: Option<u64>,
    ) -> Result<String, CliError> {
        let events = self.ws.subscribe();
        self.send(Command::ResolveFailure {
            job: id,
            decision,
            expected_generation,
        })?;
        self.wait_for_settled(id, events, true)?;
        self.show(id)
    }

    /// Report what a killed process left behind, and optionally restart it.
    ///
    /// The rollback already happened: `Engine::open` discards the staging
    /// artefacts a killed process left before any worker starts, so by the
    /// time this runs there is nothing partial on disk to report. What is left
    /// is the jobs that came back unfinished, and this prints those.
    ///
    /// `--resume` dispatches [`Command::ResumeRecovered`] for each recovered
    /// [`JobState::Queued`] job — the same wire path a desktop frontend uses
    /// (FINDING-7). It does not call `Engine::resume_recovered` directly: that
    /// bulk start has no shared representation, and frontends must not need an
    /// engine handle. Recovery still stays separate from `Engine::open` so a
    /// caller can look before work begins; this is merely how the restart is
    /// asked for once they have looked.
    ///
    /// # Why `--resume` waits
    ///
    /// It used to start the workers and return. That was worse than useless:
    /// the process then ended, `Engine::drop` asks every job to stop, and the
    /// job recovery had just put back was journalled **`Cancelled`** — terminal,
    /// so `recover` would never report it again and the interrupted copy could
    /// never be finished. A subcommand documented as "`--resume` is what
    /// restarts them" reported success while making the work unrecoverable.
    ///
    /// So a resumed job is waited for exactly as `--wait` waits for one it
    /// submitted, through [`Self::settle_with_events`]: the queue is not a daemon, and the
    /// only process that can run this work is the one that asked for it. The
    /// exit status is that of the first resumed job that did not end cleanly —
    /// including a job that stopped parked on a collision, which `settle`
    /// reports with the `queue resolve` remedy attached.
    pub fn recover(&mut self, resume: bool) -> Result<String, CliError> {
        let jobs = match self.ask(Query::Jobs)? {
            QueryResult::Jobs(jobs) => jobs,
            other => {
                unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}")
            }
        };
        let interrupted: Vec<&JobInfo> = jobs
            .iter()
            .filter(|info| !info.state.is_terminal())
            .collect();
        let report: String = interrupted.iter().copied().map(job_line).collect();
        if resume {
            // Guarded on there being an engine at all, so a session without one
            // cannot wait for work nothing will ever start.
            if self.ws.engine().is_some() {
                // Resume every recovered Queued job *before* waiting for any of
                // them. `ResumeRecovered` names one id; under the concurrency
                // cap a later call may leave its job Queued until an earlier
                // worker parks and `start_next` picks it up — which only works
                // if every id has already been asked to resume while still
                // Queued. Settling between resumes would let `start_next` start
                // a sibling, then `ResumeRecovered` for that sibling would
                // refuse a non-Queued state.
                //
                // Subscribed before the first resume, so the last job's undo
                // step is known to be saved before this process ends.
                let waits: Vec<_> = interrupted
                    .iter()
                    .map(|info| (info.id, self.ws.subscribe()))
                    .collect();
                let mut refusal = None;
                for info in &interrupted {
                    if info.state != JobState::Queued {
                        continue;
                    }
                    if let Err(err) = self.send(Command::ResumeRecovered { job: info.id }) {
                        refusal = refusal.or(Some(err));
                    }
                }
                // Every one of them, before answering about any of them. A `?`
                // here would return at the first job that ended badly and leave
                // the ones behind it running in a process about to end — where
                // `Engine::drop` cancels them, which is the same bug this
                // waiting exists to fix, one job over.
                for (id, events) in waits {
                    if let Err(err) = self.settle_with_events(id, events, true) {
                        refusal = refusal.or(Some(err));
                    }
                }
                if let Some(err) = refusal {
                    return Err(err);
                }
            }
        }
        Ok(report)
    }

    /// Read the authoritative queue summary (`active_total`, `history_total`,
    /// `unreviewed_issue_total`, and state counts).
    pub fn queue_summary(&mut self) -> Result<quickthorn_api::QueueSummary, CliError> {
        match self.ask(Query::QueueSummary)? {
            QueryResult::QueueSummary(summary) => Ok(summary),
            other => unreachable!(
                "Query::QueueSummary always answers with QueryResult::QueueSummary, got {other:?}"
            ),
        }
    }

    /// Mark a terminal job's recorded issues as reviewed, durably across
    /// restarts.
    pub fn acknowledge_issues(&mut self, id: JobId, version: u64) -> Result<(), CliError> {
        self.send(Command::AcknowledgeIssues { job: id, version })?;
        Ok(())
    }

    /// Remove every terminal job from Operations History without touching
    /// active/paused/parked jobs or the global undo and redo lists.
    pub fn clear_history(&mut self) -> Result<String, CliError> {
        let before = self.queue_summary()?.history_total;
        self.send(Command::ClearHistory)?;
        let after = self.queue_summary()?.history_total;
        let cleared = before.saturating_sub(after);
        Ok(format!("cleared={cleared} history_remaining={after}\n"))
    }

    /// Remove one terminal job from Operations History.
    pub fn dismiss_history_job(&mut self, id: JobId) -> Result<String, CliError> {
        self.send(Command::DismissHistoryJob { job: id })?;
        Ok(format!("dismissed job={}\n", id.get()))
    }
}

/// One job as a single stable, greppable line — the format `queue list` prints
/// one of per job and `queue show` opens with.
///
/// `key=value`, like `watch`'s `ListingUpdated generation=… total=…`: a shell
/// can grep it, and every field a caller might branch on is named rather than
/// positional. State and progress are both on it because the spec's
/// inspectability scenario asks for both.
fn job_line(info: &JobInfo) -> String {
    format!(
        "job={} verb={} state={:?} items={}/{} bytes={}/{} failures={} skipped={}\n",
        info.id.get(),
        info.verb,
        info.state,
        info.progress.items_done,
        info.progress.items_total,
        info.progress.bytes_done,
        info.progress.bytes_total,
        info.failure_count,
        info.skipped,
    )
}

/// [`WorkTotal`] as `queue show`'s text wants it: a real count, or the
/// honest "unknown" a still-scanning deferred plan reports — never a bare
/// `0` standing in for either.
fn work_total_text(total: WorkTotal) -> String {
    match total {
        WorkTotal::Known(n) => n.to_string(),
        WorkTotal::Unknown => "unknown".to_owned(),
    }
}

/// [`ElapsedTime`] as `queue show`'s text wants it — "unavailable" is the
/// same word [`detail_line`]'s other unrecorded-sample fields use, not a
/// fabricated `0`.
fn elapsed_ms_text(elapsed: ElapsedTime) -> String {
    match elapsed {
        ElapsedTime::KnownMs(ms) => ms.to_string(),
        ElapsedTime::Unavailable => "unavailable".to_owned(),
    }
}

/// One [`Observation`] as a single stable, greppable "detail" line — the
/// `key=value` sibling `job_line` already is, folded into [`QueueSession::show`].
///
/// Only bounded scalars: the current item (one path, one pair of totals),
/// file-outcome *counts* (never the rows themselves — a bounded row window is
/// what `Query::FileOutcomeWindow` is for, and is already reachable through
/// the generic `query-api` directive), and the timing snapshot. No whole
/// plan, no recursive tree — `route`/`unit`/`generation` are left off because
/// `job_line` already names the verb, and nothing here needs a job's full
/// accepted request echoed back.
///
/// A field this process never actually observed — [`Observation::current_item`]
/// absent, or [`Observation::timing`]'s elapsed/rate/ETA — prints
/// `(none)`/`unavailable` rather than `0`: see [`QueueSession::detail`]'s doc
/// comment for exactly when that is a live in-process fact versus a retained
/// job's honest gap.
fn detail_line(observation: &Observation) -> String {
    let (current_item, current_item_total, current_item_transferred) =
        match &observation.current_item {
            Some(item) => (
                item.path.as_str().to_owned(),
                work_total_text(item.total),
                work_total_text(item.transferred),
            ),
            None => ("(none)".to_owned(), "n/a".to_owned(), "n/a".to_owned()),
        };
    // Task 3.5, `workspace-network-recovery`: `waiting` is present only
    // while this job's execution is genuinely blocked on a provider retry
    // (`operation-engine` spec) — `(none)` here means "not waiting right
    // now", the same honest-absence convention `current_item` above uses,
    // never a fabricated "not retrying" claim about the provider itself.
    let (waiting_attempt, waiting_stage, waiting_next_retry_ms) = match &observation.waiting {
        Some(recovery) => (
            recovery.attempt_id.to_string(),
            format!("{:?}", recovery.stage),
            recovery
                .next_retry_in_ms
                .map_or_else(|| "unavailable".to_owned(), |ms| ms.to_string()),
        ),
        None => (
            "(none)".to_owned(),
            "(none)".to_owned(),
            "(none)".to_owned(),
        ),
    };
    format!(
        "detail phase={:?} current_item={current_item} current_item_total={current_item_total} \
         current_item_transferred={current_item_transferred} files_succeeded={} \
         files_skipped={} files_failed={} files_pending={} files_split_known={} elapsed_ms={} \
         rate_bytes_per_sec={} eta_ms={} waiting_attempt={waiting_attempt} \
         waiting_stage={waiting_stage} waiting_next_retry_ms={waiting_next_retry_ms}\n",
        observation.phase,
        observation.file_outcomes.succeeded,
        observation.file_outcomes.skipped,
        observation.file_outcomes.failed,
        observation.file_outcomes.pending,
        observation.file_outcomes.split_known,
        elapsed_ms_text(observation.timing.elapsed),
        observation
            .timing
            .rate_bytes_per_sec
            .map_or_else(|| "unavailable".to_owned(), |n| n.to_string()),
        observation
            .timing
            .eta_ms
            .map_or_else(|| "unavailable".to_owned(), |n| n.to_string()),
    )
}

fn run_links(
    paths: Vec<PathBuf>,
    args: quickthorn_api::CreateLinkArgs,
    check: bool,
    json: bool,
    queue: QueueOptions<'_>,
) -> Result<(), CliError> {
    let folder = paths
        .last()
        .ok_or_else(|| CliError::Path("Missing link folder".into()))?;
    let folder = std::path::absolute(folder).map_err(|e| CliError::Path(e.to_string()))?;
    let mut paths = paths
        .iter()
        .map(|p| {
            let absolute = std::path::absolute(p).map_err(|e| CliError::Path(e.to_string()))?;
            VPath::from_os_path(&absolute).map_err(|e| CliError::Path(e.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let dest = paths
        .pop()
        .ok_or_else(|| CliError::Path("Missing link folder".into()))?;
    let policy = args.on_conflict.unwrap_or(ConflictPolicy::Fail);
    if matches!(
        policy,
        ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder
    ) {
        return Err(CliError::Msg(
            "Links never overwrite existing entries.".into(),
        ));
    }
    let request = quickthorn_core::links::request(paths.clone(), dest.clone(), &args)
        .map_err(|e| CliError::Msg(e.to_string()))?;
    if check {
        let options = quickthorn_core::links::local_link_options(&paths, &dest)
            .map_err(|e| CliError::Msg(e.to_string()))?;
        if json {
            println!("{}", serde_json::json!(options));
        } else {
            println!(
                "Symbolic link: {:?}\nHard link: {:?}\nJunction: {:?}",
                options.symlink, options.hardlink, options.junction
            );
        }
        return Ok(());
    }
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let (id, outcome) = session.submit_ops_request_with_outcome(request, policy, wait)?;
    let info = session.job(id)?;
    if json {
        let engine = session
            .ws
            .engine()
            .ok_or_else(|| CliError::Msg("Missing operation engine".into()))?;
        let items: Vec<_> = engine
            .created_links(id)
            .into_iter()
            .map(|(target, kind, stored_target)| {
                // Rename-beside may change the basename, never the chosen folder.
                let path = target
                    .segments()
                    .last()
                    .map(|name| folder.join(name.as_os_str()).display().to_string())
                    .unwrap_or_else(|| target.display());
                serde_json::json!({"path":path,"kind":kind,"stored_target":stored_target})
            })
            .collect();
        let failures = engine
            .failures(id, 0, 1024)
            .map(|w| {
                w.failures
                    .into_iter()
                    .map(|f| {
                        let code = match &f.error {
                            VfsError::PrivilegeRequired { .. } => "PrivilegeRequired",
                            VfsError::AlreadyExists { .. } => "AlreadyExists",
                            VfsError::CrossDevice { .. } => "CrossDevice",
                            VfsError::Unsupported { .. } => "Unsupported",
                            VfsError::InvalidInput { .. } => "InvalidInput",
                            VfsError::NotRegularFile { .. } | VfsError::NotADirectory { .. } => {
                                "KindMismatch"
                            }
                            _ => "Other",
                        };
                        serde_json::json!({"path":f.path,"code":code,"message":f.error.to_string()})
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        println!(
            "{}",
            serde_json::json!({"job_id":id.get(),"state":info.state,"items":items,"failures":failures})
        );
    } else {
        print!("{}", queued_line(id, wait));
    }
    outcome?;
    if wait && info.state != quickthorn_api::JobState::Completed {
        return Err(CliError::Msg(format!("Link job ended {:?}", info.state)));
    }
    Ok(())
}

/// The wire form of an OS path, whether or not it exists yet.
///
/// Absolute in VPath space (Windows drive segment included), because that is
/// the frame [`MountedProvider`] and a [`Workspace`]'s pane paths share —
/// mount-relative paths would look up `/Users/…` with no drive mount to
/// match. `VPathRepr` is a `String`, so a segment that is not valid Unicode
/// cannot cross it faithfully and is refused ([`exact_text`]).
fn wire_path(os_path: &Path) -> Result<VPathRepr, CliError> {
    let absolute = match std::fs::canonicalize(os_path) {
        Ok(canonical) => {
            VPath::from_os_path(&canonical).map_err(|e| CliError::Path(e.to_string()))?
        }
        Err(_) => {
            let name = os_path
                .file_name()
                .ok_or_else(|| CliError::Path(format!("{} names no entry", os_path.display())))?;
            let parent = match os_path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let canonical_parent = std::fs::canonicalize(parent).map_err(|e| {
                CliError::Path(format!(
                    "{}: {e} (the parent directory of {})",
                    parent.display(),
                    os_path.display()
                ))
            })?;
            let mut vpath = VPath::from_os_path(&canonical_parent)
                .map_err(|e| CliError::Path(e.to_string()))?;
            vpath.push(VfsName::from(name.to_os_string()));
            vpath
        }
    };
    // Refuse a path no mount covers before the engine queues work against it.
    MountTable::platform_local()
        .resolve(&absolute)
        .map_err(|e| CliError::Path(e.to_string()))?;
    Ok(VPathRepr::from(exact_text(&absolute)?))
}

/// [`wire_path`] for a list, failing on the first path that cannot be
/// resolved.
fn wire_paths(os_paths: &[PathBuf]) -> Result<Vec<VPathRepr>, CliError> {
    os_paths.iter().map(|path| wire_path(path)).collect()
}

/// Split `cp`-shaped positionals into the sources and the destination.
///
/// `clap` guarantees at least two (`num_args = 2..`), so the only failure this
/// can report is a programming error rather than a user one.
fn split_destination(paths: &[PathBuf]) -> Result<(&[PathBuf], &Path), CliError> {
    match paths.split_last() {
        Some((destination, sources)) if !sources.is_empty() => Ok((sources, destination)),
        _ => Err(CliError::Msg(
            "expected one or more sources followed by a destination directory".to_owned(),
        )),
    }
}

/// What a submitting subcommand prints.
///
/// Nothing when it waited — the exit status is the answer, and a script that
/// waited already knows what happened. The job's id when it did not, so the
/// caller can name it to `queue show` afterwards.
fn queued_line(id: JobId, waited: bool) -> String {
    if waited {
        String::new()
    } else {
        format!("{}\n", id.get())
    }
}

/// Copy `sources` into the directory `destination` (`quickthorn-cli copy`).
pub fn run_copy(
    sources: &[PathBuf],
    destination: &Path,
    conflict: ConflictPolicy,
    queue: QueueOptions<'_>,
) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_copy(sources, destination, conflict, wait)?;
    Ok(queued_line(id, wait))
}

/// Move `sources` into the directory `destination` (`quickthorn-cli move`).
pub fn run_move(
    sources: &[PathBuf],
    destination: &Path,
    conflict: ConflictPolicy,
    queue: QueueOptions<'_>,
) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_move(sources, destination, conflict, wait)?;
    Ok(queued_line(id, wait))
}

/// Create one directory (`quickthorn-cli mkdir`), on the queue `queue` names.
pub fn run_mkdir_queued(path: &Path, queue: QueueOptions<'_>) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_mkdir(path, wait)?;
    Ok(queued_line(id, wait))
}

/// Create one empty file (`quickthorn-cli new-file`), on the queue `queue` names.
pub fn run_new_file_queued(path: &Path, queue: QueueOptions<'_>) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_new_file(path, wait)?;
    Ok(queued_line(id, wait))
}

/// Create one empty file (`quickthorn-cli new-file` / `quickthorn-cli create`) and, when
/// `open_editor` is `true`, launch the resolved F4 external editor only after
/// the create job publishes cleanly via core's `file.create` command.
pub fn run_new_file_queued_with_open_editor(
    path: &Path,
    open_editor: bool,
    queue: QueueOptions<'_>,
) -> Result<String, CliError> {
    if !open_editor {
        return run_new_file_queued(path, queue);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| CliError::Msg(format!("invalid file name in path: {}", path.display())))?
        .to_owned();
    let parent_canon = parent
        .canonicalize()
        .map_err(|e| CliError::Msg(format!("parent directory `{}`: {e}", parent.display())))?;
    let (mut ws, ctx) = open_workspace_pair_with_drives(&parent_canon, DriveCache::native(), None)?;
    let ephemeral_dir;
    let queue_dir = match queue.location {
        Some(dir) => dir,
        None => {
            ephemeral_dir =
                tempfile::tempdir().map_err(|e| CliError::Msg(format!("temp queue dir: {e}")))?;
            ephemeral_dir.path()
        }
    };
    let engine = open_engine(queue_dir, &ws, None)?;
    ws.attach_engine(Arc::new(engine));
    wait_workspace_ready(&mut ws, &ctx)?;

    handle_command(
        &mut ws,
        &ctx.registry,
        Command::Execute {
            id: "file.create".to_owned(),
            args: serde_json::json!({ "name": name, "open_in_editor": true }),
            binding_chord: None,
        },
    )
    .map_err(|e| CliError::Msg(describe_api_error(&e)))?;

    let job_id = match handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Jobs)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::Jobs(jobs) => jobs
            .last()
            .map(|j| j.id)
            .ok_or_else(|| CliError::Msg("file.create queued no job".into()))?,
        other => unreachable!("Query::Jobs always answers with QueryResult::Jobs, got {other:?}"),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let final_info = loop {
        match handle_query(
            Some(&mut ws),
            &ctx.registry,
            &ctx.keymap,
            Query::Job { job: job_id },
        )
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
        {
            QueryResult::Job(Some(info)) if info.state.is_terminal() => break info,
            QueryResult::Job(None) => {
                return Err(CliError::Msg(format!("create job {job_id} vanished")));
            }
            QueryResult::Job(_) => {
                if std::time::Instant::now() >= deadline {
                    return Err(CliError::Msg(
                        "timed out waiting for file.create job".into(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            other => unreachable!("Query::Job always answers with QueryResult::Job, got {other:?}"),
        }
    };
    if !final_info.state.is_clean_success() {
        return Err(CliError::Msg(format!(
            "file.create job {} failed ({:?})",
            job_id.get(),
            final_info.state
        )));
    }
    let snapshot = match handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Workspace)
        .map_err(|e| CliError::Msg(describe_api_error(&e)))?
    {
        QueryResult::Workspace(snap) => snap,
        other => {
            unreachable!(
                "Query::Workspace always answers with QueryResult::Workspace, got {other:?}"
            )
        }
    };
    let mut out = queued_line(job_id, true);
    if let Some(notice) = snapshot.editor_notice {
        if notice.error.kind == quickthorn_api::ApiErrorKind::EditorPathUnsupported {
            out.push_str(&format!("notice: {}\n", describe_api_error(&notice.error)));
        } else {
            return Err(CliError::Msg(describe_api_error(&notice.error)));
        }
    }
    Ok(out)
}

/// Delete one path (`quickthorn-cli delete`), on the queue `queue` names.
///
/// Task 7.3 (os-trash spec, "The CLI can confirm"): this delete is
/// permanent, so — mirroring `file.delete_permanent`'s `confirmed` argument
/// in `workspace::commands` (ADR-0017, "the shell renders, core decides") —
/// it refuses to even open the queue without `yes`, reusing the SAME typed
/// [`quickthorn_core::CoreError::ConfirmationRequired`] the registry path raises.
/// Refusing before [`QueueSession::open`] runs means an unconfirmed call
/// touches nothing at all, not just "submits no job": there is no queue, no
/// engine, and no possibility of a race with work already under way.
///
/// The `--yes` hint is appended here, on top of that shared error's own
/// message, the same way [`QueueSession::submit_delete`] appends a
/// `--recursive` hint to the engine's "not empty" refusal — a CLI-specific
/// remedy layered onto a message that (via `CoreError::ConfirmationRequired`
/// / `ApiErrorKind::ConfirmationRequired`) still means the same thing
/// wherever it is read.
pub fn run_delete_queued(
    path: &Path,
    recursive: bool,
    yes: bool,
    read_only: quickthorn_api::ReadOnlyPolicy,
    queue: QueueOptions<'_>,
) -> Result<String, CliError> {
    if !yes {
        let core_err = quickthorn_core::CoreError::ConfirmationRequired {
            target: path.display().to_string(),
            // This CLI path is `quickthorn-cli delete` (permanent-delete only,
            // ADR-0017) — it has no trash concept, so it always constructs
            // the PermanentDelete subject, same wording it raised before
            // confirm-trash-delete added `ConfirmationSubject`.
            subject: quickthorn_core::ConfirmationSubject::PermanentDelete,
        };
        return Err(CliError::Msg(format!("{core_err} — pass --yes to proceed")));
    }
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_delete(path, recursive, read_only, wait)?;
    Ok(queued_line(id, wait))
}

/// Move one path to trash (`quickthorn-cli trash`), on the queue `queue` names.
pub fn run_trash_queued(path: &Path, queue: QueueOptions<'_>) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_trash(path, wait)?;
    Ok(queued_line(id, wait))
}

/// Move one path to trash, waiting on an ephemeral queue.
pub fn run_trash(path: &Path) -> Result<(), CliError> {
    run_trash_queued(path, QueueOptions::default()).map(drop)
}

/// Move `from` to `to` (`quickthorn-cli rename`), on the queue `queue` names.
pub fn run_rename_queued(
    from: &Path,
    to: &Path,
    overwrite: bool,
    queue: QueueOptions<'_>,
) -> Result<String, CliError> {
    let mut session = QueueSession::open(queue.location)?;
    let wait = queue.waits();
    let id = session.submit_rename(from, to, overwrite, wait)?;
    Ok(queued_line(id, wait))
}

fn history_local_time(finish_time: u64) -> Option<String> {
    let seconds = i64::try_from(finish_time / 1000).ok()?;
    let offset = quickthorn_platform::local_time::local_utc_offset_seconds(seconds)?;
    let local_seconds = seconds.checked_add(i64::from(offset))?;
    let date = chrono::DateTime::from_timestamp(local_seconds, 0)?;
    Some(date.format("%Y-%m-%d %H:%M").to_string())
}

fn format_queue_history(window: &QueueWindow) -> String {
    use std::fmt::Write as _;

    let counts = window.counts.unwrap_or_default();
    let mut output = format!(
        "total={} problems={} completed={} cancelled={}\n",
        window.total, counts.problems, counts.completed, counts.cancelled
    );
    for job in &window.jobs {
        let time = job
            .finish_time
            .and_then(history_local_time)
            .unwrap_or_else(|| "Time unavailable".to_owned());
        let kind = match job.kind {
            Some(OpKind::Copy) => "copy",
            Some(OpKind::Move) => "move",
            Some(OpKind::DeleteAndTrash) => "delete-and-trash",
            Some(OpKind::Rename) => "rename",
            Some(OpKind::NewFolder) => "new-folder",
            Some(OpKind::CreateLinks) => "create-links",
            Some(OpKind::Attributes) => "attributes",
            Some(OpKind::Archive) => "archive",
            Some(OpKind::Other) => "other",
            None => &job.verb,
        };
        let _ = write!(output, "{time} {}", escape_cli_controls(kind));
        if let Some(source) = &job.source {
            let _ = write!(output, " {}", escape_cli_controls(&source.path));
            if source.count > 1 {
                let _ = write!(output, " +{} more", source.count - 1);
            }
        }
        if let Some(destination) = &job.destination {
            let separator = if job.source.is_some() { " → " } else { " " };
            let _ = write!(output, "{separator}{}", escape_cli_controls(destination));
        }
        let _ = write!(output, " state={:?}", job.state);
        match job.retry {
            Some(RetryAvailability::Available { covered, total }) => {
                let _ = write!(output, " retry: {covered} of {total}");
            }
            Some(RetryAvailability::Unavailable { reason }) => {
                let reason = match reason {
                    RetryRefusal::NotFinished => "not-finished",
                    RetryRefusal::NotInHistory => "not-in-history",
                    RetryRefusal::NothingToRetry => "nothing-to-retry",
                    RetryRefusal::DetailsUnavailable => "details-unavailable",
                    RetryRefusal::Unsupported => "unsupported",
                };
                let _ = write!(output, " retry: unavailable ({reason})");
            }
            None => {}
        }
        output.push('\n');
    }
    output
}

/// Run one `quickthorn-cli queue` subcommand against the queue it names.
pub fn run_queue(action: QueueAction) -> Result<String, CliError> {
    match action {
        QueueAction::List { at } => QueueSession::open(Some(&at.queue))?.list_jobs(),
        QueueAction::History {
            status,
            kinds,
            path,
            offset,
            limit,
            json,
            at,
        } => {
            let filter = HistoryFilter {
                status,
                kinds,
                path,
            };
            let window =
                QueueSession::open(Some(&at.queue))?.history_window(filter, offset, limit)?;
            if json {
                let encoded = serde_json::to_string(&window).map_err(|error| {
                    CliError::Msg(format!("encode queue history JSON: {error}"))
                })?;
                Ok(format!("{encoded}\n"))
            } else {
                Ok(format_queue_history(&window))
            }
        }
        QueueAction::Retry {
            job,
            dry_run,
            json,
            at,
        } => QueueSession::open(Some(&at.queue))?.retry_failed(JobId::new(job), dry_run, json),
        QueueAction::Reveal {
            job,
            source,
            destination: _,
            pane,
            json,
            at,
        } => {
            let which = if source {
                RevealWhich::Source
            } else {
                RevealWhich::Destination
            };
            QueueSession::open(Some(&at.queue))?.reveal(JobId::new(job), which, pane, json)
        }
        QueueAction::Show { job, at } => QueueSession::open(Some(&at.queue))?.show(JobId::new(job)),
        QueueAction::Pause { job, at } => {
            QueueSession::open(Some(&at.queue))?.pause(JobId::new(job))
        }
        QueueAction::Resume { job, at } => {
            QueueSession::open_for_queue_work(&at.queue, None)?.resume(JobId::new(job))
        }
        QueueAction::Cancel { job, at } => {
            QueueSession::open(Some(&at.queue))?.cancel(JobId::new(job))
        }
        QueueAction::Resolve {
            job,
            decision,
            all,
            at,
        } => QueueSession::open_for_queue_work(&at.queue, None)?.resolve(
            JobId::new(job),
            decision.into(),
            all,
        ),
        QueueAction::ResolveNamed {
            job,
            name,
            generation,
            at,
        } => QueueSession::open_for_queue_work(&at.queue, None)?.resolve_named(
            JobId::new(job),
            name,
            generation,
        ),
        QueueAction::RetryElevated {
            job,
            items,
            review,
            at,
        } => QueueSession::open_for_queue_work(&at.queue, None)?.elevated(
            JobId::new(job),
            items,
            false,
            None,
            review,
        ),
        QueueAction::ResolveFailure {
            job,
            decision,
            generation,
            at,
            review,
        } => {
            let mut session = QueueSession::open_for_queue_work(&at.queue, None)?;
            if decision == CliFailureDecision::RetryElevated {
                session.elevated(JobId::new(job), vec![], true, generation, review)
            } else if review.dry_run || review.expect_digest.is_some() || review.json {
                Err(CliError::Msg(
                    "Review flags require --decision retry-elevated.".into(),
                ))
            } else {
                session.resolve_failure(JobId::new(job), decision.into(), generation)
            }
        }
        QueueAction::ResolveReadOnly(args) => read_only_cli::resolve(args),
        QueueAction::Recover { resume, at } => {
            if resume {
                QueueSession::open_for_queue_work(&at.queue, None)?.recover(true)
            } else {
                QueueSession::open(Some(&at.queue))?.recover(false)
            }
        }
        QueueAction::ClearHistory { at } => QueueSession::open(Some(&at.queue))?.clear_history(),
        QueueAction::Dismiss { job, at } => {
            QueueSession::open(Some(&at.queue))?.dismiss_history_job(JobId::new(job))
        }
    }
}

/// A command that already finished, or a project place copied off the workspace.
///
/// Project activation is not probed inside [`execute_workspace_command`]. The
/// caller walks [`ExecutedWorkspaceCommand::ProjectPlace`] with no workspace
/// borrow, then [`commit_executed_project_place`].
pub enum ExecutedWorkspaceCommand {
    Finished(Option<Box<QueryResult>>),
    ProjectPlace(quickthorn_core::ProjectPlaceActivation),
}

impl fmt::Debug for ExecutedWorkspaceCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Finished(result) => formatter.debug_tuple("Finished").field(result).finish(),
            Self::ProjectPlace(_) => formatter.write_str("ProjectPlace(..)"),
        }
    }
}

impl ExecutedWorkspaceCommand {
    /// Return a finished command. A project place still has to be probed.
    pub fn finished(self) -> Result<Option<QueryResult>, CliError> {
        match self {
            Self::Finished(result) => Ok(result.map(|result| *result)),
            Self::ProjectPlace(_) => Err(CliError::Msg(
                "Probe this project place before opening it".into(),
            )),
        }
    }
}

enum WorkspaceCommandRun {
    Finished(Result<Option<Box<QueryResult>>, CliError>),
    ProjectPlace {
        ticket: quickthorn_core::ProjectPlaceActivation,
        wait_folders: bool,
    },
}

/// Execute without a held keymap. Binding-aware observations such as the new
/// quick menu require the cache-aware gateway used by workspace `exec`.
///
/// A project `folders.open` comes back as [`ExecutedWorkspaceCommand::ProjectPlace`]
/// before any link walk. Probe that ticket, then commit it.
pub fn execute_workspace_command(
    workspace: &mut Workspace,
    command: Command,
) -> Result<ExecutedWorkspaceCommand, CliError> {
    match execute_workspace_command_inner(workspace, command, true, None)? {
        WorkspaceCommandRun::Finished(result) => Ok(ExecutedWorkspaceCommand::Finished(result?)),
        WorkspaceCommandRun::ProjectPlace { ticket, .. } => {
            Ok(ExecutedWorkspaceCommand::ProjectPlace(ticket))
        }
    }
}

/// Open a project place after the caller probed its copied mount.
pub fn commit_executed_project_place(
    workspace: &mut Workspace,
    probed: quickthorn_core::ProjectPlaceProbe,
) -> Result<Option<QueryResult>, CliError> {
    finish_project_folder_open(workspace, probed, true)
}

fn finish_project_folder_open(
    workspace: &mut Workspace,
    probed: quickthorn_core::ProjectPlaceProbe,
    wait_folders: bool,
) -> Result<Option<QueryResult>, CliError> {
    let result = workspace
        .commit_project_place_activation(probed)
        .map(|result| Some(QueryResult::FolderOpen(result)))
        .map_err(|error| CliError::Msg(describe_api_error(&quickthorn_api::ApiError::from(error))));
    let pending = workspace.take_pending_executable_launch();
    let outcome = quickthorn_core::merge_pending_executable_launch(result, pending);
    settle_executed_command(workspace, outcome, wait_folders)
}

fn settle_executed_command(
    workspace: &mut Workspace,
    outcome: Result<Option<QueryResult>, CliError>,
    wait_folders: bool,
) -> Result<Option<QueryResult>, CliError> {
    let mut outcome = match outcome {
        Ok(Some(QueryResult::FolderOpen(result)))
            if wait_folders && result.status == quickthorn_api::FolderWorkStatus::Pending =>
        {
            workspace
                .wait_folder_open(&result.intent, OPEN_SETTLE)
                .or_else(|error| {
                    // A missing favorite remains Failed, but its relocation
                    // observation is a typed answer the caller must receive.
                    match workspace.folder_open_result(&result.intent) {
                        Ok(retained)
                            if retained.status == quickthorn_api::FolderWorkStatus::Failed
                                && retained.relocation.is_some() =>
                        {
                            Ok(retained)
                        }
                        _ => Err(error),
                    }
                })
                .map(|result| Some(QueryResult::FolderOpen(result)))
                .map_err(|error| {
                    CliError::Msg(describe_api_error(&quickthorn_api::ApiError::from(error)))
                })
        }
        outcome => outcome,
    };
    if wait_folders {
        if let Ok(result) = &mut outcome {
            dynamic_cli::settle_creation(workspace, result)?;
        }
    }
    // The CLI runs scripts, not an event loop. A command that started an
    // off-lock OS mount settles it here, so the next line of the script sees
    // the location and the navigation it asked for — and its failure.
    let mut failure = None;
    if wait_folders {
        for finished in workspace.settle_pending_opens(OPEN_SETTLE) {
            if let Err(err) = finished.result {
                failure.get_or_insert_with(|| CliError::Msg(err.to_string()));
            }
        }
    }
    match (outcome, failure) {
        (Ok(value), None) => Ok(value),
        (Ok(_), Some(failure)) => Err(failure),
        (Err(err), _) => Err(err),
    }
}

fn execute_workspace_command_inner(
    workspace: &mut Workspace,
    command: Command,
    wait_folders: bool,
    context: Option<&DispatchContext>,
) -> Result<WorkspaceCommandRun, CliError> {
    let command = dynamic_cli::group_intent(command)?;
    let registry;
    let result = if let Some(ctx) = context {
        if let Some(ticket) = dynamic_cli::project_open_ticket(workspace, &ctx.registry, &command)
            .map_err(|error| CliError::Msg(describe_api_error(&error)))?
        {
            return Ok(WorkspaceCommandRun::ProjectPlace {
                ticket,
                wait_folders,
            });
        }
        dynamic_cli::dispatch(workspace, &ctx.registry, Some(&ctx.keymap), command)
    } else {
        registry = build_registry()?;
        if let Some(ticket) = dynamic_cli::project_open_ticket(workspace, &registry, &command)
            .map_err(|error| CliError::Msg(describe_api_error(&error)))?
        {
            return Ok(WorkspaceCommandRun::ProjectPlace {
                ticket,
                wait_folders,
            });
        }
        dynamic_cli::dispatch(workspace, &registry, None, command)
    };
    let pending = workspace.take_pending_executable_launch();
    let outcome = quickthorn_core::merge_pending_executable_launch(result, pending)
        .map_err(|e| CliError::Msg(describe_api_error(&e)));
    Ok(WorkspaceCommandRun::Finished(
        settle_executed_command(workspace, outcome, wait_folders)
            .map(|result| result.map(Box::new)),
    ))
}
/// Read cached shared state through the CLI workspace gateway.
/// How long a scripted share query waits for outstanding browse workers.
///
/// The CLI runs scripts, not an event loop: a `query network-shares` that
/// returned before the browse it was asked about finished would report a
/// pending server forever. Bounded, and a no-op when nothing is outstanding.
const SHARE_BROWSE_SETTLE: std::time::Duration = std::time::Duration::from_secs(15);

/// How long a scripted command waits for an off-lock OS mount it started.
const OPEN_SETTLE: std::time::Duration = std::time::Duration::from_secs(30);

pub fn query_workspace(workspace: &mut Workspace, query: Query) -> Result<QueryResult, CliError> {
    if matches!(query, Query::NetworkShares) {
        workspace.settle_share_browses(SHARE_BROWSE_SETTLE);
    }
    let ctx = DispatchContext::new()?;
    let prepared = workspace.prepare_pick_query(&query)?;
    let outcome = prepared.map(|p| p.perform());
    workspace
        .finish_pick(outcome, |workspace| {
            handle_query(Some(workspace), &ctx.registry, &ctx.keymap, query)
        })?
        .map_err(|e| CliError::Msg(describe_api_error(&e)))
}

#[cfg(all(test, feature = "dev-fixtures"))]
mod answer_finalization_tests;

#[cfg(all(test, feature = "dev-fixtures"))]
mod favorite_identity_output_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_can_be_asked() {
        let command = <Cli as clap::CommandFactory>::command();
        assert_eq!(command.get_version(), Some(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn review5_recovery_engine_uses_saved_global_transfer_limit() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        std::fs::create_dir(&destination).unwrap();
        let payload = vec![0xec; 16 * 1024 * 1024];
        std::fs::write(&source, &payload).unwrap();

        let rate = 8 * 1024 * 1024;
        let settings_file = root.path().join("settings.toml");
        let mut settings = quickthorn_core::Settings::default();
        settings.transfer.speed_limit = Some(rate);
        quickthorn_core::SettingsStore::at(&settings_file)
            .save(&settings)
            .unwrap();

        let mut initial = QueueSession::open(Some(root.path())).unwrap();
        // Hold the original engine at a low global rate so dropping it leaves
        // an unfinished job with no per-job limit in the journal.
        initial
            .ws
            .engine()
            .unwrap()
            .set_global_speed_limit(Some(64 * 1024))
            .unwrap();
        let job = initial
            .submit_copy(&[source], &destination, ConflictPolicy::Fail, false)
            .unwrap();
        drop(initial);

        let mut recovery =
            QueueSession::open_for_queue_work(root.path(), Some(settings_file)).unwrap();
        assert!(recovery.job(job).unwrap().awaiting_resume);
        recovery.recover(true).unwrap();
        let observation = recovery.detail(job).unwrap();
        assert_eq!(observation.job_speed_limit, None);
        assert_eq!(observation.effective_speed_limit, Some(rate));
        assert_eq!(std::fs::read(destination.join("source")).unwrap(), payload);
    }

    fn review5_workspace_job(
        bytes_done: u64,
        bytes_total: u64,
        state: JobState,
    ) -> WorkspaceQueueJob {
        let info = JobInfo {
            elevation: None,
            id: JobId::new(1),
            verb: "copy".into(),
            state,
            progress: quickthorn_api::JobProgress {
                bytes_done,
                bytes_total,
                items_done: u64::from(state.is_terminal()),
                items_total: 1,
                ..Default::default()
            },
            transfer: Some(Default::default()),
            generation: 1,
            failure_count: 0,
            skipped: 0,
            parked_on: None,
            parked_failure: None,
            decisions: None,
            pending_failure_count: 0,
            awaiting_resume: false,
            finish_time: None,
            recreated_parents: Vec::new(),
            kind: None,
            source: None,
            destination: None,
            retry_of: None,
            retried_as: None,
            retry: None,
        };
        WorkspaceQueueJob {
            info,
            waiting_for_speed_limit: false,
            verification_bytes_read: 0,
        }
    }

    #[test]
    fn review5_workspace_settle_allows_progress_past_the_original_deadline() {
        let start = Instant::now();
        let tick = SESSION_COMPLETE_TIMEOUT / 2;
        let polls = std::cell::Cell::new(0_u32);
        let chunks = [b"one", b"two", b"end"];
        let total = chunks.iter().map(|chunk| chunk.len() as u64).sum();
        let jobs = wait_for_workspace_queue(
            || {
                let completed = polls.get() as usize;
                let state = if completed == chunks.len() {
                    JobState::Completed
                } else {
                    JobState::Running
                };
                let bytes = chunks[..completed]
                    .iter()
                    .map(|chunk| chunk.len() as u64)
                    .sum();
                Ok((
                    vec![review5_workspace_job(bytes, total, state)],
                    UndoState::Ready,
                ))
            },
            || start + tick * polls.get(),
            || polls.set(polls.get() + 1),
        )
        .unwrap();
        assert_eq!(polls.get() as usize, chunks.len());
        assert_eq!(jobs[0].progress.bytes_done, total);
        assert_eq!(jobs[0].state, JobState::Completed);
    }

    #[test]
    fn review5_workspace_settle_allows_speed_limit_waits() {
        let start = Instant::now();
        let polls = std::cell::Cell::new(0);
        let waits = [true, true, true, false];
        let payload = b"one throttled chunk";
        let total = payload.len() as u64;
        let jobs = wait_for_workspace_queue(
            || {
                let waiting = waits[polls.get() as usize];
                let (state, done) = if waiting {
                    (JobState::Running, 0)
                } else {
                    (JobState::Completed, total)
                };
                let mut job = review5_workspace_job(done, total, state);
                job.waiting_for_speed_limit = waiting;
                Ok((vec![job], UndoState::Ready))
            },
            || start + SESSION_COMPLETE_TIMEOUT * polls.get(),
            || polls.set(polls.get() + 1),
        )
        .unwrap();
        assert_eq!(polls.get() as usize, waits.len() - 1);
        assert_eq!(jobs[0].progress.bytes_done, total);
    }

    #[test]
    fn review5_workspace_settle_reports_stalled_job_and_undo_state() {
        let start = Instant::now();
        let polls = std::cell::Cell::new(0);
        let written = b"first";
        let remaining = b"second";
        let done = written.len() as u64;
        let total = done + remaining.len() as u64;
        let error = wait_for_workspace_queue(
            || {
                Ok((
                    vec![review5_workspace_job(done, total, JobState::Running)],
                    UndoState::Busy,
                ))
            },
            || start + SESSION_COMPLETE_TIMEOUT * polls.get(),
            || polls.set(polls.get() + 1),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("state=Running"), "{error}");
        assert!(error.contains(&format!("bytes={done}/{total}")), "{error}");
        assert!(error.contains("waiting_for_speed_limit=false"), "{error}");
        assert!(error.contains("undo=Busy"), "{error}");
    }

    /// The credential fixture is a *presence* store: it must report the account
    /// it was given, refuse to hand back any real secret, and — the property
    /// task 4.3's consent loop reads — keep the secret it was handed out of the
    /// file entirely.
    #[test]
    fn credential_fixture_records_presence_without_ever_writing_the_secret() {
        let dir = tempfile::tempdir().expect("fixture dir");
        let store = FixtureCredentialStore {
            path: dir.path().join(CREDENTIAL_FIXTURE_FILE),
        };
        let account = sftp_account("alice", "nas.local", 22);

        assert!(!store.has(SFTP_SERVICE, &account).expect("empty fixture"));
        store
            .set(SFTP_SERVICE, &account, "super-secret-password")
            .expect("set");
        assert!(store.has(SFTP_SERVICE, &account).expect("has"));
        assert_ne!(
            store.get(SFTP_SERVICE, &account).expect("get"),
            "super-secret-password",
            "the fixture must never echo a caller's secret back"
        );
        let on_disk = std::fs::read_to_string(dir.path().join(CREDENTIAL_FIXTURE_FILE))
            .expect("fixture readable");
        assert!(
            on_disk.contains(&account),
            "the stored account must be observable, got {on_disk}"
        );
        assert!(
            !on_disk.contains("super-secret-password"),
            "no secret may reach the credential fixture, got {on_disk}"
        );

        store.delete(SFTP_SERVICE, &account).expect("delete");
        assert!(!store.has(SFTP_SERVICE, &account).expect("deleted"));
    }

    /// A store path that is a directory models a refused OS keychain: writes
    /// fail with a typed backend error whose reason names the path and never a
    /// secret. That is the injected failure the "connected but not remembered"
    /// outcome is read from.
    #[test]
    fn credential_fixture_refuses_writes_when_its_path_is_a_directory() {
        let dir = tempfile::tempdir().expect("fixture dir");
        let refused = dir.path().join("refused-credentials.json");
        std::fs::create_dir(&refused).expect("directory in the store's place");
        let store = FixtureCredentialStore {
            path: refused.clone(),
        };
        let error = store
            .set(SFTP_SERVICE, "alice@nas.local:22", "super-secret-password")
            .expect_err("a directory path must refuse the write");
        let rendered = format!("{error:?} {error}");
        assert!(
            !rendered.contains("super-secret-password"),
            "the refusal must not echo the secret: {rendered}"
        );
        assert!(
            rendered.contains(&refused.display().to_string()),
            "the refusal should name the store path: {rendered}"
        );
    }

    /// The published `connections.update` argument schema must describe the
    /// same tri-state its deserializer implements: `remote_root`/`share` are
    /// nullable strings (absent keeps, `null` clears, a bare string sets).
    ///
    /// The auto-derived `ConnectionFieldUpdate` enum schema — `"keep"`,
    /// `"clear"`, `{"set":…}` — described a wire the command never accepted: a
    /// schema-following client sending `"keep"` would store the literal start
    /// folder `"keep"`, and `{"set":"x"}` hard-errors. The registry publishes
    /// this schema as `CommandInfo.args_schema`, so the rendered value is what
    /// a palette form generator branches on.
    #[test]
    fn workspace_connections_update_schema_matches_the_tri_state_wire() {
        let registry = build_registry().expect("registry");
        let update = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "connections.update")
            .expect("connections.update is registered");
        for field in ["remote_root", "share"] {
            let property = serde_json::to_value(&update.args_schema)
                .expect("schema serializes")
                .pointer(&format!("/properties/{field}"))
                .map(serde_json::Value::to_owned)
                .unwrap_or_else(|| panic!("`{field}` must be a published property"));
            assert_eq!(
                property.get("type"),
                Some(&serde_json::json!(["string", "null"])),
                "`{field}` must publish the nullable string the wire accepts, got {property}"
            );
        }

        // And the deserializer agrees: the same nullable-string shape the
        // schema publishes is what `deserialize_optional_field_update` reads,
        // so a schema-following client cannot be silently corrupted. Core's
        // own `connections.update` end-to-end test drives the stored result;
        // this checks the public helper the argument field is annotated with.
        let mut cleared = serde_json::Deserializer::from_str("null");
        assert_eq!(
            quickthorn_api::deserialize_optional_field_update(&mut cleared)
                .expect("a schema-published null must clear"),
            quickthorn_api::ConnectionFieldUpdate::Clear,
        );
        let mut set = serde_json::Deserializer::from_str("\"Docs\"");
        assert_eq!(
            quickthorn_api::deserialize_optional_field_update(&mut set)
                .expect("a schema-published string must set"),
            quickthorn_api::ConnectionFieldUpdate::Set("Docs".to_owned()),
        );
    }

    /// The scripted opener parks an invoke until `release` appears, and always
    /// publishes the exact argv it was handed — the signal the late-mount loop
    /// polls before it cancels the intent.
    #[test]
    fn scripted_opener_parks_until_released_and_records_the_mount_argv() {
        let dir = tempfile::tempdir().expect("opener dir");
        let opener = load_scripted_opener(dir.path()).expect("opener");
        let invoked = dir.path().join(OPENER_INVOKED_FILE);
        let argv = vec![
            "/usr/bin/gio".to_owned(),
            "mount".to_owned(),
            "smb://atheneum.local/Public".to_owned(),
        ];

        let worker = {
            let opener = Arc::clone(&opener);
            let argv = argv.clone();
            std::thread::spawn(move || {
                opener
                    .invoke_wait(&argv, Duration::from_secs(5))
                    .expect("invoke")
            })
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !invoked.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !worker.is_finished(),
            "an unreleased mount must still be parked after it was invoked"
        );
        assert_eq!(
            std::fs::read_to_string(&invoked).expect("invoked"),
            argv.join("\n"),
            "the exact mount argv must be observable"
        );

        std::fs::write(dir.path().join(OPENER_RELEASE_FILE), b"go").expect("release");
        worker.join().expect("worker");
    }

    #[test]
    fn typed_drive_fixture_distinguishes_unavailable_and_unknown_location_rows() {
        use quickthorn_api::{LocationAvailability, LocationInfo};

        let root = tempfile::tempdir().expect("workspace root");
        let fixture_dir = tempfile::tempdir().expect("drive fixture dir");
        let fixture_path = fixture_dir.path().join("drives.json");
        let reachable_root = root.path().join("reachable-share");
        let unavailable_root = root.path().join("unavailable-share");
        let unknown_root = root.path().join("unknown-share");
        let fixture = serde_json::json!([
            {
                "root": reachable_root,
                "label": "reachable",
                "kind": "network",
                "access": "reachable"
            },
            {
                "root": unavailable_root,
                "label": "unavailable",
                "kind": "network",
                "access": "unavailable",
                "access_error": "fixture access denied"
            },
            {
                "root": unknown_root,
                "label": "unknown",
                "kind": "network",
                "access": "unknown"
            }
        ]);
        std::fs::write(
            &fixture_path,
            serde_json::to_vec(&fixture).expect("serialize fixture"),
        )
        .expect("write drive fixture");

        let drives = load_drives_fixture(&fixture_path).expect("load typed drive fixture");
        let (mut ws, ctx) = open_workspace_pair_with_drives(root.path(), drives, None)
            .expect("open fixture workspace");
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "locations.list".into(),
                args: serde_json::json!({"refresh": false}),
            },
        )
        .expect("registered locations.list must hydrate the fixture cache");
        let rendered = format_locations(&mut ws, &ctx).expect("format locations query");
        let infos: Vec<LocationInfo> = rendered
            .lines()
            .map(|line| {
                serde_json::from_str(
                    line.strip_prefix("location: ")
                        .expect("location record prefix"),
                )
                .expect("location JSON")
            })
            .collect();
        let availability = |label: &str| {
            infos
                .iter()
                .find(|info| info.label == label)
                .unwrap_or_else(|| panic!("missing fixture location {label}: {infos:?}"))
                .availability
        };
        assert_eq!(availability("reachable"), LocationAvailability::Available);
        assert_eq!(
            availability("unavailable"),
            LocationAvailability::Unavailable
        );
        assert_eq!(availability("unknown"), LocationAvailability::Unknown);
    }

    #[test]
    fn typed_drive_fixture_rejects_capacity_on_unavailable_entry() {
        let fixture_dir = tempfile::tempdir().expect("drive fixture dir");
        let fixture_path = fixture_dir.path().join("drives.json");
        let fixture = serde_json::json!([{
            "root": "/mnt/impossible",
            "label": "impossible",
            "kind": "network",
            "access": "unavailable",
            "access_error": "fixture disconnected",
            "total_bytes": 8192,
            "available_bytes": 2048
        }]);
        std::fs::write(
            &fixture_path,
            serde_json::to_vec(&fixture).expect("serialize fixture"),
        )
        .expect("write drive fixture");

        let error = match load_drives_fixture(&fixture_path) {
            Ok(_) => panic!("unavailable fixture row must reject capacity fields"),
            Err(error) => error,
        };
        let message = error.to_string();
        assert!(
            message.contains("unavailable"),
            "unexpected error: {message}"
        );
        assert!(message.contains("capacity"), "unexpected error: {message}");
    }

    #[test]
    fn workspace_query_parses_discovered_locations_as_a_no_pane_query() {
        assert_eq!(
            parse_directive("query discovered-locations").expect("query must parse"),
            Directive::QueryDiscoveredLocations
        );
        assert!(
            parse_directive("query discovered-locations left").is_err(),
            "the workspace-scoped query must not accept a pane"
        );
    }

    #[test]
    fn conflict_dialog_typed_directives_preserve_legacy_settling() {
        for (keyword, settle) in [("command", true), ("command-nowait", false)] {
            let command = Command::ResolveConflict {
                job: JobId::new(7),
                decision: ConflictDecision::Skip,
                apply_to_all: false,
                expected_generation: Some(9),
            };
            let line = format!(
                "{keyword} {}",
                serde_json::to_string(&command).expect("command JSON")
            );
            assert_eq!(
                parse_directive(&line).expect("typed command"),
                Directive::Command { command, settle }
            );
            // `\u{7b}` is `{`: keeps braces balanced for tests/layering.rs's
            // line-based scanner, which counts `{{` as two opens.
            assert!(parse_directive(&format!("{keyword} {}", "\u{7b}broken")).is_err());
        }
        assert_eq!(
            parse_directive("command {\"ResolveConflict\":{\"job\":7,\"decision\":\"Skip\"}}")
                .expect("old grammar"),
            Directive::Command {
                command: Command::ResolveConflict {
                    job: JobId::new(7),
                    decision: ConflictDecision::Skip,
                    apply_to_all: false,
                    expected_generation: None
                },
                settle: true,
            }
        );
    }

    /// Group-4 consumer sweep: the stable-ID and attempt reads are part of the
    /// CLI's workspace grammar, so a script can drive the same wire surface a
    /// frontend does. Asserted at the layer that decides it — a directive
    /// string in, a typed `Query` out — because a script that silently parsed
    /// to the wrong query would still "work".
    #[test]
    fn workspace_query_parses_connection_record_and_attempt_directives() {
        assert_eq!(
            parse_directive("query connection-record c0a1b2c3d4e5f607").expect("record query"),
            Directive::QueryConnectionRecord {
                id: "c0a1b2c3d4e5f607".into()
            }
        );
        assert_eq!(
            parse_directive("query connection-attempt 7").expect("attempt query"),
            Directive::QueryConnectionAttempt {
                attempt: 7,
                generation: None
            }
        );
        assert_eq!(
            parse_directive("query connection-attempt 7 --generation 3").expect("attempt query"),
            Directive::QueryConnectionAttempt {
                attempt: 7,
                generation: Some(3)
            }
        );
        assert_eq!(
            parse_directive("query connection-attempts --offset 2 --len 4 --generation 9")
                .expect("attempts query"),
            Directive::QueryConnectionAttempts {
                query: quickthorn_api::ConnectionAttemptWindow {
                    offset: 2,
                    len: Some(4),
                    generation: Some(9),
                }
            }
        );
        assert_eq!(
            parse_directive("query connection-attempt-subscribe 7").expect("subscribe query"),
            Directive::QueryConnectionAttemptSubscribe { attempt: 7 }
        );

        // A missing id or a non-numeric attempt must be a parse refusal, never a
        // silently different query.
        assert!(parse_directive("query connection-record").is_err());
        assert!(parse_directive("query connection-attempt").is_err());
        assert!(parse_directive("query connection-attempt nope").is_err());
        assert!(parse_directive("query connection-attempts --len 4294967296").is_err());
        assert!(parse_directive("query connection-attempt-subscribe 0x7").is_err());
    }

    /// Task 10.7, asserted where the decision is actually made: at the parse
    /// layer, on the real `clap` command, with the flag genuinely absent.
    ///
    /// In-crate rather than in `tests/` because an integration test cannot see
    /// `clap` (a dependency of this crate, not of its test targets), and
    /// asserting a constant instead would pin a value rather than the
    /// behaviour — the parser could stop using it and nothing would notice.
    #[test]
    fn an_omitted_on_conflict_parses_as_fail_for_copy_and_move() {
        for verb in ["copy", "move"] {
            let cli = Cli::try_parse_from(["quickthorn-cli", verb, "src", "dst"])
                .unwrap_or_else(|err| panic!("`{verb} src dst` must parse: {err}"));
            let policy = match cli.command {
                Commands::Copy { on_conflict, .. } | Commands::MoveCmd { on_conflict, .. } => {
                    ConflictPolicy::from(on_conflict)
                }
                other => panic!("`{verb}` parsed as {other:?}"),
            };
            assert_eq!(
                policy,
                ConflictPolicy::Fail,
                "`{verb}` with no --on-conflict must fail the item rather than \
                 overwrite, skip, or park"
            );
        }
    }

    /// The flag is still honoured when it is given — otherwise the default
    /// above could be the only thing the parser can produce.
    #[test]
    fn an_explicit_on_conflict_reaches_the_parsed_command() {
        let cli =
            Cli::try_parse_from(["quickthorn-cli", "copy", "--on-conflict", "skip", "a", "b"])
                .expect("`--on-conflict skip` must parse");
        match cli.command {
            Commands::Copy { on_conflict, .. } => {
                assert_eq!(ConflictPolicy::from(on_conflict), ConflictPolicy::Skip);
            }
            other => panic!("parsed as {other:?}"),
        }
    }

    /// M-5 guard: `quickthorn-cli view` must distinguish "user said nothing about
    /// `--mode`" from "user explicitly asked for `auto`" at the parse layer,
    /// so `run_view` can in turn distinguish them on the wire (an omitted
    /// `mode` key lets a configured `[viewer] default_mode` apply; an
    /// explicit `"auto"` must always win per spec). Before this fix `mode`
    /// carried a clap `default_value_t`, so both spellings parsed to the
    /// same `CliViewMode::Auto` value and the distinction was lost before
    /// `run_view` even ran.
    #[test]
    fn view_mode_omitted_parses_distinctly_from_explicit_auto() {
        let omitted = Cli::try_parse_from(["quickthorn-cli", "view", "some/path"])
            .expect("`view` with no --mode must parse");
        let explicit =
            Cli::try_parse_from(["quickthorn-cli", "view", "some/path", "--mode", "auto"])
                .expect("`view --mode auto` must parse");
        let mode_of = |cli: Cli| match cli.command {
            Commands::View { mode, .. } => mode,
            other => panic!("parsed as {other:?}"),
        };
        assert_eq!(
            mode_of(omitted),
            None,
            "omitted --mode must parse as None, not a default Auto value"
        );
        assert_eq!(
            mode_of(explicit),
            Some(CliViewMode::Auto),
            "explicit `--mode auto` must parse as Some(Auto)"
        );
    }

    /// M-5 guard, wire side: the parsed `Option<CliViewMode>` must still be
    /// distinguishable once mapped onto the `view.open` `mode` wire field.
    /// Omitted stays omitted (so a configured `[viewer] default_mode` can
    /// apply); an explicit `auto` must be sent on the wire as `"auto"`
    /// rather than collapsed to the same "say nothing" shape — otherwise the
    /// parse-layer fix above would be undone one step later.
    #[test]
    fn cli_view_mode_wire_distinguishes_omitted_from_explicit_auto() {
        assert_eq!(
            cli_view_mode_wire(None),
            None,
            "omitted mode must not produce a wire value"
        );
        assert_eq!(
            cli_view_mode_wire(Some(CliViewMode::Auto)),
            Some("auto"),
            "explicit auto must produce an explicit wire value distinct from omitted"
        );
        assert_eq!(cli_view_mode_wire(Some(CliViewMode::Text)), Some("text"));
        assert_eq!(cli_view_mode_wire(Some(CliViewMode::Hex)), Some("hex"));
        assert_eq!(cli_view_mode_wire(Some(CliViewMode::Image)), Some("image"));
    }

    /// `--queue` and `--wait` are additive: every `mkdir`/`delete`/`rename`
    /// invocation that worked before still parses to the same behaviour
    /// (task 10.1's promise), and the queue flags are simply absent.
    #[test]
    fn the_write_subcommands_keep_parsing_exactly_as_they_did() {
        let cli = Cli::try_parse_from(["quickthorn-cli", "delete", "--recursive", "tree"])
            .expect("the pre-10.8 spelling must still parse");
        match cli.command {
            Commands::Delete {
                path,
                recursive,
                consent,
                queue,
            } => {
                assert!(!consent.delete_read_only);
                assert_eq!(path, PathBuf::from("tree"));
                assert!(recursive);
                // Task 7.3: `--yes` is new and additive, exactly like
                // `--queue`/`--wait` were at 10.1 — a pre-7.3 invocation
                // still parses, but now defaults to the unconfirmed state
                // that `run_delete_queued` refuses. That refusal (not a
                // parse failure) is the intended, documented consequence
                // for a script that permanently deletes without updating.
                assert!(
                    !consent.yes,
                    "omitted --yes must default to unconfirmed, not silently confirmed"
                );
                assert!(queue.queue.is_none(), "no --queue means an ephemeral one");
                assert!(!queue.wait);
                assert!(
                    queue.options().waits(),
                    "and an ephemeral queue is always waited for, since nothing \
                     survives the process to run the job afterwards"
                );
            }
            other => panic!("parsed as {other:?}"),
        }
    }

    /// `queue list --queue DIR` — the flag after the subcommand, which is how
    /// `e2e.json` spells it.
    #[test]
    fn a_queue_subcommand_takes_its_location_after_the_verb() {
        let cli = Cli::try_parse_from(["quickthorn-cli", "queue", "list", "--queue", "/tmp/q"])
            .expect("`queue list --queue DIR` must parse");
        match cli.command {
            Commands::Queue {
                action: QueueAction::List { at },
            } => assert_eq!(at.queue, PathBuf::from("/tmp/q")),
            other => panic!("parsed as {other:?}"),
        }
    }

    /// `new-file` mirrors `mkdir`'s path + `--queue`/`--wait` (tasks 3.1–3.2).
    #[test]
    fn new_file_parses_path_and_queue_flags() {
        let cli = Cli::try_parse_from([
            "quickthorn-cli",
            "new-file",
            "fresh.txt",
            "--queue",
            "/tmp/q",
            "--wait",
        ])
        .expect("`new-file PATH --queue DIR --wait` must parse");
        match cli.command {
            Commands::NewFile {
                path,
                open_editor,
                queue,
            } => {
                assert_eq!(path, PathBuf::from("fresh.txt"));
                assert!(!open_editor);
                assert_eq!(queue.queue.as_deref(), Some(Path::new("/tmp/q")));
                assert!(queue.wait);
                assert!(
                    queue.options().waits(),
                    "--wait must ask the session to settle"
                );
            }
            other => panic!("parsed as {other:?}"),
        }

        let bare = Cli::try_parse_from(["quickthorn-cli", "new-file", "fresh.txt"])
            .expect("`new-file PATH` must parse");
        match bare.command {
            Commands::NewFile {
                path,
                open_editor,
                queue,
            } => {
                assert_eq!(path, PathBuf::from("fresh.txt"));
                assert!(!open_editor);
                assert!(queue.queue.is_none());
                assert!(!queue.wait);
                assert!(
                    queue.options().waits(),
                    "ephemeral new-file queue must wait, like mkdir"
                );
            }
            other => panic!("parsed as {other:?}"),
        }
    }

    /// Task 4.1: `trash` mirrors `delete`'s path + `--queue`/`--wait`, without
    /// `--recursive` (trash is thin/non-recursive at the engine).
    #[test]
    fn trash_parses_path_and_queue_flags_without_recursive() {
        let cli = Cli::try_parse_from([
            "quickthorn-cli",
            "trash",
            "gone.txt",
            "--queue",
            "/tmp/q",
            "--wait",
        ])
        .expect("`trash PATH --queue DIR --wait` must parse");
        match cli.command {
            Commands::Trash { path, queue } => {
                assert_eq!(path, PathBuf::from("gone.txt"));
                assert_eq!(queue.queue.as_deref(), Some(Path::new("/tmp/q")));
                assert!(queue.wait);
                assert!(
                    queue.options().waits(),
                    "--wait must ask the session to settle"
                );
            }
            other => panic!("parsed as {other:?}"),
        }

        let bare = Cli::try_parse_from(["quickthorn-cli", "trash", "gone.txt"])
            .expect("`trash PATH` must parse");
        match bare.command {
            Commands::Trash { path, queue } => {
                assert_eq!(path, PathBuf::from("gone.txt"));
                assert!(queue.queue.is_none());
                assert!(!queue.wait);
                assert!(
                    queue.options().waits(),
                    "ephemeral trash queue must wait, like delete"
                );
            }
            other => panic!("parsed as {other:?}"),
        }

        let rejected = Cli::try_parse_from(["quickthorn-cli", "trash", "--recursive", "gone.txt"]);
        assert!(
            rejected.is_err(),
            "`trash` must not accept --recursive (got {rejected:?})"
        );
    }

    /// Submit smoke (task 4.1): `submit_trash` goes through the queue wire as
    /// a trash job. Full FakeTrash path-gone settle is task 4.2; this only
    /// proves the CLI inject seam + `JobSubmission::Trash` verb.
    #[test]
    fn submit_trash_queues_a_trash_job_over_fake_trash() {
        let root = tempfile::tempdir().expect("fixture root");
        let file = root.path().join("gone.txt");
        std::fs::write(&file, b"x").expect("write fixture");
        let queue = tempfile::tempdir().expect("queue dir");
        let fake: Arc<dyn quickthorn_platform::trash::Trash> =
            Arc::new(quickthorn_platform::trash::FakeTrash::new());
        let mut session = QueueSession::open_with_trash(Some(queue.path()), Arc::clone(&fake))
            .expect("queue must open with injected trash");
        let id = session
            .submit_trash(&file, true)
            .expect("submit_trash must queue through handle_command");
        let info = session.job(id).expect("queued trash job must be queryable");
        assert_eq!(
            info.verb, "trash",
            "CLI trash must submit JobSubmission::Trash, not delete"
        );
    }

    /// Task 4.2: quickthorn-cli trash settles through FakeTrash/engine wiring —
    /// original path is gone, FakeTrash recorded the move, verb is trash
    /// (not permanent delete). Sibling stays so delete-everything is not a
    /// silent pass.
    #[test]
    fn trash_settles_via_fake_trash_and_path_is_gone() {
        let root = tempfile::tempdir().expect("fixture root");
        let target = root.path().join("gone.txt");
        let sibling = root.path().join("kept.txt");
        std::fs::write(&target, b"trash-me").expect("write target");
        std::fs::write(&sibling, b"keep-me").expect("write sibling");
        assert!(target.is_file(), "precondition: target must exist");
        assert!(sibling.is_file(), "precondition: sibling must exist");
        let canonical_target = target.canonicalize().expect("canonical target path");

        let queue = tempfile::tempdir().expect("queue dir");
        let fake = Arc::new(quickthorn_platform::trash::FakeTrash::new());
        let mut session = QueueSession::open_with_trash(
            Some(queue.path()),
            Arc::clone(&fake) as Arc<dyn quickthorn_platform::trash::Trash>,
        )
        .expect("queue must open with injected FakeTrash");

        let id = session
            .submit_trash(&target, true)
            .expect("submit_trash --wait must settle");
        let info = session
            .job(id)
            .expect("settled trash job must be queryable");

        assert_eq!(
            info.verb, "trash",
            "CLI trash must submit JobSubmission::Trash, not delete"
        );
        assert!(
            info.is_clean_outcome(),
            "trash job must settle cleanly, got state={:?} failures={}",
            info.state,
            info.failure_count
        );
        assert!(
            !target.exists(),
            "original path must be gone after settle: {}",
            target.display()
        );
        assert!(
            sibling.exists(),
            "unchosen sibling must remain (not permanent wipe): {}",
            sibling.display()
        );

        let moved = fake.moved_paths();
        assert_eq!(
            moved,
            vec![canonical_target],
            "FakeTrash must record exactly the trashed OS path — proves \
             open_with_trash wired the port, not OsTrash or a no-op"
        );
        // Expected count derived from the fixture (one target), not the brief.
        assert_eq!(
            moved.len(),
            1,
            "moved count must match the single fixture target"
        );
    }

    /// Task 1.4: `open_engine` must route through the workspace's shared mount
    /// table. Mount after open; if the engine still held a separate
    /// `platform_local` facade, metadata under the mount would miss.
    #[test]
    fn open_engine_sees_mounts_registered_on_workspace() {
        use std::ffi::OsStr;

        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed pane root");

        let archive_root = tempfile::tempdir().expect("archive content");
        std::fs::write(archive_root.path().join("inner.txt"), b"x").expect("archive member");

        let queue = tempfile::tempdir().expect("queue");
        let (ws, _) = open_workspace_pair(fixture.path()).expect("workspace");
        let engine = open_engine(queue.path(), &ws, None).expect("engine");

        let mount_at =
            VPath::from_os_path(&fixture.path().join("backup.zip")).expect("mount vpath");
        let local: Arc<dyn VfsProvider + Send + Sync> = Arc::new(
            quickthorn_vfs::LocalProvider::new(archive_root.path().to_path_buf()),
        );
        ws.mounted_provider()
            .mount(mount_at.clone(), Arc::clone(&local));

        let mut member = mount_at;
        member.push(VfsName::from(OsStr::new("inner.txt")));

        let meta = engine.provider().metadata(&member);
        assert!(
            meta.is_ok(),
            "engine provider must share the workspace mount table so a \
             post-open mount is visible; got {meta:?}"
        );
    }

    #[test]
    fn workspace_sftp_password_debug_is_redacted() {
        let cli = Cli::try_parse_from([
            "quickthorn-cli",
            "workspace",
            "--root",
            "/tmp",
            "--sftp-password",
            "super-secret-pass",
        ])
        .expect("workspace with sftp password must parse");
        let rendered = format!("{cli:?}");
        assert!(
            rendered.contains("<redacted>"),
            "Debug must mark password redacted, got {rendered}"
        );
        assert!(
            !rendered.contains("super-secret-pass"),
            "Debug must not leak sftp password, got {rendered}"
        );
    }

    #[test]
    fn merge_locations_connect_injects_insecure_host_key_flag() {
        let defaults = SftpConnectDefaults {
            host: Some("127.0.0.1".into()),
            port: Some(2222),
            username: Some("quickthorn".into()),
            password: Some(RedactedString::from_str("secret").unwrap()),
            auth: None,
            key_file: None,
            remote_root: Some("/".into()),
            insecure_accept_any_host_key: true,
            accept_new_host_key: false,
            store_password: false,
            known_hosts_path: None,
        };
        let merged =
            merge_locations_connect_args(serde_json::Value::Null, &defaults).expect("merge");
        assert_eq!(
            merged.get("insecure_accept_any_host_key"),
            Some(&serde_json::Value::Bool(true))
        );
        assert_eq!(
            merged.get("password"),
            Some(&serde_json::Value::String("secret".into()))
        );
    }

    fn empty_sftp_defaults() -> SftpConnectDefaults {
        SftpConnectDefaults {
            host: None,
            port: None,
            username: None,
            password: None,
            auth: None,
            key_file: None,
            remote_root: None,
            insecure_accept_any_host_key: false,
            accept_new_host_key: false,
            store_password: false,
            known_hosts_path: None,
        }
    }

    fn no_auto_workspace_connections() -> WorkspaceConnectionsOptions {
        WorkspaceConnectionsOptions {
            connections_store: None,
            settings_store: None,
            session_store: None,
            hotlist_store: None,
            saved_searches_store: None,
            no_auto_reconnect: true,
            fake_credentials: false,
        }
    }

    /// When `--connections-store` is omitted, workspace still attaches
    /// `data_dir()/connections.toml` so list/save/exec and auto-reconnect work
    /// on the default product path (missing file → empty store).
    #[test]
    fn apply_workspace_connections_without_path_attaches_default_store() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let (mut ws, _) = open_workspace_pair(fixture.path()).expect("workspace");
        assert!(
            ws.connection_store().is_none(),
            "fresh workspace must start without a store"
        );

        apply_workspace_connections(
            &mut ws,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: None,
                settings_store: None,
                session_store: None,
                hotlist_store: None,
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            &WorkspaceFixtures::default(),
        )
        .expect("apply");

        let store = ws
            .connection_store()
            .expect("default connections store must be attached when flag is omitted");
        let expected = quickthorn_core::connections_default_path().expect("data_dir");
        assert_eq!(store.path(), expected.as_path());
    }

    /// Explicit `--connections-store PATH` must win over the default data_dir path.
    #[test]
    fn apply_workspace_connections_flag_path_wins_over_default() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store");
        let custom = store_dir.path().join("custom.toml");

        let (mut ws, _) = open_workspace_pair(fixture.path()).expect("workspace");
        apply_workspace_connections(
            &mut ws,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: Some(custom.clone()),
                settings_store: None,
                session_store: None,
                hotlist_store: None,
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            &WorkspaceFixtures::default(),
        )
        .expect("apply");

        let store = ws.connection_store().expect("store attached");
        assert_eq!(store.path(), custom.as_path());
    }

    /// When `--settings-store` is omitted, the session attaches
    /// `data_dir()/settings.toml` so settings commands work on the default
    /// product path (missing file → defaults). Path comparison only — the
    /// test never reads or writes the real data dir.
    #[test]
    fn apply_workspace_connections_without_settings_path_attaches_default_store() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let (mut ws, _) = open_workspace_pair(fixture.path()).expect("workspace");
        assert!(
            ws.settings_store().is_none(),
            "fresh workspace must start without a settings store"
        );

        apply_workspace_connections(
            &mut ws,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: None,
                settings_store: None,
                session_store: None,
                hotlist_store: None,
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            &WorkspaceFixtures::default(),
        )
        .expect("apply");

        let store = ws
            .settings_store()
            .expect("default settings store must be attached when flag is omitted");
        let expected = quickthorn_core::settings_default_path().expect("data_dir");
        assert_eq!(store.path(), expected.as_path());
    }

    /// Explicit `--settings-store PATH` must win over the default data_dir path.
    #[test]
    fn apply_workspace_connections_settings_flag_path_wins_over_default() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store");
        let custom = store_dir.path().join("custom-settings.toml");

        let (mut ws, _) = open_workspace_pair(fixture.path()).expect("workspace");
        apply_workspace_connections(
            &mut ws,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: None,
                settings_store: Some(custom.clone()),
                session_store: None,
                hotlist_store: None,
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            &WorkspaceFixtures::default(),
        )
        .expect("apply");

        let store = ws.settings_store().expect("settings store attached");
        assert_eq!(store.path(), custom.as_path());
    }

    /// phase-7 task 6.3 (the structural fix): the CLI's own construction
    /// path — `open_workspace_pair_with_drives`, what `run_workspace`'s
    /// fresh (non-restored) branch calls — must apply configured `[panel]`
    /// defaults to the panes open at startup, not only to tabs opened
    /// afterward. This exercises the constructor directly, WITHOUT calling
    /// `apply_workspace_connections`, so a regression that moved the fix
    /// back to a post-construction `set_settings_store` (which
    /// `apply_workspace_connections` still calls, for `Query::Settings`
    /// purposes) would not be masked by that later call.
    #[test]
    fn open_workspace_pair_with_drives_applies_configured_defaults_at_startup() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");
        let settings_store = quickthorn_core::SettingsStore::at(&settings_path);
        let settings = quickthorn_core::Settings {
            panel: quickthorn_core::PanelSettings {
                show_hidden: true,
                sort_key: ApiSortKey::Size,
                sort_direction: ApiSortDirection::Desc,
            },
            ..Default::default()
        };
        settings_store.save(&settings).expect("seed settings");

        let (ws, _ctx) = open_workspace_pair_with_drives(
            fixture.path(),
            DriveCache::native(),
            Some(&settings_store),
        )
        .expect("workspace must open");

        for side in [PaneSide::Left, PaneSide::Right] {
            assert!(
                ws.column(side)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .show_hidden(),
                "{side:?} initial pane must honour configured show_hidden at startup, \
                 before any tab.new"
            );
            assert_eq!(
                ws.column(side)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .sort(),
                (
                    quickthorn_core::SortKey::Size,
                    quickthorn_core::SortDirection::Desc
                ),
                "{side:?} initial pane must honour configured sort at startup"
            );
        }
    }

    /// phase-7-ux-polish task 2.2: the exec session's production setup
    /// ([`run_workspace`] → [`apply_workspace_connections`]) attaches a
    /// settings store at the injected path, so `Query::Settings` /
    /// `Command::UpdateSettings` work through the CLI's session — and the
    /// update's domain side effect lands in the injected TOML, never the
    /// real data dir.
    #[test]
    fn workspace_session_settings_round_trip_through_dispatch() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let (mut ws, ctx) = open_workspace_pair(fixture.path()).expect("workspace");
        apply_workspace_connections(
            &mut ws,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: Some(store_dir.path().join("connections.toml")),
                settings_store: Some(settings_path.clone()),
                session_store: None,
                hotlist_store: None,
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            &WorkspaceFixtures::default(),
        )
        .expect("apply");

        let snapshot = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Settings)
            .expect("settings query must succeed once the session wires the store");
        match snapshot {
            QueryResult::Settings(settings) => {
                assert_eq!(settings.ui.theme, quickthorn_api::ThemeChoice::System);
                assert!(!settings.ui.first_run_seen);
            }
            other => panic!("expected a settings snapshot, got {other:?}"),
        }

        handle_command(
            &mut ws,
            &ctx.registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: Some("dark".to_owned()),
                first_run_seen: Some(true),
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: None,
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                pinned_commands: None,
                dry_run: None,
            },
        )
        .expect("settings update must succeed");

        // The domain side effect: the update landed in the injected file.
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("theme = \"dark\""),
            "settings.toml must carry the updated theme, got: {body}"
        );
        assert!(
            body.contains("first_run_seen = true"),
            "settings.toml must carry the updated flag, got: {body}"
        );

        let snapshot = handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Settings)
            .expect("re-query");
        match snapshot {
            QueryResult::Settings(settings) => {
                assert_eq!(settings.ui.theme, quickthorn_api::ThemeChoice::Dark);
                assert!(settings.ui.first_run_seen);
            }
            other => panic!("expected a settings snapshot, got {other:?}"),
        }
    }

    /// REJECT-1 on the CLI, the review's own reproduction: writing the
    /// preset to `--settings-store PATH` and then composing a keymap from
    /// the platform default file meant the persisted selection silently did
    /// not apply. Drive both halves through their real entry points.
    ///
    /// Everything compared is derived: the "no selection" answer comes from
    /// resolving the same chord against an untouched store in the same temp
    /// dir, so the two runs differ in exactly one thing — what was written.
    #[test]
    fn a_preset_written_with_settings_store_applies_to_the_next_keymap_resolve() {
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = dir.path().join("settings.toml");
        let keymap = dir.path().join("keymap.toml");

        let before = run_keymap_resolve("Ctrl+F", Some(settings.clone()), Some(keymap.clone()))
            .expect("resolve against an untouched store");

        run_settings_set("keymap.preset", "vanilla-tc", Some(settings.clone()))
            .expect("the CLI must persist the selection");
        // Fixture sanity: it really landed in the injected file.
        let body = std::fs::read_to_string(&settings).expect("settings.toml written");
        assert!(
            body.contains("vanilla-tc"),
            "the selection must be written to the injected store, got: {body}"
        );

        let after = run_keymap_resolve("Ctrl+F", Some(settings), Some(keymap))
            .expect("resolve after the selection");
        assert_ne!(
            after, before,
            "the preset persisted through --settings-store must change what the NEXT command \
             resolves the chord to; composing from the platform default path instead is REJECT-1"
        );
    }

    /// REJECT-2 on the CLI: every subcommand reaches the workspace through
    /// one constructor that composes a keymap, so a `settings.toml` broken
    /// by hand used to take down `quickthorn-cli` entirely — including whatever
    /// subcommand the user would need to repair it. It must run, on the
    /// shipped default bindings.
    #[test]
    fn a_broken_settings_file_does_not_stop_a_cli_subcommand_from_running() {
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = dir.path().join("settings.toml");
        let keymap = dir.path().join("keymap.toml");
        std::fs::write(&settings, "version = 1\n\n[panel]\nsort_key = \"owner\"\n")
            .expect("write a settings.toml a user could hand-edit into");

        let broken = run_keymap_resolve("Ctrl+F", Some(settings), Some(keymap.clone()))
            .expect("a broken settings.toml must not stop the subcommand");

        let clean_dir = tempfile::tempdir().expect("tempdir");
        let baseline = run_keymap_resolve(
            "Ctrl+F",
            Some(clean_dir.path().join("settings.toml")),
            Some(keymap),
        )
        .expect("baseline");
        assert_eq!(
            broken, baseline,
            "a broken settings.toml must fall back to the shipped default bindings"
        );
    }

    /// REJECT-2 for the file a future `keymap reset` exists to repair: a
    /// `keymap.toml` too malformed to load must not stop the subcommand
    /// that would fix it.
    #[test]
    fn a_broken_keymap_file_does_not_stop_a_cli_subcommand_from_running() {
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = dir.path().join("settings.toml");
        let keymap = dir.path().join("keymap.toml");
        std::fs::write(
            &keymap,
            "[[binding]]\nchord = \"Ctrl+Bogus\"\ncommand = \"nav.parent\"\n",
        )
        .expect("write a malformed override file");

        let broken = run_keymap_resolve("Ctrl+F", Some(settings.clone()), Some(keymap))
            .expect("a broken keymap.toml must not stop the subcommand");
        let baseline =
            run_keymap_resolve("Ctrl+F", Some(settings), Some(dir.path().join("none.toml")))
                .expect("baseline");
        assert_eq!(broken, baseline);
    }

    /// F130: without `--session-store` the workspace shows `--root` and saves nothing.
    #[test]
    fn open_workspace_without_a_session_path_leaves_the_apps_session_alone() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let (ws, _, _) = open_workspace_from_session(
            fixture.path(),
            DriveCache::native(),
            None,
            None,
            &empty_sftp_defaults(),
            &no_auto_workspace_connections(),
            &WorkspaceFixtures::default(),
        )
        .expect("open");
        assert!(ws.session_store().is_none());
    }

    #[test]
    fn open_workspace_from_session_attaches_the_given_path() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store");
        let custom = store_dir.path().join("custom-session.toml");
        let store = Some(quickthorn_core::SessionStore::at(&custom));

        let (ws, _, _) = open_workspace_from_session(
            fixture.path(),
            DriveCache::native(),
            store,
            None,
            &empty_sftp_defaults(),
            &no_auto_workspace_connections(),
            &WorkspaceFixtures::default(),
        )
        .expect("open");
        let attached = ws.session_store().expect("session store attached");
        assert_eq!(attached.path(), custom.as_path());
    }

    /// workspace-network-recovery task 3.1 rewrote this test in place (not
    /// glob-guarded — inline under `src/`, per the implementer brief's own
    /// note): the connections slice's promise was "saved SFTP reconnect
    /// precedes session restore", checked synchronously on
    /// `open_workspace_from_session`'s own return. design.md decision 2
    /// narrows that to "reconnect precedes live remote LISTING" —
    /// `restore_session_with_auto_reconnect` no longer awaits the saved
    /// connect, so the CLI's own `report.auto_reconnect` (checked right at
    /// this call's return) is a best-effort snapshot, almost always still
    /// empty. The settled outcome is read back afterward through
    /// `Workspace::poll_auto_reconnect`, and the matching Unavailable tab
    /// reopens live once that attempt actually completes (the reconnect-
    /// apply sweep, `open_system::reconnect_unavailable_tabs_for`) — this
    /// test now proves THAT contract, the same rewrite
    /// `remote_pane_identity.rs`'s
    /// `auto_reconnect_settles_after_restore_and_reopens_the_matching_unavailable_tab`
    /// applied to the equivalent `quickthorn-core` test. A typed `remote` identity
    /// is now saved on the tab (a bare legacy path never auto-reconnects —
    /// design decision 1, "never guess another share" — so it would no
    /// longer exercise this contract at all).
    #[test]
    fn cli_startup_reconnects_before_restoring_a_remote_tab() {
        use quickthorn_vfs::sftp_fixture::{
            FixtureNode, FixtureServer, FIXTURE_PASS, FIXTURE_USER,
        };

        let server = FixtureServer::start(&[("team", FixtureNode::Dir(&[]))]);
        let local = tempfile::tempdir().expect("local root");
        let stores = tempfile::tempdir().expect("stores");
        let connections_path = stores.path().join("connections.toml");
        ConnectionStore::at(&connections_path)
            .save(SavedConnection {
                id: String::new(),
                nickname: "CLI Vault".to_owned(),
                kind: ConnectionKind::Sftp,
                host: server.addr().ip().to_string(),
                port: server.addr().port(),
                username: FIXTURE_USER.to_owned(),
                remote_root: Some("/".to_owned()),
                share: None,
                auto_reconnect: true,
                auth: Default::default(),
            })
            .expect("save connection");
        // `/`-joined: `Path::join` would splice in `\` on Windows.
        let remote_path = std::path::PathBuf::from(format!(
            "{}/team",
            quickthorn_core::sftp_mount_root(
                FIXTURE_USER,
                &server.addr().ip().to_string(),
                server.addr().port(),
                "/",
            )
            .display()
        ));
        let identity = quickthorn_api::RemoteRouteIdentity::Sftp {
            host: server.addr().ip().to_string(),
            port: server.addr().port(),
            username: FIXTURE_USER.to_owned(),
            root: "/".to_owned(),
            relative_path: "team".to_owned(),
        };
        let session_store = quickthorn_core::SessionStore::at(stores.path().join("session.toml"));
        session_store
            .save(&quickthorn_core::Session {
                active_side: PaneSide::Left,
                quick_view_enabled: false,
                left: quickthorn_core::PaneSession {
                    active_tab: 0,
                    tabs: vec![quickthorn_core::TabSession {
                        route: quickthorn_api::PaneRoute::File {
                            path: remote_path.to_string_lossy().into_owned().into(),
                            remote: Some(identity),
                        },
                        ..quickthorn_core::TabSession::default()
                    }],
                },
                right: quickthorn_core::PaneSession {
                    active_tab: 0,
                    tabs: vec![quickthorn_core::TabSession::default()],
                },
            })
            .expect("save session");
        let sftp = SftpConnectDefaults {
            host: Some(server.addr().ip().to_string()),
            port: Some(server.addr().port()),
            username: Some(FIXTURE_USER.to_owned()),
            password: Some(RedactedString::from_str(FIXTURE_PASS).expect("password")),
            auth: None,
            key_file: None,
            remote_root: Some("/".to_owned()),
            insecure_accept_any_host_key: true,
            accept_new_host_key: false,
            store_password: false,
            known_hosts_path: None,
        };
        let options = WorkspaceConnectionsOptions {
            connections_store: Some(connections_path),
            settings_store: Some(stores.path().join("settings.toml")),
            session_store: Some(session_store.path().to_path_buf()),
            hotlist_store: Some(stores.path().join("hotlist.toml")),
            saved_searches_store: None,
            no_auto_reconnect: false,
            fake_credentials: true,
        };

        let (mut ws, _, report) = open_workspace_from_session(
            local.path(),
            DriveCache::native(),
            Some(session_store),
            None,
            &sftp,
            &options,
            &WorkspaceFixtures::default(),
        )
        .expect("staged CLI startup");

        // Restore itself never waited for the saved connect: the mount was
        // not registered yet when the tab restored, so it is reported as a
        // (self-healing) restore hiccup rather than a synchronously-
        // connected success.
        assert_eq!(report.tab_failures.len(), 1);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let settled = loop {
            let settled = ws.poll_auto_reconnect();
            if !settled.connected_nicknames.is_empty() || !settled.failures.is_empty() {
                break settled;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "auto-reconnect must settle"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(settled.connected_nicknames, ["CLI Vault"]);
        assert!(
            settled.failures.is_empty(),
            "auto-reconnect must succeed, got {:?}",
            settled.failures
        );

        let tab = ws.column(PaneSide::Left).active();
        assert_eq!(
            tab.file().expect("file fixture").path().display(),
            remote_path.to_string_lossy()
        );
        assert!(
            ws.list_locations(false).iter().any(|location| {
                location.kind == LocationKind::Remote
                    && tab
                        .file()
                        .expect("file fixture")
                        .path()
                        .display()
                        .starts_with(location.root.to_string_lossy().as_ref())
            }),
            "restored tab must belong to a registered remote Location"
        );
    }

    /// SessionFlush without a store is a typed refusal (frontend-api spec).
    #[test]
    fn session_flush_without_store_is_refused_through_cli_dispatch() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let (mut ws, ctx) = open_workspace_pair(fixture.path()).expect("workspace");
        assert!(ws.session_store().is_none());

        let err = handle_command(&mut ws, &ctx.registry, Command::SessionFlush)
            .expect_err("flush without store must fail");
        assert_eq!(err.kind, quickthorn_api::ApiErrorKind::SessionIo);
    }

    /// Orderly workspace end must surface SessionFlush I/O failures — not
    /// swallow them with `let _ =` and return Ok.
    #[test]
    fn workspace_end_flush_propagates_session_io_errors() {
        let fixture = tempfile::tempdir().expect("fixture");
        std::fs::write(fixture.path().join("a.txt"), b"a").expect("seed");
        let store_dir = tempfile::tempdir().expect("store dir");
        // Directory where a file is required — SessionStore::save rename fails.
        let session_path = store_dir.path().join("session.toml");
        std::fs::create_dir(&session_path).expect("dir standing in for session.toml");

        let err = run_workspace(
            fixture.path(),
            None,
            None,
            &empty_sftp_defaults(),
            &WorkspaceConnectionsOptions {
                connections_store: None,
                settings_store: None,
                session_store: Some(session_path),
                hotlist_store: Some(store_dir.path().join("hotlist.toml")),
                saved_searches_store: None,
                no_auto_reconnect: true,
                fake_credentials: false,
            },
            std::io::Cursor::new("wait\n"),
        )
        .expect_err("end-of-workspace SessionFlush I/O failure must not be Ok");
        let msg = err.to_string();
        assert!(
            msg.to_lowercase().contains("session") || msg.to_lowercase().contains("io"),
            "error should name the session flush failure, got: {msg}"
        );
    }

    /// Mutate → flush → reopen against a temp `--session-store` preserves
    /// active side, paths, cursor, selection, and history (session-store P2).
    #[test]
    fn workspace_session_flush_reopen_round_trip_via_cli() {
        let fixture = tempfile::tempdir().expect("fixture");
        let left_a = fixture.path().join("pane-a");
        let left_b = fixture.path().join("pane-b");
        std::fs::create_dir(&left_a).expect("dir a");
        std::fs::create_dir(&left_b).expect("dir b");
        std::fs::write(left_a.join("a.txt"), b"a").expect("seed a");
        std::fs::write(left_b.join("b.txt"), b"b").expect("seed b");
        std::fs::write(left_b.join("extra.txt"), b"e").expect("seed extra");

        let store_dir = tempfile::tempdir().expect("store dir");
        let session_path = store_dir.path().join("session.toml");

        let path_a = canonicalize_to_vpath(&left_a).expect("vpath a");
        let path_b = canonicalize_to_vpath(&left_b).expect("vpath b");
        let path_a_str = path_a.display();
        let path_b_str = path_b.display();

        // Open on the fixture root with an injected session store (same
        // attach shape `run_workspace` uses after resolving `--session-store`).
        let (mut ws, ctx) = open_workspace_pair(fixture.path()).expect("workspace");
        ws.set_session_store(quickthorn_core::SessionStore::at(&session_path));
        wait_workspace_ready(&mut ws, &ctx).expect("ready");

        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Navigate {
                path: path_a_str.as_str().into(),
            },
        )
        .expect("navigate left to pane-a");
        wait_workspace_ready(&mut ws, &ctx).expect("ready after nav");

        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "tab.new".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("tab.new");
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Navigate {
                path: path_b_str.as_str().into(),
            },
        )
        .expect("navigate new tab to pane-b");
        wait_workspace_ready(&mut ws, &ctx).expect("ready after second nav");

        // Cursor + selection on the active left tab (pane-b) before switching.
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "select.pattern".into(),
                args: serde_json::json!({ "pattern": "*.txt" }),
            },
        )
        .expect("select.pattern");
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "cursor.to".into(),
                args: serde_json::json!({ "index": 1 }),
            },
        )
        .expect("cursor.to");

        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "panel.switch".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("panel.switch");

        let before = match handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Session)
            .expect("query before flush")
        {
            QueryResult::Session(s) => s,
            other => panic!("expected Session, got {other:?}"),
        };
        assert_eq!(before.active_side, PaneSide::Right);
        assert_eq!(before.left.tabs.len(), 2);
        let before_b = before
            .left
            .tabs
            .iter()
            .find(|t| t.route.file_path().expect("file fixture") == path_b_str.as_str())
            .expect("pane-b tab before flush");
        assert!(
            before_b.cursor_name.is_some(),
            "fixture must set a cursor before flush, got none"
        );
        assert!(
            !before_b.selected_names.is_empty(),
            "fixture must set a selection before flush"
        );
        assert!(
            !before_b.history_back.is_empty(),
            "navigate pane-a→pane-b must leave a non-empty history_back"
        );

        handle_command(&mut ws, &ctx.registry, Command::SessionFlush).expect("flush");
        drop(ws);

        assert!(
            session_path.exists(),
            "SessionFlush must create session.toml"
        );

        // Reopen through the CLI session-open path (`open_from_session`).
        let store = Some(quickthorn_core::SessionStore::at(&session_path));
        let (mut ws, ctx, _) = open_workspace_from_session(
            fixture.path(),
            DriveCache::native(),
            store,
            None,
            &empty_sftp_defaults(),
            &no_auto_workspace_connections(),
            &WorkspaceFixtures::default(),
        )
        .expect("reopen");
        wait_workspace_ready(&mut ws, &ctx).expect("ready after reopen");

        let after = match handle_query(Some(&mut ws), &ctx.registry, &ctx.keymap, Query::Session)
            .expect("query after reopen")
        {
            QueryResult::Session(s) => s,
            other => panic!("expected Session, got {other:?}"),
        };
        assert_eq!(after.active_side, before.active_side);
        assert_eq!(after.left.tabs.len(), before.left.tabs.len());
        let after_paths: Vec<&str> = after
            .left
            .tabs
            .iter()
            .map(|t| t.route.file_path().expect("file fixture"))
            .collect();
        let before_paths: Vec<&str> = before
            .left
            .tabs
            .iter()
            .map(|t| t.route.file_path().expect("file fixture"))
            .collect();
        assert_eq!(after_paths, before_paths);
        assert!(
            after_paths.contains(&path_a_str.as_str())
                && after_paths.contains(&path_b_str.as_str()),
            "restored left tabs must include both fixture paths, got {after_paths:?}"
        );

        let after_b = after
            .left
            .tabs
            .iter()
            .find(|t| t.route.file_path().expect("file fixture") == path_b_str.as_str())
            .expect("pane-b tab after reopen");
        assert_eq!(
            after_b.cursor_name, before_b.cursor_name,
            "cursor_name must round-trip across flush→reopen"
        );
        assert_eq!(
            after_b.selected_names, before_b.selected_names,
            "selected_names must round-trip across flush→reopen"
        );
        assert_eq!(
            after_b.history_back, before_b.history_back,
            "history_back must round-trip across flush→reopen"
        );
        assert_eq!(
            after_b.history_forward, before_b.history_forward,
            "history_forward must round-trip across flush→reopen"
        );
    }

    /// phase-7-ux-polish task 3.1: `quickthorn-cli settings` (show) on a missing
    /// file prints the schema defaults (spec: "Missing file yields
    /// defaults") and creates nothing on disk.
    #[test]
    fn settings_show_on_missing_file_prints_defaults() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_show(Some(settings_path.clone())).expect("show defaults");
        assert!(
            out.contains("ui.theme=system"),
            "show must print the default theme, got: {out}"
        );
        assert!(
            out.contains("ui.first_run_seen=false"),
            "show must print the default flag, got: {out}"
        );
        let default_split = quickthorn_core::Settings::default().ui.pane_split_percent;
        assert!(
            out.contains(&format!("ui.pane_split_percent={default_split}")),
            "show must print the configured pane split default, got: {out}"
        );
        // phase-7 task 1.4: every task-1.3 field must show too, at its
        // schema default (`crates/quickthorn-core/src/settings.rs` defaults),
        // computed here rather than quoted from the brief.
        for needle in [
            "keymap.preset=quickthorn-default",
            "tools.editor=",
            "viewer.default_mode=auto",
            "panel.show_hidden=false",
            "panel.sort_key=name",
            "panel.sort_direction=asc",
            "safety.confirm_permanent_delete=true",
        ] {
            assert!(
                out.contains(needle),
                "show must print the new fields at their defaults, expected `{needle}` in: {out}"
            );
        }
        assert!(
            !settings_path.exists(),
            "a bare show must not create settings.toml"
        );
    }

    /// phase-7-ux-polish task 3.1 / spec scenario "Set and read back via
    /// CLI": `settings set ui.theme night-quickthorn` then `settings` shows
    /// `night-quickthorn` AND the file on disk contains it.
    #[test]
    fn settings_set_theme_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("ui.theme", "night-quickthorn", Some(settings_path.clone()))
            .expect("set ui.theme");
        assert!(
            out.contains("ui.theme=night-quickthorn"),
            "set must echo the applied field, got: {out}"
        );

        // The domain side effect: the update landed in the injected file.
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("theme = \"night-quickthorn\""),
            "settings.toml must carry the updated theme, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("ui.theme=night-quickthorn"),
            "show after set must read the stored theme back, got: {shown}"
        );
        assert!(
            shown.contains("ui.first_run_seen=false"),
            "the untouched field stays at its default, got: {shown}"
        );
    }

    /// `settings set ui.pane_split_percent` crosses the CLI transport and
    /// persists the numeric value rather than merely advertising the field.
    #[test]
    fn settings_set_pane_split_percent_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");
        let fixture_percent = quickthorn_core::Settings::default().ui.pane_split_percent + 13;

        run_settings_set(
            "ui.pane_split_percent",
            &fixture_percent.to_string(),
            Some(settings_path.clone()),
        )
        .expect("set ui.pane_split_percent");

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains(&format!("pane_split_percent = {fixture_percent}")),
            "settings.toml must carry the updated pane split, got: {body}"
        );
        let shown = run_settings_show(Some(settings_path)).expect("show after set");
        assert!(
            shown.contains(&format!("ui.pane_split_percent={fixture_percent}")),
            "show after set must read the pane split back, got: {shown}"
        );
    }

    /// UX-23: `settings set ui.column_widths` crosses the CLI transport, is
    /// shown back, and an out-of-range width earns core's typed refusal.
    #[test]
    fn settings_set_column_widths_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");
        let shown = run_settings_show(Some(settings_path.clone())).expect("show defaults");
        assert!(shown.contains("ui.column_widths=auto"), "got: {shown}");

        run_settings_set("ui.column_widths", "70,90,150", Some(settings_path.clone()))
            .expect("set ui.column_widths");
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(body.contains("[ui.column_widths]"), "got: {body}");
        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(shown.contains("ui.column_widths=70,90,150"), "got: {shown}");

        let err = run_settings_set("ui.column_widths", "70,1,150", Some(settings_path.clone()))
            .expect_err("a 1px column is refused by core");
        assert!(
            err.to_string().contains("ui.column_widths.size"),
            "got: {err}"
        );
        run_settings_set("ui.column_widths", "70,90", Some(settings_path.clone()))
            .expect_err("two widths are not a column-width triple");
        let shown = run_settings_show(Some(settings_path)).expect("show after refusals");
        assert!(shown.contains("ui.column_widths=70,90,150"), "got: {shown}");
    }

    /// `settings set ui.first_run_seen` accepts exactly `true`/`false` and
    /// persists the boolean.
    #[test]
    fn settings_set_first_run_seen_persists_and_refuses_non_boolean() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("ui.first_run_seen", "true", Some(settings_path.clone()))
            .expect("set ui.first_run_seen");
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("first_run_seen = true"),
            "settings.toml must carry the updated flag, got: {body}"
        );
        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("ui.first_run_seen=true"),
            "show after set must read the stored flag back, got: {shown}"
        );

        let err = run_settings_set("ui.first_run_seen", "yes", Some(settings_path.clone()))
            .expect_err("a non-boolean value must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("ui.first_run_seen"),
            "the refusal must name the field, got: {msg}"
        );
        let body_after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            body, body_after,
            "a refused value must leave the stored settings untouched"
        );
    }

    /// `ui.icon_size` is drivable headless like every other settings field:
    /// set it, see it on disk, and read it back through `settings show`.
    #[test]
    fn settings_set_icon_size_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("ui.icon_size", "large", Some(settings_path.clone()))
            .expect("set ui.icon_size");
        assert!(
            out.contains("ui.icon_size=large"),
            "set must echo the applied field, got: {out}"
        );
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("icon_size = \"large\""),
            "settings.toml must carry the icon size, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("ui.icon_size=large"),
            "show must read the stored icon size back, got: {shown}"
        );
    }

    /// Icon size and density are independent on the wire too: setting one
    /// leaves the other exactly as it was.
    #[test]
    fn settings_set_icon_size_and_density_keep_their_own_values() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("ui.density", "compact", Some(settings_path.clone()))
            .expect("set density");
        run_settings_set("ui.icon_size", "large", Some(settings_path.clone()))
            .expect("set icon size");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after both");
        assert!(shown.contains("ui.density=compact"), "got: {shown}");
        assert!(shown.contains("ui.icon_size=large"), "got: {shown}");
    }

    /// An out-of-set icon size earns core's typed refusal and writes nothing.
    #[test]
    fn settings_set_invalid_icon_size_is_refused_and_store_untouched() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("ui.icon_size", "small", Some(settings_path.clone())).expect("seed small");
        let before = std::fs::read_to_string(&settings_path).expect("seeded settings");

        let err = run_settings_set("ui.icon_size", "gigantic", Some(settings_path.clone()))
            .expect_err("an out-of-set icon size must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("SettingsInvalidChoice"),
            "the typed refusal must reach the operator, got: {msg}"
        );
        assert!(msg.contains("ui.icon_size"), "got: {msg}");
        let after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            before, after,
            "a refused icon size must leave the stored settings untouched"
        );
    }

    #[test]
    fn settings_set_cursor_style_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("ui.cursor_style", "bar", Some(settings_path.clone()))
            .expect("set ui.cursor_style");
        assert!(
            out.contains("ui.cursor_style=bar"),
            "set must echo the applied field, got: {out}"
        );
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("cursor_style = \"bar\""),
            "settings.toml must carry the cursor style, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("ui.cursor_style=bar"),
            "show must read the stored cursor style back, got: {shown}"
        );
    }

    #[test]
    fn settings_set_invalid_cursor_style_is_refused_and_store_untouched() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("ui.cursor_style", "thin", Some(settings_path.clone()))
            .expect("seed thin");
        let before = std::fs::read_to_string(&settings_path).expect("seeded settings");

        let err = run_settings_set("ui.cursor_style", "glow", Some(settings_path.clone()))
            .expect_err("an out-of-set cursor style must be refused");
        let msg = err.to_string();
        assert!(msg.contains("SettingsInvalidChoice"), "got: {msg}");
        assert!(msg.contains("ui.cursor_style"), "got: {msg}");
        let after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(before, after);
    }

    #[test]
    fn settings_set_selection_style_and_opacity_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("ui.selection_style", "square", Some(settings_path.clone()))
            .expect("set ui.selection_style");
        assert!(out.contains("ui.selection_style=square"), "got: {out}");

        let out = run_settings_set("ui.selection_opacity", "45", Some(settings_path.clone()))
            .expect("set ui.selection_opacity");
        assert!(out.contains("ui.selection_opacity=45"), "got: {out}");

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(body.contains("selection_style = \"square\""), "got: {body}");
        assert!(body.contains("selection_opacity = 45"), "got: {body}");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(shown.contains("ui.selection_style=square"), "got: {shown}");
        assert!(shown.contains("ui.selection_opacity=45"), "got: {shown}");

        let err = run_settings_set("ui.selection_opacity", "5", Some(settings_path.clone()))
            .expect_err("opacity below 15 must be refused");
        assert!(
            err.to_string().contains("ui.selection_opacity"),
            "got: {err}"
        );
    }

    /// An unknown field is refused with an error naming the valid fields,
    /// and nothing is written.
    #[test]
    fn settings_set_unknown_field_lists_valid_fields() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let err = run_settings_set("ui.language", "en", Some(settings_path.clone()))
            .expect_err("an unknown field must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("ui.language"),
            "the refusal must echo the offending field, got: {msg}"
        );
        // phase-7 task 1.4: the valid-fields list must grow with every field
        // task 1.3 put on the wire, not stay frozen at the original two.
        for needle in [
            "ui.theme",
            "ui.first_run_seen",
            "ui.fn_bar_hidden",
            "ui.icon_size",
            "ui.cursor_style",
            "ui.selection_style",
            "ui.selection_opacity",
            "keymap.preset",
            "tools.editor",
            "viewer.default_mode",
            "panel.show_hidden",
            "panel.sort_key",
            "panel.sort_direction",
            "safety.confirm_permanent_delete",
        ] {
            assert!(
                msg.contains(needle),
                "the refusal must list every valid field, expected `{needle}` in: {msg}"
            );
        }
        assert!(
            !settings_path.exists(),
            "a refused field must not create settings.toml"
        );
    }

    /// An invalid theme reaches core's typed refusal
    /// (`SettingsUnknownTheme`) and leaves the stored settings untouched
    /// (spec: invalid values get a typed refusal).
    #[test]
    fn settings_set_invalid_theme_is_refused_and_store_untouched() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("ui.theme", "dark", Some(settings_path.clone())).expect("seed dark");
        let before = std::fs::read_to_string(&settings_path).expect("seeded settings");

        let err = run_settings_set("ui.theme", "neon", Some(settings_path.clone()))
            .expect_err("an invalid theme must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("SettingsUnknownTheme"),
            "the typed refusal must reach the operator, got: {msg}"
        );
        let after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            before, after,
            "a refused theme must leave the stored settings untouched"
        );
    }

    // -------------------------------------------------------- phase-7 1.4 ---

    /// Enumerated-field round trip (`keymap.preset`): the CLI passes the raw
    /// string through unvalidated and core's typed refusal is what would
    /// reject a bad one — a good value must reach the file on disk and read
    /// back through `settings show`, not just print a `set:` confirmation.
    #[test]
    fn settings_set_keymap_preset_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("keymap.preset", "vanilla-tc", Some(settings_path.clone()))
            .expect("set keymap.preset");
        assert!(
            out.contains("keymap.preset=vanilla-tc"),
            "set must echo the applied field, got: {out}"
        );

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("preset = \"vanilla-tc\""),
            "settings.toml must carry the updated preset, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("keymap.preset=vanilla-tc"),
            "show after set must read the stored preset back, got: {shown}"
        );
    }

    /// `tools.editor` is freeform (not enumerated) — any string is accepted
    /// and must reach disk and read back.
    #[test]
    fn settings_set_tools_editor_persists_freeform_value() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let out = run_settings_set("tools.editor", "nvim", Some(settings_path.clone()))
            .expect("set tools.editor");
        assert!(
            out.contains("tools.editor=nvim"),
            "set must echo the applied field, got: {out}"
        );

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("editor = \"nvim\""),
            "settings.toml must carry the updated editor, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("tools.editor=\"nvim\""),
            "show after set must read the stored editor back, got: {shown}"
        );
    }

    /// `tools.editor` is freeform and editor commands routinely carry flags
    /// (e.g. `code --wait`) — on the one-line `settings:` output, an
    /// unquoted value swallows the following `key=value` pair, making the
    /// line unparseable. The editor value must be quoted so its embedded
    /// space can never be mistaken for the field separator.
    #[test]
    fn settings_show_quotes_editor_value_containing_a_space() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("tools.editor", "code --wait", Some(settings_path.clone()))
            .expect("set tools.editor");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("tools.editor=\"code --wait\""),
            "an editor value with a space must be quoted, got: {shown}"
        );
        // The bug this guards: unquoted, "code --wait viewer.default_mode=auto"
        // reads as a single token, obliterating the boundary between the two
        // fields.
        assert!(
            !shown.contains("tools.editor=code --wait viewer.default_mode=auto"),
            "the editor value must not run unquoted into the next field, got: {shown}"
        );
    }

    #[test]
    fn settings_editor_rules_and_editors_diagnostics_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set(
            "tools.editor_rules",
            r#"[{"extensions":["*.RS",".md"],"editor":"code --reuse-window"}]"#,
            Some(settings_path.clone()),
        )
        .expect("set tools.editor_rules");

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(body.contains("[[tools.editor_rules]]"), "got: {body}");
        assert!(
            body.contains("\"rs\""),
            "extensions must normalize, got: {body}"
        );

        let diag_json = run_editors(None, Some(settings_path), true).expect("run_editors json");
        let parsed: quickthorn_api::EditorDiagnosticsSnapshot =
            serde_json::from_str(&diag_json).expect("valid diagnostics json");
        assert_eq!(parsed.rule_validations.len(), 1);
        assert_eq!(
            parsed.rule_validations[0].args,
            vec!["--reuse-window".to_string()]
        );
    }

    /// Enumerated-field round trip (`viewer.default_mode`).
    #[test]
    fn settings_set_viewer_default_mode_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("viewer.default_mode", "hex", Some(settings_path.clone()))
            .expect("set viewer.default_mode");

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("default_mode = \"hex\""),
            "settings.toml must carry the updated mode, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("viewer.default_mode=hex"),
            "show after set must read the stored mode back, got: {shown}"
        );
    }

    /// Agents toggle Git through `settings set vcs.git`, guarded like the GUI switch.
    #[test]
    fn vcs_git_setting_round_trips_through_the_guarded_command() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show defaults");
        assert!(
            shown.contains("vcs.git=false"),
            "Git starts off, got: {shown}"
        );

        let err = run_settings_set("vcs.git", "yes", Some(settings_path.clone()))
            .expect_err("non-boolean must be refused");
        assert!(err.to_string().contains("vcs.git"));

        // Enabling depends on this machine having Git; either outcome is typed.
        match run_settings_set("vcs.git", "true", Some(settings_path.clone())) {
            Ok(out) => {
                assert_eq!(out, "set: vcs.git=true\n");
                let shown = run_settings_show(Some(settings_path.clone())).expect("show");
                assert!(shown.contains("vcs.git=true"), "got: {shown}");
            }
            Err(err) => assert!(err.to_string().contains("Git is unavailable"), "got: {err}"),
        }

        run_settings_set("vcs.git", "false", Some(settings_path.clone())).expect("disable");
        let shown = run_settings_show(Some(settings_path)).expect("show after disable");
        assert!(shown.contains("vcs.git=false"), "got: {shown}");
    }

    #[test]
    fn vcs_svn_setting_round_trips_through_the_guarded_command() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");
        let field = "vcs.svn";

        let shown = run_settings_show(Some(settings_path.clone())).expect("show defaults");
        assert!(
            shown.contains("vcs.svn=false"),
            "SVN starts off, got: {shown}"
        );

        let err = run_settings_set(field, "yes", Some(settings_path.clone()))
            .expect_err("non-boolean must be refused");
        assert!(err.to_string().contains(field));

        match run_settings_set(field, "true", Some(settings_path.clone())) {
            Ok(out) => {
                assert_eq!(out, "set: vcs.svn=true\n");
                let shown = run_settings_show(Some(settings_path.clone())).expect("show");
                assert!(shown.contains("vcs.svn=true"), "got: {shown}");
            }
            Err(err) => assert!(err.to_string().contains("SVN is unavailable"), "got: {err}"),
        }

        run_settings_set(field, "false", Some(settings_path.clone())).expect("disable");
        let shown = run_settings_show(Some(settings_path)).expect("show after disable");
        assert!(shown.contains("vcs.svn=false"), "got: {shown}");
    }

    #[test]
    fn viewer_wrap_settings_cli_round_trip_independently_and_refuse_invalid_boolean() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("viewer.wrap_f3", "true", Some(settings_path.clone()))
            .expect("set F3 wrap");
        run_settings_set(
            "viewer.wrap_quick_view",
            "false",
            Some(settings_path.clone()),
        )
        .expect("set quick-view wrap");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show viewer wraps");
        assert!(shown.contains("viewer.wrap_f3=true"));
        assert!(shown.contains("viewer.wrap_quick_view=false"));
        let before = std::fs::read_to_string(&settings_path).expect("read stored settings");

        let err = run_settings_set("viewer.wrap_quick_view", "yes", Some(settings_path.clone()))
            .expect_err("non-boolean quick-view wrap must be refused");
        assert!(err.to_string().contains("viewer.wrap_quick_view"));
        assert_eq!(
            std::fs::read_to_string(settings_path).expect("read after refusal"),
            before,
            "invalid boolean must preserve both stored wrap settings"
        );
    }

    /// v2-b task 1.1: `viewer.maximized_f3` round-trips through the CLI
    /// independently of its `wrap_f3` sibling, and a rejected write (a
    /// non-boolean value) leaves the stored setting unchanged — same shape
    /// as [`viewer_wrap_settings_cli_round_trip_independently_and_refuse_invalid_boolean`].
    #[test]
    fn viewer_maximized_f3_cli_round_trip_independently_and_refuse_invalid_boolean() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("viewer.wrap_f3", "true", Some(settings_path.clone()))
            .expect("set F3 wrap");
        run_settings_set("viewer.maximized_f3", "true", Some(settings_path.clone()))
            .expect("set F3 maximized");

        let shown = run_settings_show(Some(settings_path.clone())).expect("show viewer settings");
        assert!(shown.contains("viewer.wrap_f3=true"));
        assert!(shown.contains("viewer.maximized_f3=true"));
        let before = std::fs::read_to_string(&settings_path).expect("read stored settings");

        let err = run_settings_set("viewer.maximized_f3", "yes", Some(settings_path.clone()))
            .expect_err("non-boolean maximized_f3 must be refused");
        assert!(err.to_string().contains("viewer.maximized_f3"));
        assert_eq!(
            std::fs::read_to_string(settings_path).expect("read after refusal"),
            before,
            "invalid boolean must preserve the stored maximized_f3 value and its wrap_f3 sibling"
        );
    }

    /// Boolean-field round trip (`panel.show_hidden`) plus its strict
    /// `true`/`false` parse — a non-boolean value is refused naming the
    /// field, and the store stays untouched.
    #[test]
    fn settings_set_panel_show_hidden_persists_and_refuses_non_boolean() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("panel.show_hidden", "true", Some(settings_path.clone()))
            .expect("set panel.show_hidden");
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("show_hidden = true"),
            "settings.toml must carry the updated flag, got: {body}"
        );
        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("panel.show_hidden=true"),
            "show after set must read the stored flag back, got: {shown}"
        );

        let err = run_settings_set("panel.show_hidden", "yes", Some(settings_path.clone()))
            .expect_err("a non-boolean value must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("panel.show_hidden"),
            "the refusal must name the field, got: {msg}"
        );
        let body_after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            body, body_after,
            "a refused value must leave the stored settings untouched"
        );
    }

    /// `panel.sort_key`/`panel.sort_direction` round trip, each set to a
    /// value that differs from `PanelSettings::default()` (`name`/`asc`) so
    /// the assertion can't pass merely because the field happened to already
    /// be at its default.
    #[test]
    fn settings_set_panel_sort_key_and_direction_then_show_round_trip() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("panel.sort_key", "size", Some(settings_path.clone()))
            .expect("set panel.sort_key");
        run_settings_set("panel.sort_direction", "desc", Some(settings_path.clone()))
            .expect("set panel.sort_direction");

        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("sort_key = \"size\""),
            "settings.toml must carry the updated sort_key, got: {body}"
        );
        assert!(
            body.contains("sort_direction = \"desc\""),
            "settings.toml must carry the updated sort_direction, got: {body}"
        );

        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("panel.sort_key=size"),
            "show after set must read the stored sort_key back, got: {shown}"
        );
        assert!(
            shown.contains("panel.sort_direction=desc"),
            "show after set must read the stored sort_direction back, got: {shown}"
        );
    }

    /// Boolean-field round trip (`safety.confirm_permanent_delete`), set to
    /// `false` — the opposite of its schema default (`true`) — so a no-op
    /// implementation can't pass by accident.
    #[test]
    fn settings_set_confirm_permanent_delete_persists_and_refuses_non_boolean() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set(
            "safety.confirm_permanent_delete",
            "false",
            Some(settings_path.clone()),
        )
        .expect("set safety.confirm_permanent_delete");
        let body = std::fs::read_to_string(&settings_path).expect("settings file written");
        assert!(
            body.contains("confirm_permanent_delete = false"),
            "settings.toml must carry the updated flag, got: {body}"
        );
        let shown = run_settings_show(Some(settings_path.clone())).expect("show after set");
        assert!(
            shown.contains("safety.confirm_permanent_delete=false"),
            "show after set must read the stored flag back, got: {shown}"
        );

        let err = run_settings_set(
            "safety.confirm_permanent_delete",
            "nope",
            Some(settings_path.clone()),
        )
        .expect_err("a non-boolean value must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("safety.confirm_permanent_delete"),
            "the refusal must name the field, got: {msg}"
        );
        let body_after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            body, body_after,
            "a refused value must leave the stored settings untouched"
        );
    }

    /// An invalid value for a new (task-1.3) enumerated field reaches core's
    /// typed `SettingsInvalidChoice` refusal — proving the CLI does not
    /// duplicate the schema's enumerated sets itself — and leaves the store
    /// untouched.
    #[test]
    fn settings_set_invalid_keymap_preset_is_refused_and_store_untouched() {
        let store_dir = tempfile::tempdir().expect("store dir");
        let settings_path = store_dir.path().join("settings.toml");

        run_settings_set("keymap.preset", "vanilla-tc", Some(settings_path.clone()))
            .expect("seed vanilla-tc");
        let before = std::fs::read_to_string(&settings_path).expect("seeded settings");

        let err = run_settings_set("keymap.preset", "emacs", Some(settings_path.clone()))
            .expect_err("an invalid preset must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("SettingsInvalidChoice"),
            "the typed refusal must reach the operator, got: {msg}"
        );
        let after = std::fs::read_to_string(&settings_path).expect("settings file");
        assert_eq!(
            before, after,
            "a refused preset must leave the stored settings untouched"
        );
    }

    /// Env mutations are process-global; serialize tests that touch them.
    static EDIT_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// CLI workspace open + FakeEditor inject: `file.edit` records the OS path.
    #[test]
    fn file_edit_with_fake_editor_records_os_path() {
        use quickthorn_platform::editor::{EditorLauncher, FakeEditor};
        use std::sync::Arc;

        let _guard = EDIT_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev_visual = std::env::var_os("VISUAL");
        let prev_editor = std::env::var_os("EDITOR");
        std::env::remove_var("VISUAL");
        std::env::set_var("EDITOR", "/fake-editor-for-cli-test");

        let fixture = tempfile::tempdir().expect("fixture");
        let notes = fixture.path().join("notes.txt");
        std::fs::write(&notes, b"hello\n").expect("seed");

        let (mut ws, ctx, _) = open_workspace_at(fixture.path()).expect("workspace");
        let fake = Arc::new(FakeEditor::new());
        ws.set_editor_launcher(Arc::clone(&fake) as Arc<dyn EditorLauncher>);

        let file_vpath = canonicalize_to_vpath(&notes).expect("vpath");
        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "file.edit".into(),
                args: serde_json::json!({ "path": file_vpath.display() }),
            },
        )
        .expect("file.edit must succeed with FakeEditor");

        let launched = fake.launched();
        assert_eq!(launched.len(), 1, "FakeEditor must record one launch");
        assert_eq!(
            launched[0].program,
            PathBuf::from("/fake-editor-for-cli-test"),
            "editor program must come from EDITOR"
        );
        let expected_os = notes
            .canonicalize()
            .expect("fixture notes must canonicalize");
        assert_eq!(
            launched[0].args,
            vec![expected_os.into_os_string()],
            "FakeEditor must record the file OS path as the final argument"
        );

        match prev_visual {
            Some(v) => std::env::set_var("VISUAL", v),
            None => std::env::remove_var("VISUAL"),
        }
        match prev_editor {
            Some(v) => std::env::set_var("EDITOR", v),
            None => std::env::remove_var("EDITOR"),
        }
    }

    /// `run_edit` refuses a directory target without spawning.
    #[test]
    fn run_edit_refuses_directory() {
        use quickthorn_platform::editor::{EditorLauncher, FakeEditor};
        use std::sync::Arc;

        let _guard = EDIT_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev_visual = std::env::var_os("VISUAL");
        let prev_editor = std::env::var_os("EDITOR");
        std::env::remove_var("VISUAL");
        std::env::set_var("EDITOR", "/fake-editor-for-cli-test");

        let fixture = tempfile::tempdir().expect("fixture");
        let sub = fixture.path().join("subdir");
        std::fs::create_dir(&sub).expect("subdir");
        std::fs::write(sub.join("x.txt"), b"x").expect("seed");

        // Inject Fake so a mistaken spawn would be visible.
        let (mut ws, ctx, _) = open_workspace_at(fixture.path()).expect("workspace");
        let fake = Arc::new(FakeEditor::new());
        ws.set_editor_launcher(Arc::clone(&fake) as Arc<dyn EditorLauncher>);
        let dir_vpath = canonicalize_to_vpath(&sub).expect("vpath");
        let err = handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "file.edit".into(),
                args: serde_json::json!({ "path": dir_vpath.display() }),
            },
        )
        .expect_err("directory must be refused");
        assert!(
            fake.launched().is_empty(),
            "directory refuse must not spawn"
        );
        let msg = describe_api_error(&err);
        assert!(
            msg.to_lowercase().contains("dir") || msg.contains("IsADirectory"),
            "directory refuse must be actionable, got: {msg}"
        );

        // Also exercise the one-shot CLI entry (uses Os launcher; no spawn on refuse).
        let err = run_edit(&sub).expect_err("run_edit directory must fail");
        let msg = err.to_string();
        assert!(
            msg.to_lowercase().contains("dir") || msg.contains("IsADirectory"),
            "run_edit directory refuse must be actionable, got: {msg}"
        );

        match prev_visual {
            Some(v) => std::env::set_var("VISUAL", v),
            None => std::env::remove_var("VISUAL"),
        }
        match prev_editor {
            Some(v) => std::env::set_var("EDITOR", v),
            None => std::env::remove_var("EDITOR"),
        }
    }

    /// Env mutations for QUICKTHORN_TERMINAL are process-global; serialize.
    static TERMINAL_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// CLI workspace open + FakeTerminal inject: `shell.open_terminal` records cwd.
    #[test]
    fn shell_open_terminal_with_fake_terminal_records_os_cwd() {
        use quickthorn_platform::terminal::{FakeTerminal, TerminalLauncher};
        use std::sync::Arc;

        let _guard = TERMINAL_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = std::env::var_os("QUICKTHORN_TERMINAL");
        std::env::set_var("QUICKTHORN_TERMINAL", "/fake-terminal-for-cli-test");

        let fixture = tempfile::tempdir().expect("fixture");
        let (mut ws, ctx, _) = open_workspace_at(fixture.path()).expect("workspace");
        let fake = Arc::new(FakeTerminal::new());
        ws.set_terminal_launcher(Arc::clone(&fake) as Arc<dyn TerminalLauncher>);

        handle_command(
            &mut ws,
            &ctx.registry,
            Command::Execute {
                binding_chord: None,
                id: "shell.open_terminal".into(),
                args: serde_json::json!(null),
            },
        )
        .expect("shell.open_terminal must succeed with FakeTerminal");

        let launched = fake.launched();
        assert_eq!(launched.len(), 1, "FakeTerminal must record one launch");
        assert_eq!(
            launched[0].0,
            PathBuf::from("/fake-terminal-for-cli-test"),
            "terminal program must come from QUICKTHORN_TERMINAL"
        );
        let expected_os = fixture
            .path()
            .canonicalize()
            .expect("fixture must canonicalize");
        assert_eq!(
            launched[0].1, expected_os,
            "FakeTerminal must record the pane OS cwd"
        );

        match prev {
            Some(v) => std::env::set_var("QUICKTHORN_TERMINAL", v),
            None => std::env::remove_var("QUICKTHORN_TERMINAL"),
        }
    }

    /// `run_terminal` refuses a file target without spawning.
    #[test]
    fn run_terminal_refuses_file() {
        let _guard = TERMINAL_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = std::env::var_os("QUICKTHORN_TERMINAL");
        std::env::set_var("QUICKTHORN_TERMINAL", "/fake-terminal-for-cli-test");

        let fixture = tempfile::tempdir().expect("fixture");
        let notes = fixture.path().join("notes.txt");
        std::fs::write(&notes, b"hello\n").expect("seed");

        let err = run_terminal(&notes).expect_err("file must be refused");
        let msg = err.to_string();
        assert!(
            msg.to_lowercase().contains("dir") || msg.to_lowercase().contains("not a directory"),
            "run_terminal file refuse must be actionable, got: {msg}"
        );

        match prev {
            Some(v) => std::env::set_var("QUICKTHORN_TERMINAL", v),
            None => std::env::remove_var("QUICKTHORN_TERMINAL"),
        }
    }

    /// Task 1.8: wire `ViewResult` text payload must keep the greppable
    /// `L0001:` stdout contract that workspace `query view` / `quickthorn-cli view`
    /// already ship.
    #[test]
    fn format_view_result_text_keeps_l0001_line_contract() {
        use quickthorn_api::{
            DetectedEncoding, ResolvedViewerMode, VPathRepr, ViewPayload, ViewResult, ViewTextLine,
            ViewTextWindow,
        };
        let view = ViewResult {
            path: VPathRepr::from("/tmp/a.txt"),
            mode: ResolvedViewerMode::Text,
            encoding: Some(DetectedEncoding::Utf8),
            file_size: 12,
            search: None,
            navigation: None,
            document_kind: None,
            rich_preview: None,
            payload: ViewPayload::Text(ViewTextWindow {
                lines: vec![
                    ViewTextLine {
                        line_index: 0,
                        byte_offset: 0,
                        text: "alpha".into(),
                    },
                    ViewTextLine {
                        line_index: 1,
                        byte_offset: 6,
                        text: "beta".into(),
                    },
                ],
                spans: vec![],
                match_spans: vec![],
                exhausted: true,
                indexed_lines: 2,
            }),
        };
        let out = format_view_result(&view).expect("text view formats");
        assert_eq!(
            out,
            "L0001: alpha\nL0002: beta\nindexed_lines=2 exhausted=true first_byte=0\n"
        );
    }

    #[test]
    fn viewer_search_cli_format_reports_wrap_progress_spans_and_typed_failure() {
        use quickthorn_api::{
            ApiError, ApiErrorKind, DetectedEncoding, ResolvedViewerMode, VPathRepr, ViewMatchSpan,
            ViewNavigationState, ViewPayload, ViewResult, ViewSearchCriteria, ViewSearchDirection,
            ViewSearchMatch, ViewSearchPhase, ViewSearchState, ViewTextLine, ViewTextWindow,
        };

        let mut view = ViewResult {
            path: VPathRepr::from("/tmp/search.txt"),
            mode: ResolvedViewerMode::Text,
            encoding: Some(DetectedEncoding::Utf8),
            file_size: 17,
            search: Some(ViewSearchState {
                generation: 7,
                criteria: ViewSearchCriteria {
                    needle: "hit".into(),
                    match_case: true,
                    regex: false,
                },
                direction: ViewSearchDirection::Backward,
                phase: ViewSearchPhase::Found,
                bytes_scanned: 11,
                total_bytes: 17,
                wrapped: true,
                active_match: Some(ViewSearchMatch {
                    byte_start: 8,
                    byte_end: 11,
                    line: 1,
                    byte_column: 2,
                }),
                failure: None,
            }),
            navigation: Some(ViewNavigationState {
                revision: 7,
                target_line: 1,
            }),
            document_kind: None,
            rich_preview: None,
            payload: ViewPayload::Text(ViewTextWindow {
                lines: vec![ViewTextLine {
                    line_index: 1,
                    byte_offset: 6,
                    text: "xxhit".into(),
                }],
                spans: vec![],
                match_spans: vec![ViewMatchSpan {
                    line_index: 1,
                    byte_start: 2,
                    byte_end: 5,
                    active: true,
                }],
                exhausted: true,
                indexed_lines: 2,
            }),
        };

        let found = format_view_result(&view).expect("found search formats");
        for expected in [
            "viewer_search: generation=7 phase=found bytes_scanned=11 total_bytes=17 direction=backward match_case=true wrapped=true needle=\"hit\"",
            "viewer_match: byte_start=8 byte_end=11 line_zero_based=1 line_one_based=2 byte_column=2",
            "viewer_navigation: revision=7 target_line_zero_based=1 target_line_one_based=2",
            "viewer_match_span: line_zero_based=1 line_one_based=2 byte_start=2 byte_end=5 active=true",
        ] {
            assert!(found.contains(expected), "missing `{expected}` in:\n{found}");
        }

        view.search = Some(ViewSearchState {
            generation: 8,
            criteria: ViewSearchCriteria {
                needle: "hit".into(),
                match_case: true,
                regex: false,
            },
            direction: ViewSearchDirection::Forward,
            phase: ViewSearchPhase::Failed,
            bytes_scanned: 4,
            total_bytes: 17,
            wrapped: false,
            active_match: None,
            failure: Some(ApiError {
                kind: ApiErrorKind::Ops,
                target: Some("/tmp/search.txt".into()),
                reason: "fixture read failed".into(),
                action: Some("retry".into()),
            }),
        });
        view.navigation = None;
        let failed = format_view_result(&view).expect("failed search state formats");
        assert!(
            failed.contains(
                "viewer_search: generation=8 phase=failed bytes_scanned=4 total_bytes=17 direction=forward match_case=true wrapped=false needle=\"hit\""
            ),
            "failed search must retain phase and byte progress; got:\n{failed}"
        );
        assert!(
            failed.contains(
                "viewer_search_failure: kind=Ops target=\"/tmp/search.txt\" reason=\"fixture read failed\" action=\"retry\""
            ),
            "asynchronous failure must retain every typed field; got:\n{failed}"
        );

        let search = view.search.as_mut().expect("search state");
        search.phase = ViewSearchPhase::Searching;
        search.failure = None;
        let searching = format_view_result(&view).expect("searching state formats");
        assert!(
            searching.contains("phase=searching bytes_scanned=4 total_bytes=17"),
            "exec-nowait queries need a stable in-progress record; got:\n{searching}"
        );
    }

    /// Discriminating hex fixture: wrong row formatting would still produce
    /// *some* hex-looking line — assert the exact offset/hex/ascii shape.
    #[test]
    fn format_view_result_hex_keeps_offset_hex_ascii_contract() {
        use quickthorn_api::{
            ResolvedViewerMode, VPathRepr, ViewHexRow, ViewHexWindow, ViewPayload, ViewResult,
        };
        let view = ViewResult {
            path: VPathRepr::from("/tmp/b.bin"),
            mode: ResolvedViewerMode::Hex,
            encoding: None,
            file_size: 4,
            search: None,
            navigation: None,
            document_kind: None,
            rich_preview: None,
            payload: ViewPayload::Hex(ViewHexWindow {
                rows: vec![ViewHexRow {
                    offset: 0x10,
                    hex: "61 62".into(),
                    ascii: "ab".into(),
                }],
            }),
        };
        let out = format_view_result(&view).expect("hex view formats");
        assert_eq!(out, "00000010  61 62  |ab|\n");
    }

    /// Image meta must keep `format= width= height=` — not dump preview bytes.
    #[test]
    fn format_view_result_image_keeps_meta_contract() {
        use quickthorn_api::{
            ResolvedViewerMode, VPathRepr, ViewImageFormat, ViewImageInfo, ViewPayload, ViewResult,
        };
        let view = ViewResult {
            path: VPathRepr::from("/tmp/c.png"),
            mode: ResolvedViewerMode::Image,
            encoding: None,
            file_size: 64,
            search: None,
            navigation: None,
            document_kind: None,
            rich_preview: None,
            payload: ViewPayload::Image(ViewImageInfo {
                format: ViewImageFormat::Png,
                width: 2,
                height: 3,
                preview: Some(vec![1, 2, 3]),
            }),
        };
        let out = format_view_result(&view).expect("image view formats");
        assert_eq!(out, "format=png width=2 height=3\n");
        assert!(
            !out.contains('\u{0001}'),
            "preview bytes must never appear in CLI stdout"
        );
    }

    /// `connections list` stdout must stay the same shape when sourced from
    /// `ConnectionInfo` (wire) instead of `SavedConnection` (in-process).
    /// Status flags are intentionally omitted from the printed line.
    #[test]
    fn format_connection_info_matches_legacy_list_line() {
        use quickthorn_api::{ConnectionInfo, ConnectionKind, LocationAvailability};
        let info = ConnectionInfo {
            transport: Default::default(),
            id: "c0a1b2c3d4e5f607".into(),
            nickname: "lab".into(),
            kind: ConnectionKind::Sftp,
            host: "sftp.example".into(),
            port: 2222,
            username: "alice".into(),
            remote_root: Some("/data".into()),
            auto_reconnect: true,
            share: None,
            location_id: "loc:sftp:alice@sftp.example:2222/data".into(),
            connected: true,
            availability: LocationAvailability::Available,
            credential_present: true,
            auth: Default::default(),
            key_file: None,
        };
        let out = format_connection_info(&info);
        assert_eq!(
            out,
            "connection: nickname=lab kind=sftp host=sftp.example port=2222 user=alice \
             remote_root=/data auto_reconnect=true\n"
        );
        assert!(
            !out.contains("connected=") && !out.contains("credential"),
            "list line must not grow status flags (stdout contract)"
        );
    }

    /// Default remote_root when absent is `/` — same as print_saved_connection.
    #[test]
    fn format_connection_info_defaults_remote_root_to_slash() {
        use quickthorn_api::{ConnectionInfo, ConnectionKind, LocationAvailability};
        let info = ConnectionInfo {
            transport: Default::default(),
            id: "c0a1b2c3d4e5f608".into(),
            nickname: "n".into(),
            kind: ConnectionKind::Sftp,
            host: "h".into(),
            port: 22,
            username: "u".into(),
            remote_root: None,
            auto_reconnect: false,
            share: None,
            location_id: "loc:sftp:u@h:22/".into(),
            connected: false,
            availability: LocationAvailability::Unknown,
            credential_present: false,
            auth: Default::default(),
            key_file: None,
        };
        let out = format_connection_info(&info);
        assert!(
            out.contains("remote_root=/ "),
            "absent remote_root must print `/`, got: {out}"
        );
    }

    /// SMB list rows must name kind and share and must not grow a password field.
    #[test]
    fn format_connection_info_smb_lists_share_without_password() {
        use quickthorn_api::{ConnectionInfo, ConnectionKind, LocationAvailability};
        let nickname = "media";
        let host = "atheneum";
        let share = "multimedia";
        let info = ConnectionInfo {
            transport: Default::default(),
            id: "c0a1b2c3d4e5f609".into(),
            nickname: nickname.into(),
            kind: ConnectionKind::Smb,
            host: host.into(),
            port: 0,
            username: String::new(),
            remote_root: None,
            auto_reconnect: true,
            share: Some(share.into()),
            location_id: format!("loc:smb:{host}/{share}"),
            connected: false,
            availability: LocationAvailability::Unknown,
            credential_present: false,
            auth: Default::default(),
            key_file: None,
        };
        let out = format_connection_info(&info);
        let expected = format!(
            "connection: nickname={nickname} kind=smb host={host} share={share} auto_reconnect=true\n"
        );
        assert_eq!(out, expected);
        let lower = out.to_ascii_lowercase();
        assert!(
            !lower.contains("password") && !lower.contains("passwd"),
            "SMB list line must not print a password field, got: {out}"
        );
    }

    /// `connections save --kind smb --share` must parse without `--user` / `--password`.
    #[test]
    fn connections_save_accepts_kind_smb_and_share_without_user_or_password() {
        let nickname = "media";
        let host = "atheneum";
        let share = "multimedia";
        let parsed = Cli::try_parse_from([
            "quickthorn-cli",
            "connections",
            "save",
            "--nickname",
            nickname,
            "--host",
            host,
            "--kind",
            "smb",
            "--share",
            share,
            "--auto-reconnect",
            "--store",
            "/tmp/connections.toml",
        ]);
        assert!(
            parsed.is_ok(),
            "SMB save must parse --kind smb --share without --user/--password, got {parsed:?}"
        );
        let Ok(Cli {
            command: Commands::Connections { action },
        }) = parsed
        else {
            panic!("expected connections save");
        };
        let line = format!("{action:?}");
        assert!(
            line.to_ascii_lowercase().contains("smb"),
            "parsed save must carry kind=smb, got {action:?}"
        );
        assert!(
            line.contains(share),
            "parsed save must carry share={share}, got {action:?}"
        );
        assert!(
            // A field, not the `auth: Password` method value.
            !line.to_ascii_lowercase().contains("password:"),
            "parsed save must not carry a password field, got {action:?}"
        );
    }

    /// `connections save --kind smb --share` then list shows kind/share and no password.
    #[test]
    fn format_connection_info_smb_save_and_list_round_trip() {
        use quickthorn_api::ConnectionKind;
        let nickname = "media";
        let host = "atheneum";
        let share = "multimedia";
        let dir = tempfile::tempdir().expect("tempdir");
        let store = dir.path().join("connections.toml");
        run_connections(ConnectionsAction::Save {
            tls_mode: None,
            unencrypted: false,
            bearer: false,
            nickname: nickname.into(),
            kind: CliConnectionKind::Smb,
            host: host.into(),
            user: None,
            port: 22,
            remote_root: None,
            share: Some(share.into()),
            auto_reconnect: true,
            auth: CliSftpAuth::Password,
            key_file: None,
            store: Some(store.clone()),
        })
        .expect("save smb");

        let on_disk = std::fs::read_to_string(&store).expect("read toml");
        assert!(
            on_disk.contains("kind = \"smb\""),
            "TOML kind must be smb, got:\n{on_disk}"
        );
        assert!(
            on_disk.contains(&format!("share = \"{share}\"")),
            "TOML must persist share, got:\n{on_disk}"
        );
        assert!(
            !on_disk.to_ascii_lowercase().contains("password"),
            "on-disk TOML must not contain a password field, got:\n{on_disk}"
        );

        let (mut ws, ctx, _root) =
            open_connections_workspace(Some(store)).expect("open connections workspace");
        let result = handle_query(
            Some(&mut ws),
            &ctx.registry,
            &ctx.keymap,
            Query::Connections,
        )
        .expect("query connections");
        let QueryResult::Connections(infos) = result else {
            panic!("expected QueryResult::Connections, got {result:?}");
        };
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].kind, ConnectionKind::Smb);
        assert_eq!(infos[0].share.as_deref(), Some(share));
        let out = format_connection_info(&infos[0]);
        let expected = format!(
            "connection: nickname={nickname} kind=smb host={host} share={share} auto_reconnect=true\n"
        );
        assert_eq!(out, expected);
        let lower = out.to_ascii_lowercase();
        assert!(
            !lower.contains("password") && !lower.contains("passwd"),
            "listed SMB row must not print a password field, got: {out}"
        );
    }

    /// `query connection-record` answers with the stored record (stable id
    /// included) and answers "absent" — as data, not a refusal — for an id
    /// nothing carries, the same shape `Query::Job` uses for an evicted job.
    #[test]
    fn query_connection_record_reports_absent_as_data() {
        let nickname = "record-query";
        let host = "sftp.example";
        let dir = tempfile::tempdir().expect("tempdir");
        let store = dir.path().join("connections.toml");
        run_connections(ConnectionsAction::Save {
            tls_mode: None,
            unencrypted: false,
            bearer: false,
            nickname: nickname.into(),
            kind: CliConnectionKind::Sftp,
            host: host.into(),
            user: Some("quickthorn".into()),
            port: 22,
            remote_root: Some("/srv".into()),
            share: None,
            auto_reconnect: false,
            auth: CliSftpAuth::Password,
            key_file: None,
            store: Some(store.clone()),
        })
        .expect("save sftp");
        let (mut ws, ctx, _root) = open_connections_workspace(Some(store)).expect("open");

        let listed = handle_query(
            Some(&mut ws),
            &ctx.registry,
            &ctx.keymap,
            Query::Connections,
        )
        .expect("query connections");
        let QueryResult::Connections(infos) = listed else {
            panic!("expected QueryResult::Connections, got {listed:?}");
        };
        let record = infos.first().expect("the saved record is listed").clone();
        assert!(
            !record.id.is_empty(),
            "the store must mint a stable record id"
        );

        let out = format_connection_record(&mut ws, &ctx, &record.id).expect("record present");
        let expected = json_record("connection", &record).expect("serialize expected record");
        assert_eq!(
            out, expected,
            "the id-addressed read must answer the same row Query::Connections reports"
        );

        let absent = format_connection_record(&mut ws, &ctx, "c0000000000000000")
            .expect("absence is data, not a refusal");
        assert_eq!(absent, "connection: (none)\n");
    }

    /// The attempt reads answer truthfully on a live workspace with no work in
    /// flight: an empty bounded window carrying a re-anchor generation, an
    /// absent attempt as data, and the oversize-window refusal surfaced as the
    /// typed bound instead of an unbounded page.
    #[test]
    fn query_connection_attempts_reports_empty_window_absence_and_the_bound() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = dir.path().join("connections.toml");
        let (mut ws, ctx, _root) = open_connections_workspace(Some(store)).expect("open");

        let window = format_connection_attempts(
            &mut ws,
            &ctx,
            quickthorn_api::ConnectionAttemptWindow::default(),
        )
        .expect("empty attempt window");
        let payload = window
            .strip_prefix("connection-attempts: ")
            .expect("window record prefix");
        let value: serde_json::Value = serde_json::from_str(payload.trim()).expect("window json");
        assert_eq!(value["status"], "window");
        assert_eq!(value["pending"].as_array().map(Vec::len), Some(0));
        assert_eq!(value["terminal"].as_array().map(Vec::len), Some(0));
        assert!(
            value["generation"].is_u64(),
            "a read must carry the generation to re-anchor against, got {value}"
        );

        let absent = format_connection_attempt(&mut ws, &ctx, 0, None)
            .expect("absence is data, not a refusal");
        assert_eq!(absent, "connection-attempt: (none)\n");

        let refused = format_connection_attempts(
            &mut ws,
            &ctx,
            quickthorn_api::ConnectionAttemptWindow {
                offset: 0,
                len: Some(quickthorn_api::CONNECTION_ATTEMPT_MAX_WINDOW + 1),
                generation: None,
            },
        )
        .expect_err("a window above the bound must be refused");
        let message = refused.to_string();
        assert!(
            message.contains("WindowLenExceeded") && message.contains("128"),
            "the typed bound refusal must name the limit, got: {message}"
        );
    }

    #[test]
    fn run_smb_assist_open_fails_without_matching_location() {
        use quickthorn_platform::opener::FakeOpener;
        let host = "nas.local";
        let share = "Public";
        let dir = tempfile::tempdir().expect("tempdir");
        let fixture_path = dir.path().join("drives.json");
        let other_root = dir.path().join("mnt").join("fileserver.lan").join("docs");
        std::fs::create_dir_all(&other_root).expect("other root");
        let fixture = serde_json::json!([
            {
                "root": other_root,
                "label": "fileserver.lan",
                "kind": "network"
            }
        ]);
        std::fs::write(
            &fixture_path,
            serde_json::to_vec(&fixture).expect("serialize fixture"),
        )
        .expect("write drives fixture");
        let opener = Arc::new(FakeOpener::new());
        let err = run_smb_assist(
            host,
            share,
            true,
            Arc::clone(&opener) as Arc<dyn SystemOpener>,
            Some(&fixture_path),
        )
        .expect_err("open without a matching Location must fail");
        let text = err.to_string();
        let lower = text.to_ascii_lowercase();
        assert!(
            lower.contains("did not appear"),
            "typed missing-Location reason, got: {text}"
        );
        assert!(
            !lower.contains("file manager opened") && !lower.contains("handler: opened"),
            "must not report file-manager success on a miss, got: {text}"
        );
        assert!(
            !lower.contains("password") && !lower.contains("passwd") && !text.contains('@'),
            "SMB failure must stay secret-free, got: {text}"
        );
        let expected = plan_smb_mount(host, share).expect("shared plan");
        assert_eq!(
            opener.mounted_invokes(),
            vec![expected.invoke.clone()],
            "miss still invokes mount argv"
        );
        assert!(opener.opened_urls().is_empty());
    }

    #[test]
    fn run_smb_assist_open_names_matching_network_location() {
        use quickthorn_platform::opener::FakeOpener;
        let host = "nas.local";
        let share = "Public";
        let dir = tempfile::tempdir().expect("tempdir");
        let fixture_path = dir.path().join("drives.json");
        let matching_root = dir.path().join("mnt").join(host).join(share);
        let other_root = dir.path().join("mnt").join("fileserver.lan").join("docs");
        std::fs::create_dir_all(&matching_root).expect("matching root");
        std::fs::create_dir_all(&other_root).expect("other root");
        let fixture = serde_json::json!([
            {
                "root": other_root,
                "label": "fileserver.lan",
                "kind": "network"
            },
            {
                "root": matching_root,
                "label": host,
                "kind": "network",
                "smb_identity": {
                    "host": host,
                    "share": share
                }
            }
        ]);
        std::fs::write(
            &fixture_path,
            serde_json::to_vec(&fixture).expect("serialize fixture"),
        )
        .expect("write drives fixture");
        let opener = Arc::new(FakeOpener::new());
        let out = run_smb_assist(
            host,
            share,
            true,
            Arc::clone(&opener) as Arc<dyn SystemOpener>,
            Some(&fixture_path),
        )
        .expect("open succeeds when a matching Location is listed");
        assert!(
            out.contains("kind=network"),
            "success must name a network Location, got: {out}"
        );
        let matching_shown = matching_root.display().to_string();
        assert!(
            out.contains(&matching_shown),
            "success must name the fixture Location root {matching_shown}, got: {out}"
        );
        assert!(
            !out.contains(&other_root.display().to_string()),
            "must not report the non-matching network Location, got: {out}"
        );
        let lower = out.to_ascii_lowercase();
        assert!(
            !lower.contains("file manager opened") && !lower.contains("handler: opened"),
            "must not print the false handler-success line, got: {out}"
        );
        assert!(
            !lower.contains("password") && !lower.contains("passwd") && !out.contains('@'),
            "SMB success must stay secret-free, got: {out}"
        );
        assert!(
            opener.opened_urls().is_empty() && opener.mounted_invokes().is_empty(),
            "already-listed matching Location must not spawn, opened={:?} invokes={:?}",
            opener.opened_urls(),
            opener.mounted_invokes()
        );
    }

    #[test]
    fn run_smb_assist_open_reports_opener_failure() {
        use quickthorn_platform::opener::FakeOpener;
        let host = "nas.local";
        let share = "Public";
        let expected = plan_smb_mount(host, share).expect("shared plan");
        let dir = tempfile::tempdir().expect("tempdir");
        let fixture_path = dir.path().join("drives.json");
        std::fs::write(&fixture_path, b"[]").expect("empty drives fixture");
        let opener = Arc::new(FakeOpener::new());
        // The plan's mount target: the smb:// URL, or the UNC path on Windows.
        opener.fail_url_with(
            expected.invoke.last().expect("mount target"),
            "gvfs: host unreachable",
        );
        let err = run_smb_assist(
            host,
            share,
            true,
            Arc::clone(&opener) as Arc<dyn SystemOpener>,
            Some(&fixture_path),
        )
        .expect_err("opener failure must fail the process");
        let text = err.to_string();
        let lower = text.to_ascii_lowercase();
        assert!(
            lower.contains("gvfs") || lower.contains("unreachable") || lower.contains("failed"),
            "typed opener reason, got: {text}"
        );
        assert!(
            !lower.contains("file manager opened") && !lower.contains("handler: opened"),
            "must not print a success line on opener failure, got: {text}"
        );
        assert!(
            !lower.contains("password") && !lower.contains("passwd") && !text.contains('@'),
            "SMB failure must stay secret-free, got: {text}"
        );
        assert!(
            opener.opened_urls().is_empty(),
            "failed URL must not record a successful open"
        );
    }

    #[test]
    fn smb_assist_connections_connect_lists_network_location_without_password() {
        use quickthorn_platform::opener::FakeOpener;
        let nickname = "media";
        let host = "atheneum";
        let share = "multimedia";
        let dir = tempfile::tempdir().expect("tempdir");
        let store = dir.path().join("connections.toml");
        let fixture_path = dir.path().join("drives.json");
        let matching_root = dir.path().join("mnt").join(host).join(share);
        let other_root = dir.path().join("mnt").join("fileserver.lan").join("docs");
        std::fs::create_dir_all(&matching_root).expect("matching root");
        std::fs::create_dir_all(&other_root).expect("other root");
        let fixture = serde_json::json!([
            {
                "root": other_root,
                "label": "fileserver.lan",
                "kind": "network"
            },
            {
                "root": matching_root,
                "label": host,
                "kind": "network",
                "smb_identity": {
                    "host": host,
                    "share": share
                }
            }
        ]);
        std::fs::write(
            &fixture_path,
            serde_json::to_vec(&fixture).expect("serialize fixture"),
        )
        .expect("write drives fixture");
        run_connections(ConnectionsAction::Save {
            tls_mode: None,
            unencrypted: false,
            bearer: false,
            nickname: nickname.into(),
            kind: CliConnectionKind::Smb,
            host: host.into(),
            user: None,
            port: 22,
            remote_root: None,
            share: Some(share.into()),
            auto_reconnect: false,
            auth: CliSftpAuth::Password,
            key_file: None,
            store: Some(store.clone()),
        })
        .expect("save smb");
        let opener = Arc::new(FakeOpener::new());
        let out = run_connections_connect(
            nickname,
            Some(store),
            None,
            false,
            false,
            None,
            None,
            Some(&fixture_path),
            Some(Arc::clone(&opener) as Arc<dyn SystemOpener>),
        )
        .expect("smb connect");
        assert!(
            out.contains("kind=network"),
            "SMB connect must list the matching network Location, got: {out}"
        );
        let matching_shown = matching_root.display().to_string();
        assert!(
            out.contains(&matching_shown),
            "connect must leave the fixture Location listed ({matching_shown}), got: {out}"
        );
        assert!(
            !out.contains(&other_root.display().to_string()),
            "must not report the non-matching network Location, got: {out}"
        );
        let lower = out.to_ascii_lowercase();
        assert!(
            !lower.contains("password") && !lower.contains("passwd") && !out.contains('@'),
            "SMB connect must not require or print a password, got: {out}"
        );
        assert!(
            opener.opened_urls().is_empty() && opener.mounted_invokes().is_empty(),
            "already-listed matching Location must not spawn, opened={:?} invokes={:?}",
            opener.opened_urls(),
            opener.mounted_invokes()
        );
    }

    /// `format_listing_status` (the render function behind `query
    /// listing-status <pane>`) is the only place `EnumerationPhase` becomes
    /// text in `quickthorn-cli`. Group 1 added the `Stalled`/`Cancelled` arms
    /// mechanically, with no test. Stalled/Cancelled cannot be produced
    /// through the real CLI directive surface today — there is no
    /// listing-cancel directive (only `Command::CancelListing`, which the
    /// CLI's directive grammar never dispatches), and Stalled needs a real
    /// stall threshold (1s local / 5s network) to elapse, which a fast unit
    /// test should not wait on — so this calls the exact production
    /// formatter directly, the same way `quickthorn-tui`'s `search.rs` phase
    /// tests build `FindResult` fixtures rather than driving a live search.
    #[test]
    fn task_5_2_format_listing_status_renders_every_enumeration_phase() {
        fn window(phase: EnumerationPhase, error: Option<ApiError>) -> WindowResult {
            WindowResult {
                selection_context: None,
                quick_search: None,
                usage: None,
                svn: None,
                columns: None,
                view_mode: Default::default(),
                timeline: None,
                sections: None,
                thumbnails: None,
                git: None,
                initial_read_count: None,
                file_colors_recheck_at: None,
                source_id: 0,
                rows: Vec::new(),
                total: 0,
                generation: 0,
                cursor_index: None,
                complete: matches!(phase, EnumerationPhase::Complete | EnumerationPhase::Failed),
                enumeration_phase: phase,
                has_parent_entry: false,
                listing_error: error,
            }
        }

        let error_free_cases = [
            (EnumerationPhase::Streaming, "Streaming"),
            (EnumerationPhase::Slow, "Slow"),
            (EnumerationPhase::Complete, "Complete"),
            (EnumerationPhase::Stalled, "Stalled"),
            (EnumerationPhase::Cancelled, "Cancelled"),
        ];
        for (phase, expected_phase) in error_free_cases {
            let rendered = format_listing_status(&window(phase, None));
            assert_eq!(
                rendered,
                format!("enumeration_phase: {expected_phase}\nlisting_error: (none)\n"),
                "phase {phase:?} must render as {expected_phase:?} with no listing error"
            );
        }

        let failure = ApiError {
            kind: ApiErrorKind::Vfs,
            target: Some("/fixture".into()),
            reason: "listing denied".into(),
            action: Some("check access".into()),
        };
        let failed =
            format_listing_status(&window(EnumerationPhase::Failed, Some(failure.clone())));
        assert_eq!(
            failed,
            format!(
                "enumeration_phase: Failed\nlisting_error: {:?}\n",
                failure.kind
            )
        );

        // Spec (network-listing-budgets, frontend-api): Stalled and
        // Cancelled must each be distinguishable from Failed on the wire —
        // neither is an error, and neither carries a listing_error.
        let stalled = format_listing_status(&window(EnumerationPhase::Stalled, None));
        assert!(!stalled.contains("Failed"));
        assert!(stalled.contains("listing_error: (none)"));

        let cancelled = format_listing_status(&window(EnumerationPhase::Cancelled, None));
        assert!(!cancelled.contains("Failed"));
        assert!(cancelled.contains("listing_error: (none)"));
    }

    fn sample_row(name: &str, size: u64, is_parent: bool) -> quickthorn_api::Row {
        quickthorn_api::Row {
            name: name.to_owned(),
            size,
            is_dir: is_parent,
            is_symlink: false,
            is_hidden: false,
            mtime: None,
            selected: false,
            pending_cut: false,
            dir_size_computed: false,
            dir_size_pending: false,
            is_parent,
            match_line: None,
            match_column: None,
            entry_token: None,
            file_color: None,
            content_identity: None,
            entry_kind: None,
        }
    }

    /// Parent row and a stored content row share the name `..` and differ in
    /// size, so dropping by name would delete the content row and keeping
    /// every row would print the parent.
    #[test]
    fn format_window_filters_the_parent_flag_not_the_name() {
        let window = WindowResult {
            quick_search: None,
            selection_context: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: vec![
                sample_row("..", 0, true),
                sample_row("..", 7, false),
                sample_row("keep.txt", 3, false),
            ],
            total: 2,
            generation: 1,
            cursor_index: None,
            complete: true,
            enumeration_phase: EnumerationPhase::Complete,
            has_parent_entry: true,
            listing_error: None,
        };
        assert_eq!(format_window(&window), "..\nkeep.txt\n");
        assert_eq!(
            format_window_with_sizes(&window),
            "..\t0\tparent\n..\t7\nkeep.txt\t3\n"
        );
    }

    fn sample_observation(waiting: Option<quickthorn_api::ProviderRecoveryRef>) -> Observation {
        Observation {
            archive_test: None,
            transfer: None,
            job_speed_limit: None,
            global_speed_limit: None,
            effective_speed_limit: None,
            waiting_for_speed_limit: None,
            route: quickthorn_api::RouteSummary::Transfer {
                sources: quickthorn_api::SourceSummary {
                    count: 1,
                    representative: VPathRepr::from("/src/a.txt"),
                },
                destination: VPathRepr::from("/dst"),
            },
            phase: quickthorn_api::Phase::Transferring,
            unit: quickthorn_api::WorkUnit::Bytes,
            total: WorkTotal::Known(10),
            current_item: None,
            file_outcomes: quickthorn_api::FileOutcomes {
                succeeded: 0,
                skipped: 0,
                failed: 0,
                pending: 1,
                split_known: true,
            },
            timing: quickthorn_api::Timing {
                elapsed: ElapsedTime::KnownMs(10),
                rate_bytes_per_sec: None,
                rate_files_per_sec: None,
                eta_ms: None,
            },
            waiting,
            generation: 1,
        }
    }

    /// Task 3.5, `workspace-network-recovery`: `detail_line` names the exact
    /// provider attempt a job's execution is genuinely blocked on — and
    /// prints the same `(none)` honest-absence convention its other
    /// unrecorded fields already use when nothing is waiting.
    #[test]
    fn detail_line_reports_the_linked_waiting_attempt_or_none() {
        let idle = detail_line(&sample_observation(None));
        assert!(
            idle.contains("waiting_attempt=(none)"),
            "idle job must report no waiting attempt, got {idle:?}"
        );
        assert!(idle.contains("waiting_stage=(none)"));
        assert!(idle.contains("waiting_next_retry_ms=(none)"));

        let waiting = detail_line(&sample_observation(Some(
            quickthorn_api::ProviderRecoveryRef {
                attempt_id: 42,
                generation: 42,
                stage: quickthorn_api::ProviderRecoveryStage::Waiting,
                next_retry_in_ms: Some(250),
            },
        )));
        assert!(
            waiting.contains("waiting_attempt=42"),
            "must name the live attempt id, got {waiting:?}"
        );
        assert!(waiting.contains("waiting_stage=Waiting"));
        assert!(waiting.contains("waiting_next_retry_ms=250"));
    }

    /// Task 7.2 (`space-usage`): the space-usage bench scenario runs both a
    /// wide tree and a deep single branch on real local temp storage, verifies
    /// exact totals, and enforces the retained record limit.
    #[test]
    fn space_usage_bench_reports_wide_and_deep_trees_within_record_limit() {
        let report = crate::space_usage_bench::measure_with_sizes(12, 10)
            .expect("space-usage bench succeeds");
        assert_eq!(report.wide.dir_count, 12);
        assert_eq!(report.wide.peak_records, 13);
        assert!(report.wide.peak_records <= report.wide.record_limit);
        assert_eq!(report.wide.total_bytes, 12 * 64);
        assert!(report.wide.detail_retained);

        assert_eq!(report.deep.depth, 10);
        assert_eq!(report.deep.peak_records, 11);
        assert!(report.deep.peak_records <= report.deep.record_limit);
        assert_eq!(report.deep.total_bytes, 10 * 64);
        assert!(report.deep.detail_retained);
    }

    #[test]
    fn ops_matrix_bench_runs_copy_move_and_delete() {
        let report = crate::ops_matrix_bench::measure_with_sizes(3, 4, 5, None)
            .expect("ops-matrix bench succeeds");
        assert_eq!(report.copy_tree.items, 12);
        assert_eq!(report.delete_tree.items, 12);
        assert_eq!(report.move_same_volume.items, 5);
        assert!(report.copy_tree.items_per_second > 0.0);
        assert!(report.delete_tree.items_per_second > 0.0);
        assert!(report.move_same_volume.items_per_second > 0.0);
    }
}

#[cfg(test)]
mod find_ignore_cli_tests;
#[cfg(test)]
mod find_index_cli_tests;
#[cfg(test)]
mod undo_cli_tests;
