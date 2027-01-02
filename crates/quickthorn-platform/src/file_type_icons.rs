//! Themed file-type icons, resolved from a name-derived content type.
//!
//! ADR-0096 refused *per-file* native icon lookup because per-file storage work
//! on a large directory is exactly the cost Quickthorn exists to avoid. That refusal
//! stands. This port is possible because the expensive part and the useful part
//! are separable: **the type comes from the name, and the icon comes from the
//! type.** Ten thousand `.zip` files ask one question.
//!
//! Nothing here opens, stats, reads or readlinks the file being depicted, and
//! nothing is keyed by a path. A caller may hand over a whole path — only its
//! final component is read, as text.
//!
//! Production injects [`OsFileTypeIcons`]; tests inject [`FakeFileTypeIcons`].
//! Targets with no theme get [`UnsupportedFileTypeIcons`], which reports
//! unavailable with a reason and never claims an icon. Wrap whichever source in
//! [`FileTypeIconCache`] to get the per-type, byte-bounded caching the spec
//! requires.

use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

pub mod embedded;
#[cfg(any(target_os = "windows", test))]
mod registered;

#[cfg(any(target_os = "linux", test))]
mod freedesktop;

pub use crate::file_properties::Support;

/// Quickthorn's canonical content type for a directory, on every platform.
///
/// Directories are the one type that is never derived from a name — the
/// listing already knows — so the value is Quickthorn's, and each adapter maps it to
/// whatever its platform calls a folder.
pub const DIRECTORY_TYPE: &str = "inode/directory";

/// The content type for a name that carries no usable extension.
pub const UNKNOWN_TYPE: &str = "application/octet-stream";

/// Whether system type icons are what a new user of this platform expects.
///
/// Windows file managers all show the shell's icons. Other desktops vary too
/// much by theme, so they start with Quickthorn's own artwork.
pub const SYSTEM_ICONS_BY_DEFAULT: bool = cfg!(target_os = "windows");

/// Smallest icon Quickthorn will ask a theme for, in pixels.
pub const MIN_ICON_PX: u32 = 16;

/// Largest icon Quickthorn will ask a theme for, in pixels.
pub const MAX_ICON_PX: u32 = 256;

/// How many bytes of resolved icon data one cache may retain.
///
/// Measured, not guessed. Mimetype icons in the themes installed on the
/// development host weigh (median / p90 / largest single file):
///
/// | theme (form)            | median | p90     | largest |
/// |-------------------------|--------|---------|---------|
/// | Adwaita, scalable SVG   | 3.5 kB | 9.6 kB  | 16.2 kB |
/// | Papirus, 64 px SVG      | 1.7 kB | 4.3 kB  | 14.4 kB |
/// | Mint-Y, 128 px PNG      | 1.8 kB | 3.0 kB  | 6.3 kB  |
/// | Yaru, 256 px PNG        | 7.9 kB | 11.4 kB | 28.0 kB |
///
/// The visible window the desktop schedules over is 200 rows, so 200 is the
/// pathological ceiling on *distinct* types in one window. Two mebibytes holds
/// about 190 entries at the heaviest theme's p90, roughly 490 at Papirus's, and
/// still 74 even if every single entry were the largest icon measured
/// anywhere. So an ordinary session never evicts, and a session that browses
/// deliberately weird variety is capped rather than growing without limit.
pub const MAX_RETAINED_BYTES: usize = 2 * 1024 * 1024;

/// Why an icon could not be resolved.
///
/// "This type has no themed icon" is **not** in here — that is
/// [`IconAnswer::None`], an ordinary answer the caller turns into bundled
/// artwork without telling the user anything went wrong.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IconError {
    /// Quickthorn refused before asking the platform anything.
    #[error("{0}")]
    Refused(String),
    /// The platform has no usable icon theme, or could not be asked.
    #[error("themed icons are unavailable: {0}")]
    Unavailable(String),
}

/// What kind of listing entry an icon is wanted for.
///
/// Taken from the listing Quickthorn already has — never from a stat of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A regular file; its type is derived from its name.
    File,
    /// A directory; its type is [`DIRECTORY_TYPE`] on every platform.
    Directory,
}

/// A content type derived from a filename alone.
///
/// On Linux this is a real MIME type (`application/zip`). On Windows and macOS
/// the platform keys its own icon lookup on the extension, so the type is
/// `ext/<lowercased extension>`. Either way it is opaque to callers and stable
/// for a given name: it is a pure function of the name's final component.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentType(String);

impl ContentType {
    /// Wrap a platform-derived type string.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The type as the platform spelled it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// True for the one type Quickthorn names itself.
    pub fn is_directory(&self) -> bool {
        self.0 == DIRECTORY_TYPE
    }
}

impl std::fmt::Display for ContentType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A pixel size clamped into the range Quickthorn is willing to ask a theme for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IconSize(u32);

impl IconSize {
    /// Clamp any requested size into `[MIN_ICON_PX, MAX_ICON_PX]`.
    pub fn clamped(px: u32) -> Self {
        Self(px.clamp(MIN_ICON_PX, MAX_ICON_PX))
    }

    /// The clamped size in pixels.
    pub fn px(self) -> u32 {
        self.0
    }
}

/// How the delivered bytes are encoded.
///
/// The caller has to know: an SVG scales to any configured icon size, a raster
/// form does not, and raw pixels have to be drawn rather than decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconFormat {
    /// SVG source. Scales to any size without an upscale artefact.
    Svg,
    /// PNG file bytes.
    Png,
    /// Straight (non-premultiplied) RGBA, row-major, 8 bits per channel.
    Rgba8 {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
    },
}

/// One resolved icon, ready to cross into the presentation layer.
///
/// Bytes, not a path: the webview cannot read arbitrary filesystem paths, and
/// exposing the theme directory to it would widen the surface for no gain at
/// this cache size. [`Self::content_type`] is the key the caller delivers it
/// under, so each distinct type crosses once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemedIcon {
    /// The type this icon was resolved for.
    pub content_type: ContentType,
    /// The themed icon name the platform chose, for diagnostics and tests.
    pub icon_name: String,
    /// How [`Self::data`] is encoded.
    pub format: IconFormat,
    /// The icon itself.
    pub data: Vec<u8>,
}

impl ThemedIcon {
    /// Bytes this icon keeps alive while it is cached.
    pub fn retained_bytes(&self) -> usize {
        self.data.len() + self.icon_name.len() + self.content_type.as_str().len()
    }
}

/// An ordinary answer: an icon, or an explicit absence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconAnswer {
    /// The theme answered.
    Icon(Arc<ThemedIcon>),
    /// The theme has no icon for this type. The caller keeps its bundled
    /// artwork and says nothing to the user — this is not a failure.
    None,
}

/// The injectable themed-icon port.
pub trait FileTypeIconSource: Send + Sync {
    /// Whether themed icon resolution works on this running system, with a
    /// reason when it does not. A real runtime check, never a compile-time
    /// guess.
    fn support(&self) -> Support;

    /// Derive the content type from `name` alone.
    ///
    /// `name` may be a whole path; only its final component is read, as text.
    /// This performs **no** filesystem access — not open, stat, readlink, nor a
    /// per-file association query.
    fn content_type(&self, name: &str, kind: EntryKind) -> ContentType;

    /// Resolve one content type at one size.
    ///
    /// `Ok(IconAnswer::None)` means the theme has no icon for this type, which
    /// is ordinary. `Err` means the platform could not be asked at all.
    fn resolve(&self, content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError>;
}

/// The final component of a name, read as text. Never resolved on disk.
fn file_name_of(name: &str) -> &str {
    Path::new(name)
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or(name)
}

/// The lowercased extension of a *name*, by the same rule the panes use:
/// the last dot, ignoring a leading dot (so `.bashrc` has none) and a trailing
/// dot (so `trailing.` has none).
pub fn name_extension(name: &str) -> Option<String> {
    let base = file_name_of(name);
    let dot = base.rfind('.')?;
    if dot == 0 || dot + 1 == base.len() {
        return None;
    }
    Some(base[dot + 1..].to_lowercase())
}

/// The extension-keyed content type Windows and macOS both want, since both
/// platforms resolve icons from an extension rather than a MIME type.
fn extension_content_type(name: &str, kind: EntryKind) -> ContentType {
    match kind {
        EntryKind::Directory => ContentType::new(DIRECTORY_TYPE),
        EntryKind::File => match name_extension(name) {
            Some(extension) => ContentType::new(format!("ext/{extension}")),
            None => ContentType::new(UNKNOWN_TYPE),
        },
    }
}

const NO_THEME: &str = "this system has no icon theme Quickthorn can read";

/// The portable no-theme default: never a false icon.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedFileTypeIcons;

impl FileTypeIconSource for UnsupportedFileTypeIcons {
    fn support(&self) -> Support {
        Support::Unavailable(NO_THEME.into())
    }

    fn content_type(&self, name: &str, kind: EntryKind) -> ContentType {
        extension_content_type(name, kind)
    }

    fn resolve(
        &self,
        _content_type: &ContentType,
        _size: IconSize,
    ) -> Result<IconAnswer, IconError> {
        Err(IconError::Unavailable(NO_THEME.into()))
    }
}

/// Test double recording exactly which types reached the platform.
#[derive(Debug)]
pub struct FakeFileTypeIcons {
    support: Support,
    icons: HashMap<String, Option<(String, IconFormat, Vec<u8>)>>,
    resolved: Mutex<Vec<(ContentType, u32)>>,
}

impl FakeFileTypeIcons {
    /// A theme that is present. Types it was not told about answer
    /// [`IconAnswer::None`].
    pub fn available() -> Self {
        Self {
            support: Support::Available,
            icons: HashMap::new(),
            resolved: Mutex::new(Vec::new()),
        }
    }

    /// A system with no usable theme, for the given reason.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            support: Support::Unavailable(reason.into()),
            icons: HashMap::new(),
            resolved: Mutex::new(Vec::new()),
        }
    }

    /// Give one content type an icon.
    pub fn with_icon(
        mut self,
        content_type: &str,
        icon_name: &str,
        format: IconFormat,
        data: Vec<u8>,
    ) -> Self {
        self.icons.insert(
            content_type.to_string(),
            Some((icon_name.to_string(), format, data)),
        );
        self
    }

    /// Declare that one content type has no themed icon.
    pub fn without_icon(mut self, content_type: &str) -> Self {
        self.icons.insert(content_type.to_string(), None);
        self
    }

    /// Every (type, size) that actually reached the platform, in call order.
    pub fn resolved(&self) -> Vec<(ContentType, u32)> {
        match self.resolved.lock() {
            Ok(seen) => seen.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Forget what has been recorded so far, so fixture set-up does not count
    /// as calls under test.
    pub fn reset_recording(&self) {
        match self.resolved.lock() {
            Ok(mut seen) => seen.clear(),
            Err(poisoned) => poisoned.into_inner().clear(),
        }
    }
}

impl FileTypeIconSource for FakeFileTypeIcons {
    fn support(&self) -> Support {
        self.support.clone()
    }

    fn content_type(&self, name: &str, kind: EntryKind) -> ContentType {
        match kind {
            EntryKind::Directory => ContentType::new(DIRECTORY_TYPE),
            EntryKind::File => match name_extension(name) {
                Some(extension) => ContentType::new(format!("test/{extension}")),
                None => ContentType::new(UNKNOWN_TYPE),
            },
        }
    }

    fn resolve(&self, content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError> {
        if let Support::Unavailable(reason) = &self.support {
            return Err(IconError::Unavailable(reason.clone()));
        }
        let record = (content_type.clone(), size.px());
        match self.resolved.lock() {
            Ok(mut seen) => seen.push(record),
            Err(poisoned) => poisoned.into_inner().push(record),
        }
        match self.icons.get(content_type.as_str()) {
            Some(Some((icon_name, format, data))) => Ok(IconAnswer::Icon(Arc::new(ThemedIcon {
                content_type: content_type.clone(),
                icon_name: icon_name.clone(),
                format: *format,
                data: data.clone(),
            }))),
            _ => Ok(IconAnswer::None),
        }
    }
}

/// The cache key. A content type and a size — deliberately **not** a path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct IconKey {
    content_type: ContentType,
    size: IconSize,
}

struct CacheEntry {
    answer: IconAnswer,
    bytes: usize,
}

#[derive(Default)]
struct CacheState {
    entries: HashMap<IconKey, CacheEntry>,
    /// Least recently used at the front.
    order: VecDeque<IconKey>,
    bytes: usize,
}

/// Per-type icon cache with a retained-byte bound and eviction.
///
/// Wraps any [`FileTypeIconSource`]. Every file of a type shares one
/// resolution and one entry, so the work a visible window costs is bounded by
/// its *variety*, not its row count.
pub struct FileTypeIconCache {
    source: Arc<dyn FileTypeIconSource>,
    max_bytes: usize,
    state: Mutex<CacheState>,
}

impl FileTypeIconCache {
    /// Cache in front of `source`, bounded at [`MAX_RETAINED_BYTES`].
    pub fn new(source: Arc<dyn FileTypeIconSource>) -> Self {
        Self::with_max_bytes(source, MAX_RETAINED_BYTES)
    }

    /// Cache with an explicit byte bound.
    pub fn with_max_bytes(source: Arc<dyn FileTypeIconSource>, max_bytes: usize) -> Self {
        Self {
            source,
            max_bytes,
            state: Mutex::new(CacheState::default()),
        }
    }

    /// Whether the underlying platform can answer at all.
    pub fn support(&self) -> Support {
        self.source.support()
    }

    /// The icon for one listing entry, by name and kind. No filesystem access.
    pub fn icon_for(
        &self,
        name: &str,
        kind: EntryKind,
        size: IconSize,
    ) -> Result<IconAnswer, IconError> {
        let content_type = self.source.content_type(name, kind);
        self.icon_for_type(&content_type, size)
    }

    /// The icon for a content type already derived.
    pub fn icon_for_type(
        &self,
        content_type: &ContentType,
        size: IconSize,
    ) -> Result<IconAnswer, IconError> {
        let key = IconKey {
            content_type: content_type.clone(),
            size,
        };
        if let Some(hit) = self.take_hit(&key) {
            return Ok(hit);
        }
        // Resolution is deliberately outside the lock: it reads theme files,
        // and a slow theme must not block every other pane's cache hit. Two
        // threads racing the same new type resolve it twice and agree — which
        // costs one extra lookup, not a wrong answer.
        let answer = self.source.resolve(content_type, size)?;
        self.store(key, answer.clone());
        Ok(answer)
    }

    /// Bytes of icon data (plus their keys) retained right now.
    pub fn retained_bytes(&self) -> usize {
        self.locked(|state| state.bytes)
    }

    /// How many types are cached right now.
    pub fn len(&self) -> usize {
        self.locked(|state| state.entries.len())
    }

    /// True when nothing is cached.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn locked<T>(&self, read: impl FnOnce(&CacheState) -> T) -> T {
        match self.state.lock() {
            Ok(state) => read(&state),
            Err(poisoned) => read(&poisoned.into_inner()),
        }
    }

    fn with_state<T>(&self, write: impl FnOnce(&mut CacheState) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => write(&mut state),
            Err(poisoned) => write(&mut poisoned.into_inner()),
        }
    }

    fn take_hit(&self, key: &IconKey) -> Option<IconAnswer> {
        self.with_state(|state| {
            let answer = state.entries.get(key)?.answer.clone();
            if let Some(at) = state.order.iter().position(|seen| seen == key) {
                state.order.remove(at);
            }
            state.order.push_back(key.clone());
            Some(answer)
        })
    }

    fn store(&self, key: IconKey, answer: IconAnswer) {
        let bytes = entry_bytes(&key, &answer);
        self.with_state(|state| {
            if let Some(previous) = state.entries.remove(&key) {
                state.bytes = state.bytes.saturating_sub(previous.bytes);
                if let Some(at) = state.order.iter().position(|seen| seen == &key) {
                    state.order.remove(at);
                }
            }
            // An entry larger than the whole budget is answered but not kept,
            // so one outsized icon cannot empty the cache on every lookup.
            if bytes > self.max_bytes {
                return;
            }
            state
                .entries
                .insert(key.clone(), CacheEntry { answer, bytes });
            state.order.push_back(key);
            state.bytes += bytes;
            while state.bytes > self.max_bytes {
                let Some(oldest) = state.order.pop_front() else {
                    break;
                };
                if let Some(evicted) = state.entries.remove(&oldest) {
                    state.bytes = state.bytes.saturating_sub(evicted.bytes);
                }
            }
        });
    }
}

impl std::fmt::Debug for FileTypeIconCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileTypeIconCache")
            .field("max_bytes", &self.max_bytes)
            .field("retained_bytes", &self.retained_bytes())
            .field("len", &self.len())
            .finish()
    }
}

/// What one cache entry keeps alive: the icon plus the key that names it, so
/// even a run of "no themed icon" answers is bounded by the same budget.
fn entry_bytes(key: &IconKey, answer: &IconAnswer) -> usize {
    key.content_type.as_str().len()
        + match answer {
            IconAnswer::Icon(icon) => icon.retained_bytes(),
            IconAnswer::None => 0,
        }
}

// ---- bounded, off-thread native work ---------------------------------------

/// How long one native icon resolution may take.
///
/// The work is reading a handful of directory entries and one small file, or a
/// single shell call. Three seconds is generous for that; exceeding it means
/// something outside Quickthorn is wrong — a hung network mount inside
/// `XDG_DATA_DIRS`, or a shell extension stalling `SHGetFileInfo` — and the
/// caller gets bundled artwork instead of a frozen pane.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(3);

/// Run synchronous native work on a worker thread and wait at most `timeout`.
///
/// The calling thread is always released at the deadline, so a wedged shell or
/// filesystem cannot wedge Quickthorn. Accepted consequence, stated rather than left
/// to be discovered: the worker is **not** cancelled at the deadline. Neither
/// `SHGetFileInfo` nor a blocked `read` takes a timeout, and tearing a thread
/// down mid-call into a native routine would be worse than leaking it. The
/// count is bounded by the number of distinct types a session ever sees.
fn bounded_native_call<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, IconError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    match rx.recv_timeout(timeout) {
        Ok(value) => Ok(value),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(IconError::Unavailable(format!(
            "the icon theme did not answer within {timeout:.0?}"
        ))),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(IconError::Unavailable(
            "the icon lookup ended without an answer".into(),
        )),
    }
}

/// The real themed-icon route for this build target.
///
/// Linux reads the running desktop's icon theme off the XDG icon search path;
/// Windows asks the shell through `SHGetFileInfo` under
/// `SHGFI_USEFILEATTRIBUTES`; macOS asks `NSWorkspace` for the icon of a file
/// *type*. None of the three is given a path to the file being depicted.
///
/// Only the Linux route has been verified against a real icon theme. The
/// Windows and macOS routes have unit tests and cross-compilation only — they
/// are not claimed to be at parity.
#[derive(Debug, Default)]
pub struct OsFileTypeIcons {
    /// Built on first use and then reused: loading it reads one `index.theme`
    /// per theme in the inheritance chain, which is worth doing once. Wrapped
    /// in an `Arc` so the cell can be cloned into the worker thread that does
    /// the loading — the load itself must run inside [`RESOLVE_TIMEOUT`],
    /// which means it cannot happen on `&self`'s calling thread before that
    /// worker is even spawned.
    #[cfg(target_os = "linux")]
    theme: Arc<std::sync::OnceLock<Arc<freedesktop::IconThemeIndex>>>,
    /// Explicit search path and theme name, for tests and for any future
    /// setting. `None` means "ask the running desktop".
    #[cfg(target_os = "linux")]
    explicit: Option<(Vec<std::path::PathBuf>, String)>,
}

#[cfg(target_os = "linux")]
impl OsFileTypeIcons {
    /// A source pinned to an explicit icon search path and theme name.
    pub fn with_search_path(roots: Vec<std::path::PathBuf>, theme: &str) -> Self {
        Self {
            theme: Arc::new(std::sync::OnceLock::new()),
            explicit: Some((roots, theme.to_string())),
        }
    }

    /// An owned, `'static` closure that loads (or reuses) the index — safe to
    /// move into a worker thread and run inside [`bounded_native_call`],
    /// rather than run eagerly on the caller. Reading it is cheap once
    /// loaded: `get_or_init` just clones the cached `Arc`.
    fn index_loader(&self) -> impl FnOnce() -> Arc<freedesktop::IconThemeIndex> + Send + 'static {
        let cell = Arc::clone(&self.theme);
        let explicit = self.explicit.clone();
        move || {
            Arc::clone(cell.get_or_init(|| {
                let (roots, theme) = match &explicit {
                    Some((roots, theme)) => (roots.clone(), theme.clone()),
                    None => (freedesktop::search_roots(), current_theme_name()),
                };
                Arc::new(freedesktop::IconThemeIndex::load(&roots, &theme))
            }))
        }
    }
}

impl FileTypeIconSource for OsFileTypeIcons {
    fn support(&self) -> Support {
        #[cfg(target_os = "linux")]
        {
            linux_support(self.index_loader())
        }
        #[cfg(target_os = "windows")]
        {
            windows_support()
        }
        #[cfg(target_os = "macos")]
        {
            macos_support()
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            UnsupportedFileTypeIcons.support()
        }
    }

    fn content_type(&self, name: &str, kind: EntryKind) -> ContentType {
        #[cfg(target_os = "linux")]
        {
            linux_content_type(name, kind)
        }
        #[cfg(not(target_os = "linux"))]
        {
            extension_content_type(name, kind)
        }
    }

    fn resolve(&self, content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError> {
        #[cfg(target_os = "linux")]
        {
            linux_resolve(self.index_loader(), content_type, size)
        }
        #[cfg(target_os = "windows")]
        {
            windows_resolve(content_type, size)
        }
        #[cfg(target_os = "macos")]
        {
            macos_resolve(content_type, size)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            UnsupportedFileTypeIcons.resolve(content_type, size)
        }
    }
}

// ---- Linux: the name-only content-type guess -------------------------------

/// `g_content_type_guess(name, NULL, 0, NULL)` — the filename and nothing else.
///
/// The NULL data pointer is the whole point and is why this calls the C entry
/// directly: handing the safe binding an empty slice is *not* the same call —
/// for an empty slice it passes a non-NULL, zero-length pointer, and GLib
/// sniffs that as `application/x-zerosize`, not "no data". Measured on this
/// host: with a non-NULL zero-length buffer, `photo.png` comes back
/// `application/x-zerosize` instead of the sniffed `image/png`, so the blast
/// radius is wider than extensionless names — any name whose real type is
/// normally decided by sniffing loses that answer too.
#[cfg(target_os = "linux")]
fn linux_content_type(name: &str, kind: EntryKind) -> ContentType {
    use glib::translate::FromGlibPtrFull;

    if kind == EntryKind::Directory {
        return ContentType::new(DIRECTORY_TYPE);
    }
    let Ok(base) = std::ffi::CString::new(file_name_of(name)) else {
        return ContentType::new(UNKNOWN_TYPE);
    };
    let guessed = unsafe {
        let raw = gio::ffi::g_content_type_guess(
            base.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
        );
        if raw.is_null() {
            None
        } else {
            Some(glib::GString::from_glib_full(raw))
        }
    };
    match guessed {
        Some(guessed) if !guessed.is_empty() => ContentType::new(guessed.as_str()),
        _ => ContentType::new(UNKNOWN_TYPE),
    }
}

/// A real availability check: the loaded theme is asked for the one icon every
/// desktop provides. A theme that cannot answer that is not usable, and saying
/// so is how rows keep their bundled artwork without an error.
///
/// `load_index` runs inside [`bounded_native_call`], not before it: loading
/// reads one `index.theme` per theme in the inheritance chain, off the XDG
/// icon search path, and a hung `XDG_DATA_DIRS` must not be able to wedge the
/// caller any more than a hung icon read can.
#[cfg(target_os = "linux")]
fn linux_support(
    load_index: impl FnOnce() -> Arc<freedesktop::IconThemeIndex> + Send + 'static,
) -> Support {
    let outcome = bounded_native_call(RESOLVE_TIMEOUT, move || -> Result<(), String> {
        let index = load_index();
        if index.is_empty() {
            return Err(format!(
                "no icon theme was found on the XDG icon search path for {:?}",
                index.theme_name()
            ));
        }
        let sentinel = [
            "folder".to_string(),
            "inode-directory".to_string(),
            "text-x-generic".to_string(),
        ];
        if index.read(&sentinel, MIN_ICON_PX).is_some() {
            Ok(())
        } else {
            Err(format!(
                "the {} icon theme has no icons Quickthorn can read",
                index.theme_name()
            ))
        }
    });
    match outcome {
        Ok(Ok(())) => Support::Available,
        Ok(Err(reason)) => Support::Unavailable(reason),
        Err(error) => Support::Unavailable(error.to_string()),
    }
}

/// The themed names GIO offers for a content type, best first.
///
/// `g_content_type_get_icon` returns a `GThemedIcon` whose name list already
/// ends in the generic fallbacks (`package-x-generic`, `text-x-generic`, …), so
/// a type the theme does not draw specifically still lands on family artwork.
#[cfg(target_os = "linux")]
fn linux_icon_names(content_type: &ContentType) -> Vec<String> {
    use glib::prelude::Cast;

    let icon = gio::functions::content_type_get_icon(content_type.as_str());
    let mut names: Vec<String> = match icon.downcast::<gio::ThemedIcon>() {
        Ok(themed) => themed
            .names()
            .iter()
            .map(|name| name.to_string())
            .filter(|name| !name.is_empty())
            .collect(),
        Err(_) => Vec::new(),
    };
    if content_type.is_directory() && !names.iter().any(|name| name == "folder") {
        names.push("folder".to_string());
    }
    if names.is_empty() {
        names.push("text-x-generic".to_string());
    }
    names
}

/// `load_index` runs inside [`bounded_native_call`] alongside the read, for
/// the same reason as [`linux_support`]: loading the index is directory and
/// file I/O, not free, and must not run on the calling thread before the
/// timeout has even started.
#[cfg(target_os = "linux")]
fn linux_resolve(
    load_index: impl FnOnce() -> Arc<freedesktop::IconThemeIndex> + Send + 'static,
    content_type: &ContentType,
    size: IconSize,
) -> Result<IconAnswer, IconError> {
    let names = linux_icon_names(content_type);
    let owned_type = content_type.clone();
    let px = size.px();
    bounded_native_call(RESOLVE_TIMEOUT, move || -> Result<IconAnswer, IconError> {
        let index = load_index();
        if index.is_empty() {
            return Err(IconError::Unavailable(format!(
                "no icon theme was found on the XDG icon search path for {:?}",
                index.theme_name()
            )));
        }
        Ok(match index.read(&names, px) {
            // A type the theme cannot draw is an ordinary absence, never an error.
            None => IconAnswer::None,
            Some(hit) => IconAnswer::Icon(Arc::new(ThemedIcon {
                content_type: owned_type,
                icon_name: hit.icon_name,
                format: hit.format,
                data: hit.data,
            })),
        })
    })?
}

/// The icon theme the running desktop is configured to use.
///
/// GSettings first, because that is what the desktop's own settings daemon
/// publishes and therefore what the user actually sees; then GTK's
/// `settings.ini` for desktops that do not use GSettings; then `hicolor`, which
/// the specification guarantees.
#[cfg(target_os = "linux")]
fn current_theme_name() -> String {
    theme_from_gsettings()
        .or_else(theme_from_gtk_settings)
        .unwrap_or_else(|| freedesktop::HICOLOR.to_string())
}

/// Interface schemas to try, most likely first for the running desktop.
///
/// Order matters: a machine can have several desktops' schemas installed while
/// only one of them is running, and a stale value from a desktop that is not in
/// use would pick the wrong theme.
#[cfg(target_os = "linux")]
fn interface_schemas() -> Vec<&'static str> {
    const CINNAMON: &str = "org.cinnamon.desktop.interface";
    const MATE: &str = "org.mate.interface";
    const GNOME: &str = "org.gnome.desktop.interface";
    let running = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut order: Vec<&'static str> = Vec::new();
    if running.contains("cinnamon") {
        order.push(CINNAMON);
    }
    if running.contains("mate") {
        order.push(MATE);
    }
    for schema in [GNOME, CINNAMON, MATE] {
        if !order.contains(&schema) {
            order.push(schema);
        }
    }
    order
}

/// Read `icon-theme` from the first installed interface schema that has it.
///
/// The schema is looked up in the compiled schema source first: constructing a
/// `GSettings` for a schema that is not installed aborts the process, so it is
/// never constructed speculatively.
#[cfg(target_os = "linux")]
fn theme_from_gsettings() -> Option<String> {
    const KEY: &str = "icon-theme";
    let source = gio::SettingsSchemaSource::default()?;
    for id in interface_schemas() {
        let Some(schema) = source.lookup(id, true) else {
            continue;
        };
        if !schema.has_key(KEY) {
            continue;
        }
        let value = gio::prelude::SettingsExt::string(&gio::Settings::new(id), KEY).to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

/// `gtk-icon-theme-name` from GTK's own settings file, for desktops with no
/// GSettings interface schema.
#[cfg(target_os = "linux")]
fn theme_from_gtk_settings() -> Option<String> {
    const KEY: &str = "gtk-icon-theme-name";
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        candidates.push(std::path::PathBuf::from(config).join("gtk-3.0/settings.ini"));
    } else if let Some(home) = std::env::var_os("HOME") {
        candidates.push(std::path::PathBuf::from(home).join(".config/gtk-3.0/settings.ini"));
    }
    candidates.push(std::path::PathBuf::from("/etc/gtk-3.0/settings.ini"));

    for candidate in candidates {
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim() == KEY {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

// ---- Windows: SHGetFileInfo under SHGFI_USEFILEATTRIBUTES ------------------

/// The `SHGetFileInfo` bits Quickthorn uses.
///
/// Spelled out here rather than imported so the name-only rule can be unit
/// tested on any host. On Windows the values are checked against the `windows`
/// crate at compile time, so a drift cannot go unnoticed.
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows_bits {
    /// Answer from the name and the attributes passed in — do not touch the
    /// path. This is the flag that makes the Windows adapter legal here.
    pub(crate) const SHGFI_USEFILEATTRIBUTES: u32 = 0x0000_0010;
    /// Return an icon handle.
    pub(crate) const SHGFI_ICON: u32 = 0x0000_0100;
    /// Ask for the large icon (the default, spelled out for readability).
    pub(crate) const SHGFI_LARGEICON: u32 = 0x0000_0000;
    /// Ask for the small icon.
    pub(crate) const SHGFI_SMALLICON: u32 = 0x0000_0001;
    /// Ask for the system image-list index (used to detect `SIID_DOCNOASSOC`).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) const SHGFI_SYSICONINDEX: u32 = 0x0000_4000;
    /// A plain file.
    pub(crate) const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    /// A directory.
    pub(crate) const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
}

#[cfg(target_os = "windows")]
const _: () = {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::UI::Shell::{
        SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    };
    assert!(windows_bits::SHGFI_USEFILEATTRIBUTES == SHGFI_USEFILEATTRIBUTES.0);
    assert!(windows_bits::SHGFI_ICON == SHGFI_ICON.0);
    assert!(windows_bits::SHGFI_LARGEICON == SHGFI_LARGEICON.0);
    assert!(windows_bits::SHGFI_SMALLICON == SHGFI_SMALLICON.0);
    assert!(windows_bits::SHGFI_SYSICONINDEX == SHGFI_SYSICONINDEX.0);
    assert!(windows_bits::FILE_ATTRIBUTE_NORMAL == FILE_ATTRIBUTE_NORMAL.0);
    assert!(windows_bits::FILE_ATTRIBUTE_DIRECTORY == FILE_ATTRIBUTE_DIRECTORY.0);
};

/// The bare name and file attributes to hand the shell for a content type.
///
/// The name is a placeholder, never a real path: under
/// `SHGFI_USEFILEATTRIBUTES` the shell reads it as text to find the extension
/// and never goes near the filesystem.
#[cfg(any(target_os = "windows", test))]
fn windows_probe(content_type: &ContentType) -> (String, u32) {
    if content_type.is_directory() {
        return (
            "quickthorn-folder".to_string(),
            windows_bits::FILE_ATTRIBUTE_DIRECTORY,
        );
    }
    match content_type.as_str().strip_prefix("ext/") {
        Some(extension) if !extension.is_empty() => (
            format!("quickthorn.{extension}"),
            windows_bits::FILE_ATTRIBUTE_NORMAL,
        ),
        _ => (
            "quickthorn-file".to_string(),
            windows_bits::FILE_ATTRIBUTE_NORMAL,
        ),
    }
}

/// Decide whether a Windows shell per-type lookup returned only the generic
/// unassociated-document placeholder (`SIID_DOCNOASSOC`) and should fall back
/// to Quickthorn's bundled artwork. Directories are never filtered out.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_is_generic_noassoc(
    content_type: &ContentType,
    icon_index: i32,
    stock_noassoc_index: Option<i32>,
) -> bool {
    !content_type.is_directory() && stock_noassoc_index == Some(icon_index)
}

#[cfg(target_os = "windows")]
pub(crate) struct ComApartmentGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl ComApartmentGuard {
    pub(crate) fn enter() -> Self {
        use windows::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
static WINDOWS_NOASSOC_INDEX: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();

/// The blank page's index, for callers that do not hold
/// [`WINDOWS_SHELL_ICON_LOCK`]. The first call also initializes the shell's
/// image list, after which lookups may overlap.
#[cfg(target_os = "windows")]
pub(crate) fn windows_noassoc_icon_index() -> Option<i32> {
    if let Some(index) = WINDOWS_NOASSOC_INDEX.get() {
        return *index;
    }
    let _shell_guard = WINDOWS_SHELL_ICON_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    windows_noassoc_icon_index_locked()
}

#[cfg(target_os = "windows")]
fn windows_noassoc_icon_index_locked() -> Option<i32> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHGetStockIconInfo, SHFILEINFOW, SHGFI_FLAGS, SHGFI_SYSICONINDEX,
        SHGFI_USEFILEATTRIBUTES, SHGSI_SYSICONINDEX, SHSTOCKICONINFO, SIID_DOCNOASSOC,
    };

    *WINDOWS_NOASSOC_INDEX.get_or_init(|| {
        let mut stock = SHSTOCKICONINFO {
            cbSize: u32::try_from(std::mem::size_of::<SHSTOCKICONINFO>()).unwrap_or(0),
            ..Default::default()
        };
        if unsafe { SHGetStockIconInfo(SIID_DOCNOASSOC, SHGSI_SYSICONINDEX, &mut stock) }.is_ok() {
            return Some(stock.iSysImageIndex);
        }
        let mut sentinel: Vec<u16> =
            std::ffi::OsStr::new("quickthorn.__quickthorn_noassoc_sentinel__")
                .encode_wide()
                .collect();
        sentinel.push(0);
        let mut info = SHFILEINFOW::default();
        let asked = unsafe {
            SHGetFileInfoW(
                windows_core::PCWSTR(sentinel.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(windows_bits::FILE_ATTRIBUTE_NORMAL),
                Some(&mut info),
                u32::try_from(std::mem::size_of::<SHFILEINFOW>()).unwrap_or(0),
                SHGFI_FLAGS(SHGFI_USEFILEATTRIBUTES.0 | SHGFI_SYSICONINDEX.0),
            )
        };
        if asked != 0 {
            Some(info.iIcon)
        } else {
            None
        }
    })
}

/// Which of the shell's two icon sizes to ask for.
///
/// The small one is drawn for list rows, so it is used whenever it is large
/// enough. Shrinking the large one instead loses its detail.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_size_flag(size: IconSize, small_px: u32) -> u32 {
    if size.px() <= small_px {
        windows_bits::SHGFI_SMALLICON
    } else {
        windows_bits::SHGFI_LARGEICON
    }
}

/// Pixel size of the shell's small icon at the system's display scale.
#[cfg(target_os = "windows")]
pub(crate) fn windows_small_icon_px() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: no pointers; an unknown metric answers 0.
    u32::try_from(unsafe { GetSystemMetrics(SM_CXSMICON) })
        .unwrap_or(0)
        .max(MIN_ICON_PX)
}

/// Flags for one lookup by type.
#[cfg(any(target_os = "windows", test))]
fn windows_icon_flags(size: IconSize, small_px: u32) -> u32 {
    windows_bits::SHGFI_USEFILEATTRIBUTES
        | windows_bits::SHGFI_ICON
        | windows_size_flag(size, small_px)
}

/// GDI hands back BGRA; a canvas wants RGBA.
#[cfg(any(target_os = "windows", test))]
fn bgra_to_rgba(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

#[cfg(any(target_os = "windows", test))]
fn validate_mask_dims(
    width: u32,
    height: u32,
    mask_stride: usize,
    planes: usize,
    mask_len: usize,
) -> Option<(usize, usize, usize)> {
    let valid_edge = (1..=MAX_ICON_PX).contains(&width) && (1..=MAX_ICON_PX).contains(&height);
    if !valid_edge {
        return None;
    }
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let plane_bytes = (mask_stride >= w.div_ceil(8))
        .then(|| h.checked_mul(mask_stride))
        .flatten()?;
    let total = plane_bytes.checked_mul(planes)?;
    (mask_len >= total).then_some((w, h, plane_bytes))
}

#[cfg(any(target_os = "windows", test))]
fn mask_bit_set(row: &[u8], x: usize) -> bool {
    (row[x / 8] & (0x80u8 >> (x & 7))) != 0
}

/// Apply a 1-bit top-down Win32 AND mask to RGBA pixels when `hbmColor` carries
/// no real alpha channel (all alpha bytes are zero).
///
/// DIB 1-bit scanlines are padded to 4-byte boundaries (`mask_stride`) and
/// packed MSB-first (`0x80 >> (x & 7)`). A mask bit of `0` marks an opaque
/// foreground pixel; `1` marks a transparent background pixel.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn composite_icon_mask(
    rgba: &mut [u8],
    mask_bits: &[u8],
    width: u32,
    height: u32,
    mask_stride: usize,
) {
    let Some((w, h, _)) = validate_mask_dims(width, height, mask_stride, 1, mask_bits.len()) else {
        return;
    };
    let expected_rgba = w.saturating_mul(h).saturating_mul(4);
    if rgba.len() != expected_rgba || rgba.as_chunks::<4>().0.iter().any(|px| px[3] != 0) {
        return;
    }
    for (y, row_rgba) in rgba.chunks_exact_mut(w * 4).enumerate() {
        let row_mask = &mask_bits[y * mask_stride..];
        for (x, pixel) in row_rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel[3] = if mask_bit_set(row_mask, x) { 0 } else { 255 };
        }
    }
}

/// Decode a monochrome Win32 icon (`hbmColor == NULL`) whose top-down 1-bit
/// `hbmMask` holds `height` rows of AND mask followed by `height` rows of XOR
/// mask into RGBA pixels.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_monochrome_icon_mask(
    mask_bits: &[u8],
    width: u32,
    height: u32,
    mask_stride: usize,
) -> Option<Vec<u8>> {
    let (w, h, plane_bytes) = validate_mask_dims(width, height, mask_stride, 2, mask_bits.len())?;
    let mut out = vec![0u8; w.checked_mul(h)?.checked_mul(4)?];
    let (and_plane, xor_plane) = mask_bits[..plane_bytes * 2].split_at(plane_bytes);
    for (y, dst_row) in out.chunks_exact_mut(w * 4).enumerate() {
        let and_row = &and_plane[y * mask_stride..];
        let xor_row = &xor_plane[y * mask_stride..];
        for (x, pixel) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let rgba = match (mask_bit_set(and_row, x), mask_bit_set(xor_row, x)) {
                (true, false) => [0, 0, 0, 0],
                (false, false) => [0, 0, 0, 255],
                (_, true) => [255, 255, 255, 255],
            };
            pixel.copy_from_slice(&rgba);
        }
    }
    Some(out)
}

#[cfg(target_os = "windows")]
pub(crate) fn hicon_to_rgba(
    hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, RGBQUAD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    #[repr(C)]
    struct MonoBitmapInfo {
        header: BITMAPINFOHEADER,
        colors: [RGBQUAD; 2],
    }

    struct BitmapGuard(HBITMAP);
    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteObject(self.0.into());
                }
            }
        }
    }

    struct ScreenDcGuard(HDC);
    impl Drop for ScreenDcGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    ReleaseDC(None, self.0);
                }
            }
        }
    }

    let mut icon_info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &mut icon_info) }.is_err() {
        return None;
    }
    let color_guard = BitmapGuard(icon_info.hbmColor);
    let mask_guard = BitmapGuard(icon_info.hbmMask);

    let read_1bit_mask =
        |dc: HDC, mask_bmp: HBITMAP, w: u32, rows: u32| -> Option<(Vec<u8>, usize)> {
            if mask_bmp.is_invalid() || w == 0 || rows == 0 {
                return None;
            }
            let stride = usize::try_from(w.div_ceil(32)).ok()?.checked_mul(4)?;
            let len = stride.checked_mul(usize::try_from(rows).ok()?)?;
            let mut buf = vec![0u8; len];
            let bi_width = i32::try_from(w).ok()?;
            let bi_height = i32::try_from(rows).ok()?.checked_neg()?;
            let mut info = MonoBitmapInfo {
                header: BITMAPINFOHEADER {
                    biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).ok()?,
                    biWidth: bi_width,
                    biHeight: bi_height,
                    biPlanes: 1,
                    biBitCount: 1,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                colors: [
                    RGBQUAD::default(),
                    RGBQUAD {
                        rgbBlue: 255,
                        rgbGreen: 255,
                        rgbRed: 255,
                        rgbReserved: 0,
                    },
                ],
            };
            let copied = unsafe {
                GetDIBits(
                    dc,
                    mask_bmp,
                    0,
                    rows,
                    Some(buf.as_mut_ptr().cast()),
                    std::ptr::addr_of_mut!(info).cast(),
                    DIB_RGB_COLORS,
                )
            };
            if copied == 0 {
                return None;
            }
            Some((buf, stride))
        };

    let dc = ScreenDcGuard(unsafe { GetDC(None) });

    if !color_guard.0.is_invalid() {
        let mut bitmap = BITMAP::default();
        let described = unsafe {
            GetObjectW(
                color_guard.0.into(),
                i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0),
                Some(std::ptr::addr_of_mut!(bitmap).cast()),
            )
        };
        if described == 0 {
            return None;
        }
        let width = u32::try_from(bitmap.bmWidth).ok()?;
        let height = u32::try_from(bitmap.bmHeight).ok()?;
        if width == 0 || height == 0 || width > MAX_ICON_PX || height > MAX_ICON_PX {
            return None;
        }
        let byte_count = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).ok()?,
                biWidth: bitmap.bmWidth,
                biHeight: -bitmap.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; byte_count];
        let copied = unsafe {
            GetDIBits(
                dc.0,
                color_guard.0,
                0,
                height,
                Some(data.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            )
        };
        if copied == 0 {
            return None;
        }
        bgra_to_rgba(&mut data);
        if data.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
            let (mask_bits, stride) = read_1bit_mask(dc.0, mask_guard.0, width, height)?;
            composite_icon_mask(&mut data, &mask_bits, width, height, stride);
            if data.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
                return None;
            }
        }
        return Some((width, height, data));
    }

    if !mask_guard.0.is_invalid() {
        let mut bitmap = BITMAP::default();
        let described = unsafe {
            GetObjectW(
                mask_guard.0.into(),
                i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0),
                Some(std::ptr::addr_of_mut!(bitmap).cast()),
            )
        };
        if described == 0 {
            return None;
        }
        let width = u32::try_from(bitmap.bmWidth).ok()?;
        let full_height = u32::try_from(bitmap.bmHeight).ok()?;
        if full_height < 2 || full_height % 2 != 0 {
            return None;
        }
        let height = full_height / 2;
        if width == 0 || height == 0 || width > MAX_ICON_PX || height > MAX_ICON_PX {
            return None;
        }
        let (mask_bits, stride) = read_1bit_mask(dc.0, mask_guard.0, width, full_height)?;
        let data = decode_monochrome_icon_mask(&mask_bits, width, height, stride)?;
        return Some((width, height, data));
    }

    None
}

/// Without a running shell there is no icon cache to ask.
#[cfg(target_os = "windows")]
fn windows_support() -> Support {
    match bounded_native_call(RESOLVE_TIMEOUT, || {
        windows_shell_icon(
            &ContentType::new(DIRECTORY_TYPE),
            IconSize::clamped(MIN_ICON_PX),
        )
    }) {
        Ok(Ok(IconAnswer::Icon(_))) => Support::Available,
        Ok(Ok(IconAnswer::None)) => {
            Support::Unavailable("the Windows shell returned no folder icon".into())
        }
        Ok(Err(error)) | Err(error) => Support::Unavailable(error.to_string()),
    }
}

#[cfg(target_os = "windows")]
fn windows_resolve(content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError> {
    let owned = content_type.clone();
    // `SHGetFileInfo` takes no timeout and a badly behaved shell extension can
    // stall it, so it never runs on the calling thread.
    bounded_native_call(RESOLVE_TIMEOUT, move || windows_shell_icon(&owned, size))?
}

/// Serialize Windows Shell per-type `SHGetFileInfoW` / `SHGetStockIconInfo`
/// calls: the process-wide Shell system image list (`shell32.dll`) can fail
/// concurrent first-time queries from parallel STA threads.
///
/// Shortcut lookups must not hold this: resolving one can wait on an
/// unreachable target, and every other type's icon would wait with it. They
/// use [`WINDOWS_SHORTCUT_ICON_LOCK`].
#[cfg(target_os = "windows")]
static WINDOWS_SHELL_ICON_LOCK: Mutex<()> = Mutex::new(());

/// Serialize per-file shortcut lookups among themselves.
#[cfg(target_os = "windows")]
pub(crate) static WINDOWS_SHORTCUT_ICON_LOCK: Mutex<()> = Mutex::new(());

#[cfg(target_os = "windows")]
fn windows_shell_icon(content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

    let _com = ComApartmentGuard::enter();
    let shell_guard = WINDOWS_SHELL_ICON_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (name, attributes) = windows_probe(content_type);
    let mut wide: Vec<u16> = std::ffi::OsStr::new(&name).encode_wide().collect();
    wide.push(0);

    if !content_type.is_directory() {
        let mut idx_info = SHFILEINFOW::default();
        let idx_asked = unsafe {
            SHGetFileInfoW(
                windows_core::PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attributes),
                Some(&mut idx_info),
                u32::try_from(std::mem::size_of::<SHFILEINFOW>()).unwrap_or(0),
                windows::Win32::UI::Shell::SHGFI_FLAGS(
                    windows_bits::SHGFI_USEFILEATTRIBUTES | windows_bits::SHGFI_SYSICONINDEX,
                ),
            )
        };
        if idx_asked != 0
            && windows_is_generic_noassoc(
                content_type,
                idx_info.iIcon,
                windows_noassoc_icon_index_locked(),
            )
        {
            // Reading another program's icon can be slow, so let go first.
            drop(shell_guard);
            let registered = content_type
                .as_str()
                .strip_prefix("ext/")
                .and_then(|extension| registered::icon_for_extension(extension, size));
            return Ok(match registered {
                Some((width, height, data)) => IconAnswer::Icon(Arc::new(ThemedIcon {
                    content_type: content_type.clone(),
                    icon_name: name,
                    format: IconFormat::Rgba8 { width, height },
                    data,
                })),
                None => IconAnswer::None,
            });
        }
    }

    let mut info = SHFILEINFOW::default();
    let asked = unsafe {
        SHGetFileInfoW(
            windows_core::PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attributes),
            Some(&mut info),
            u32::try_from(std::mem::size_of::<SHFILEINFOW>()).unwrap_or(0),
            windows::Win32::UI::Shell::SHGFI_FLAGS(windows_icon_flags(
                size,
                windows_small_icon_px(),
            )),
        )
    };
    if asked == 0 || info.hIcon.is_invalid() {
        return Ok(IconAnswer::None);
    }

    let decoded = hicon_to_rgba(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    let Some((width, height, data)) = decoded else {
        return Ok(IconAnswer::None);
    };
    Ok(IconAnswer::Icon(Arc::new(ThemedIcon {
        content_type: content_type.clone(),
        icon_name: name,
        format: IconFormat::Rgba8 { width, height },
        data,
    })))
}

// ---- macOS: NSWorkspace, from the type alone -------------------------------

/// What to ask `NSWorkspace` for, derived from the type and nothing else.
///
/// `iconForFileType:` accepts an extension or a four-character HFS type code in
/// single quotes; `'fldr'` is `kGenericFolderIcon` and `'docu'` is
/// `kGenericDocumentIcon`, which is exactly what `NSFileTypeForHFSTypeCode`
/// produces. No path is ever handed to AppKit.
#[cfg(any(target_os = "macos", test))]
fn macos_file_type(content_type: &ContentType) -> String {
    if content_type.is_directory() {
        return "'fldr'".to_string();
    }
    match content_type.as_str().strip_prefix("ext/") {
        Some(extension) if !extension.is_empty() => extension.to_string(),
        _ => "'docu'".to_string(),
    }
}

#[cfg(target_os = "macos")]
fn macos_support() -> Support {
    match bounded_native_call(RESOLVE_TIMEOUT, || {
        macos_workspace_icon(
            &ContentType::new(DIRECTORY_TYPE),
            IconSize::clamped(MIN_ICON_PX),
        )
    }) {
        Ok(Ok(IconAnswer::Icon(_))) => Support::Available,
        Ok(Ok(IconAnswer::None)) => {
            Support::Unavailable("NSWorkspace returned no folder icon".into())
        }
        Ok(Err(error)) | Err(error) => Support::Unavailable(error.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn macos_resolve(content_type: &ContentType, size: IconSize) -> Result<IconAnswer, IconError> {
    let owned = content_type.clone();
    // AppKit's icon call is synchronous and can touch Launch Services, so it
    // never runs on the calling thread.
    bounded_native_call(RESOLVE_TIMEOUT, move || macos_workspace_icon(&owned, size))?
}

/// # Note on deprecated AppKit calls
///
/// `iconForFileType:` is deprecated in favour of `iconForContentType:`, which
/// would need the UniformTypeIdentifiers crate Quickthorn does not depend on.
/// `lockFocus`/`unlockFocus` are deprecated in favour of
/// `+[NSImage imageWithSize:flipped:drawingHandler:]`, which takes an
/// Objective-C block and would need the `block2` crate Quickthorn does not
/// currently depend on. All three are still supported by AppKit, just not the
/// resolution-independent-drawing-aware route Apple now prefers; picking them
/// keeps this fix within the crate's existing dependency set rather than
/// growing it to chase a deprecation warning.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn macos_workspace_icon(
    content_type: &ContentType,
    size: IconSize,
) -> Result<IconAnswer, IconError> {
    use objc2::AnyThread;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    let file_type = macos_file_type(content_type);
    let workspace = NSWorkspace::sharedWorkspace();
    let source = workspace.iconForFileType(&NSString::from_str(&file_type));

    // `iconForFileType:` can hand back a shared, cached `NSImage` carrying a
    // fixed set of native representations (commonly 16/32/128/256/512).
    // `NSImage::setSize` only changes an image's *logical* size — it does not
    // resample any representation — so asking `TIFFRepresentation` afterwards
    // would emit whichever representation happens to be first, not the
    // requested edge. That made the `IconSize` half of the `(ContentType,
    // IconSize)` cache key decorative (every size cached the same bytes) and
    // could let a 16px row retain a several-hundred-kilobyte payload against
    // the 2 MiB budget. Draw the source into a fresh, unshared image of
    // exactly the requested size instead, so both the cache key and the
    // budget see the size that was actually asked for.
    //
    // Unverified: there is no Mac in this environment. This type-checks under
    // `cargo check --target x86_64-apple-darwin` but has not run against real
    // AppKit — in particular, whether `lockFocus`/`unlockFocus` off the main
    // thread behaves the same as GTK's known main-thread constraints on
    // Linux is not established here.
    let edge = f64::from(size.px());
    let canvas = NSSize::new(edge, edge);
    let resized = NSImage::initWithSize(NSImage::alloc(), canvas);
    resized.lockFocus();
    source.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), canvas));
    resized.unlockFocus();

    let Some(tiff) = resized.TIFFRepresentation() else {
        return Ok(IconAnswer::None);
    };
    let Some(rep) = NSBitmapImageRep::imageRepWithData(&tiff) else {
        return Ok(IconAnswer::None);
    };
    let properties = NSDictionary::new();
    let Some(png) = (unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &properties)
    }) else {
        return Ok(IconAnswer::None);
    };
    let data = png.to_vec();
    if data.is_empty() {
        return Ok(IconAnswer::None);
    }
    Ok(IconAnswer::Icon(Arc::new(ThemedIcon {
        content_type: content_type.clone(),
        icon_name: file_type,
        format: IconFormat::Png,
        data,
    })))
}

#[cfg(test)]
mod service_tests {
    use super::*;
    use std::sync::Arc;
    #[cfg(unix)]
    use std::{sync::mpsc, time::Duration};

    fn size() -> IconSize {
        IconSize::clamped(32)
    }

    /// Three fixture types whose answers differ in *every* observable field —
    /// icon name, format and bytes — so a test that returns the wrong entry
    /// cannot pass by accident.
    fn three_distinct_types() -> Arc<FakeFileTypeIcons> {
        let fake = Arc::new(
            FakeFileTypeIcons::available()
                .with_icon(
                    "test/zip",
                    "package-x-generic",
                    IconFormat::Svg,
                    b"<svg>zip</svg>".to_vec(),
                )
                .with_icon(
                    "test/txt",
                    "text-x-generic",
                    IconFormat::Png,
                    b"PNG-text-artwork".to_vec(),
                )
                .with_icon(
                    "test/png",
                    "image-x-generic",
                    IconFormat::Svg,
                    b"<svg>image</svg>".to_vec(),
                ),
        );
        // Self-check: the fixture is discriminating.
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for ty in ["test/zip", "test/txt", "test/png"] {
            let content = ContentType::new(ty);
            match fake.resolve(&content, size()) {
                Ok(IconAnswer::Icon(icon)) => {
                    assert!(
                        !seen.contains(&icon.data),
                        "fixture reused artwork for {ty}; losers must differ from the winner"
                    );
                    seen.push(icon.data.clone());
                }
                other => panic!("fixture must answer with an icon for {ty}, got {other:?}"),
            }
        }
        fake.reset_recording();
        fake
    }

    /// Requirement: one lookup serves many files of a type — the number of
    /// resolutions is bounded by the window's distinct types, not its rows.
    #[test]
    fn one_lookup_serves_every_file_of_a_type() {
        let fake = three_distinct_types();
        let cache = FileTypeIconCache::new(fake.clone());
        let extensions = ["zip", "txt", "png"];
        let rows: Vec<String> = (0..3_000)
            .map(|i| format!("file{i}.{}", extensions[i % extensions.len()]))
            .collect();

        for (index, name) in rows.iter().enumerate() {
            let expected =
                ContentType::new(format!("test/{}", extensions[index % extensions.len()]));
            match cache.icon_for(name, EntryKind::File, size()) {
                Ok(IconAnswer::Icon(icon)) => assert_eq!(
                    icon.content_type, expected,
                    "{name} must be served its own type's icon"
                ),
                other => panic!("{name} must resolve to an icon, got {other:?}"),
            }
        }

        let resolved = fake.resolved();
        assert_eq!(
            resolved.len(),
            extensions.len(),
            "one resolution per distinct type, got {resolved:?}"
        );
        assert!(
            resolved.len() < rows.len(),
            "resolutions must be bounded by variety ({}), not by row count ({})",
            resolved.len(),
            rows.len()
        );
    }

    /// Requirement: the cache key is the content type, never a path — the same
    /// name under different directories is one type and one resolution.
    #[test]
    fn the_cache_key_is_the_content_type_not_a_path() {
        let fake = three_distinct_types();
        let cache = FileTypeIconCache::new(fake.clone());

        let here = cache.icon_for("/one/place/report.zip", EntryKind::File, size());
        let there = cache.icon_for(
            "/a/completely/other/place/report.zip",
            EntryKind::File,
            size(),
        );

        assert_eq!(here, there, "the same name under two paths is one answer");
        assert_eq!(fake.resolved().len(), 1, "a path must not widen the key");
    }

    /// Requirement: the requested pixel size *is* part of the key, so a larger
    /// configured size is not served the smaller resolution.
    #[test]
    fn the_requested_size_is_part_of_the_cache_key() {
        let fake = three_distinct_types();
        let cache = FileTypeIconCache::new(fake.clone());
        let small = IconSize::clamped(16);
        let large = IconSize::clamped(64);
        assert_ne!(small, large, "fixture sizes must differ");

        cache
            .icon_for("a.zip", EntryKind::File, small)
            .expect("small answers");
        cache
            .icon_for("b.zip", EntryKind::File, large)
            .expect("large answers");

        let resolved = fake.resolved();
        assert_eq!(
            resolved.len(),
            2,
            "each size is resolved once, got {resolved:?}"
        );
        assert_eq!(resolved[0].1, small.px());
        assert_eq!(resolved[1].1, large.px());
    }

    /// Requirement: absence of a themed icon is ordinary operation, cached like
    /// any other answer, and distinct from a failure.
    #[test]
    fn an_absent_themed_icon_is_an_answer_not_a_failure() {
        let fake = Arc::new(FakeFileTypeIcons::available().without_icon("test/zip"));
        let cache = FileTypeIconCache::new(fake.clone());

        assert_eq!(
            cache.icon_for("a.zip", EntryKind::File, size()),
            Ok(IconAnswer::None),
            "no themed icon is an Ok answer"
        );
        for index in 0..100 {
            cache
                .icon_for(&format!("f{index}.zip"), EntryKind::File, size())
                .expect("absence still answers");
        }
        assert_eq!(fake.resolved().len(), 1, "absence is cached, not re-asked");
    }

    /// Requirement: availability is a real, reported answer, and an unavailable
    /// service fails distinctly rather than pretending it has no icon.
    #[test]
    fn an_unavailable_service_fails_distinctly_from_absence() {
        let reason = "no usable icon theme is installed";
        let fake = Arc::new(FakeFileTypeIcons::unavailable(reason));
        let cache = FileTypeIconCache::new(fake.clone());

        assert_eq!(fake.support().reason(), Some(reason));
        assert!(!fake.support().is_available());
        let failure = cache
            .icon_for("a.zip", EntryKind::File, size())
            .expect_err("an unavailable service must not answer");
        assert!(
            failure.to_string().contains(reason),
            "the reason must reach the caller, got {failure}"
        );
        assert_ne!(
            Err::<IconAnswer, IconError>(failure),
            Ok(IconAnswer::None),
            "failure and absence must be distinguishable"
        );
    }

    /// Requirement: the portable default reports unavailable with a reason and
    /// never claims an icon.
    #[test]
    fn the_unsupported_default_never_claims_an_icon() {
        let unsupported = UnsupportedFileTypeIcons;
        assert!(!unsupported.support().is_available());
        assert!(
            unsupported
                .support()
                .reason()
                .is_some_and(|r| !r.is_empty()),
            "an unavailable default must say why"
        );
        let ty = unsupported.content_type("a.zip", EntryKind::File);
        assert!(unsupported.resolve(&ty, size()).is_err());
    }

    /// Requirement: retained icon data is bounded in *bytes*, with eviction, and
    /// resolution keeps working afterwards.
    #[test]
    fn retained_bytes_stay_within_the_bound_and_resolution_survives_eviction() {
        let type_names: Vec<String> = (0..24).map(|i| format!("test/t{i}")).collect();
        let mut builder = FakeFileTypeIcons::available();
        for (index, name) in type_names.iter().enumerate() {
            // Every type's artwork differs in length *and* in content, so a
            // wrong entry cannot masquerade as the right one.
            builder = builder.with_icon(
                name,
                &format!("icon-{index}"),
                IconFormat::Png,
                vec![u8::try_from(index).unwrap_or(u8::MAX); 4_096 + index * 37],
            );
        }
        let fake = Arc::new(builder);

        // The budget is measured from the fixture, never assumed: it is exactly
        // what three of these entries cost.
        let measuring = FileTypeIconCache::with_max_bytes(fake.clone(), usize::MAX);
        for name in type_names.iter().take(3) {
            measuring
                .icon_for_type(&ContentType::new(name.clone()), size())
                .expect("measuring answers");
        }
        let budget = measuring.retained_bytes();
        assert!(budget > 0, "the fixture must retain measurable bytes");

        let cache = FileTypeIconCache::with_max_bytes(fake.clone(), budget);
        for name in &type_names {
            cache
                .icon_for_type(&ContentType::new(name.clone()), size())
                .expect("bounded cache still answers");
            assert!(
                cache.retained_bytes() <= budget,
                "retained {} exceeded the {budget}-byte bound",
                cache.retained_bytes()
            );
        }
        assert!(
            cache.len() < type_names.len(),
            "{} of {} entries survived; nothing was evicted",
            cache.len(),
            type_names.len()
        );

        // The oldest type was evicted, so asking again resolves again — and
        // returns that type's own artwork, not a neighbour's.
        let oldest = ContentType::new(type_names[0].clone());
        let before = fake.resolved().len();
        match cache.icon_for_type(&oldest, size()) {
            Ok(IconAnswer::Icon(icon)) => {
                assert_eq!(icon.content_type, oldest);
                assert_eq!(icon.icon_name, "icon-0");
                assert_eq!(icon.data, vec![0u8; 4_096]);
            }
            other => panic!("resolution must keep working after eviction, got {other:?}"),
        }
        assert_eq!(
            fake.resolved().len(),
            before + 1,
            "an evicted type is re-resolved, not served stale"
        );
    }

    /// Requirement: directories, dotfiles with no further dot, and extensionless
    /// names always answer — an icon or an explicit absence, never an error that
    /// would leave a row blank.
    #[test]
    fn directories_dotfiles_and_extensionless_names_always_answer() {
        let source = OsFileTypeIcons::default();
        let available = source.support().is_available();
        let cases = [
            ("Documents", EntryKind::Directory),
            (".bashrc", EntryKind::File),
            ("README", EntryKind::File),
            ("Makefile", EntryKind::File),
            ("trailing.", EntryKind::File),
            ("archive.tar.gz", EntryKind::File),
        ];

        let mut directory_type = None;
        let mut file_type = None;
        for (name, kind) in cases {
            let ty = source.content_type(name, kind);
            assert!(!ty.as_str().is_empty(), "{name} must derive a content type");
            if kind == EntryKind::Directory {
                directory_type = Some(ty.clone());
            } else if name == "README" {
                file_type = Some(ty.clone());
            }
            let answer = source.resolve(&ty, size());
            if available {
                assert!(
                    answer.is_ok(),
                    "{name} must answer on an available service, got {answer:?}"
                );
            } else {
                // A theme without a folder icon counts as unavailable but may
                // still draw a single type.
                assert!(
                    matches!(answer, Ok(_) | Err(IconError::Unavailable(_))),
                    "{name} on an unavailable service must say so, got {answer:?}"
                );
            }
        }
        assert_ne!(
            directory_type, file_type,
            "a directory and a plain file must not collapse to one type"
        );
    }

    /// Requirement: resolution performs no filesystem access to the path it
    /// depicts. The fixture is a FIFO with no writer, so anything that opened it
    /// would hang rather than fail — and the test first proves it really blocks.
    #[cfg(unix)]
    #[test]
    fn resolution_never_touches_the_file_it_depicts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("blocking.zip");
        make_fifo(&fifo);
        assert!(
            open_blocks(&fifo),
            "fixture does not block, so this guard could never fire"
        );

        let source = OsFileTypeIcons::default();
        let from_path =
            source.content_type(fifo.to_str().expect("utf-8 fixture path"), EntryKind::File);
        let from_name = source.content_type("blocking.zip", EntryKind::File);
        let from_absent = source.content_type("/no/such/directory/blocking.zip", EntryKind::File);
        assert_eq!(
            from_path, from_name,
            "the type came from the name, so a path must not change it"
        );
        assert_eq!(
            from_absent, from_name,
            "a path that does not exist answers exactly like the bare name"
        );

        // Opening the fixture never returns, so a slow answer is still proof
        // that nothing opened it. A busy Mac has needed three seconds.
        let (tx, rx) = mpsc::channel();
        let depicted = fifo.to_str().expect("utf-8 fixture path").to_owned();
        std::thread::spawn(move || {
            let cache = FileTypeIconCache::new(Arc::new(OsFileTypeIcons::default()));
            // A busy Mac can overrun the three seconds one lookup may take.
            // A lookup that opened the fixture would overrun every time.
            let answered =
                (0..8).any(|_| cache.icon_for(&depicted, EntryKind::File, size()).is_ok());
            let _ = tx.send(answered);
        });
        let answered = rx
            .recv_timeout(Duration::from_secs(60))
            .unwrap_or_else(|_| {
                unblock_fifo(&fifo);
                panic!("no answer after 60 seconds; something opened the blocking fixture")
            });
        assert!(answered || !source.support().is_available());

        unblock_fifo(&fifo);
    }

    #[cfg(unix)]
    fn make_fifo(path: &std::path::Path) {
        use std::os::unix::ffi::OsStrExt;
        let raw = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("fifo path");
        let made = unsafe { libc::mkfifo(raw.as_ptr(), 0o600) };
        assert_eq!(made, 0, "mkfifo failed for {path:?}");
    }

    /// True when opening the path for reading blocks — the property that makes
    /// this fixture a real guard rather than decoration.
    #[cfg(unix)]
    fn open_blocks(path: &std::path::Path) -> bool {
        let owned = path.to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(std::fs::File::open(&owned).is_ok());
        });
        rx.recv_timeout(Duration::from_millis(500)).is_err()
    }

    /// Release the reader parked by [`open_blocks`] so no thread outlives the test.
    #[cfg(unix)]
    fn unblock_fifo(path: &std::path::Path) {
        let _ = std::fs::OpenOptions::new().write(true).open(path);
    }
}

#[cfg(test)]
mod adapter_tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    // ---- the freedesktop theme rules, on a synthetic theme -----------------

    fn write(path: &Path, body: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("fixture directory");
        }
        std::fs::write(path, body).expect("fixture file");
    }

    /// A three-theme tree in which every candidate carries *different* bytes,
    /// so a lookup that picks the wrong file cannot pass.
    ///
    /// `Child` inherits `Parent`; `hicolor` is the last resort.
    fn synthetic_theme(root: &Path) -> Vec<PathBuf> {
        write(
            &root.join("Child/index.theme"),
            b"[Icon Theme]\n\
              Name=Child\n\
              Inherits=Parent\n\
              Directories=mimetypes/48,mimetypes/scalable\n\
              \n\
              [mimetypes/48]\nSize=48\nType=Fixed\nContext=MimeTypes\n\
              \n\
              [mimetypes/scalable]\nSize=48\nMinSize=8\nMaxSize=512\nType=Scalable\nContext=MimeTypes\n",
        );
        write(
            &root.join("Child/mimetypes/48/text-x-generic.png"),
            b"CHILD-RASTER",
        );
        write(
            &root.join("Child/mimetypes/scalable/text-x-generic.svg"),
            b"<svg>CHILD</svg>",
        );

        write(
            &root.join("Parent/index.theme"),
            b"[Icon Theme]\nName=Parent\nDirectories=mimetypes/48\n\n[mimetypes/48]\nSize=48\nType=Fixed\n",
        );
        write(
            &root.join("Parent/mimetypes/48/application-zip.png"),
            b"PARENT-ZIP",
        );
        write(
            &root.join("Parent/mimetypes/48/text-x-generic.png"),
            b"PARENT-TEXT",
        );

        write(
            &root.join("hicolor/index.theme"),
            b"[Icon Theme]\nName=hicolor\nDirectories=mimetypes/32\n\n[mimetypes/32]\nSize=32\nType=Fixed\n",
        );
        write(
            &root.join("hicolor/mimetypes/32/application-x-generic.png"),
            b"HICOLOR-GENERIC",
        );

        vec![root.to_path_buf()]
    }

    /// A theme whose buckets are all `Type=Fixed`, so no size in this file's
    /// tests is ever inside a `MinSize..MaxSize` range. `synthetic_theme`'s
    /// `Child` cannot exercise the specification's second lookup pass — its
    /// `mimetypes/scalable` directory (`MinSize=8 MaxSize=512`) answers every
    /// size Quickthorn ever clamps to, so the closest-size fallback is never
    /// reached. This fixture has no scalable directory anywhere in its chain.
    fn fixed_only_theme(root: &Path) -> Vec<PathBuf> {
        write(
            &root.join("FixedOnly/index.theme"),
            b"[Icon Theme]\n\
              Name=FixedOnly\n\
              Directories=mimetypes/16,mimetypes/48\n\
              \n\
              [mimetypes/16]\nSize=16\nType=Fixed\nContext=MimeTypes\n\
              \n\
              [mimetypes/48]\nSize=48\nType=Fixed\nContext=MimeTypes\n",
        );
        write(
            &root.join("FixedOnly/mimetypes/16/text-x-generic.png"),
            b"SMALL-16",
        );
        write(
            &root.join("FixedOnly/mimetypes/48/text-x-generic.png"),
            b"BIG-48",
        );
        vec![root.to_path_buf()]
    }

    /// A theme shaped like Mint-X: a near `Fixed` PNG-only bucket and a far
    /// `Fixed` SVG-only bucket. `fixed_only_theme` cannot pin the format-rank
    /// rule because both of its buckets are PNG; this fixture gives the two
    /// formats different distances so a lookup that picked by distance alone
    /// would answer differently from one that ranks format first.
    fn mint_x_shaped_theme(root: &Path) -> Vec<PathBuf> {
        write(
            &root.join("MintX/index.theme"),
            b"[Icon Theme]\n\
              Name=MintX\n\
              Directories=mimetypes/16,mimetypes/96\n\
              \n\
              [mimetypes/16]\nSize=16\nType=Fixed\nContext=MimeTypes\n\
              \n\
              [mimetypes/96]\nSize=96\nType=Fixed\nContext=MimeTypes\n",
        );
        write(
            &root.join("MintX/mimetypes/16/text-x-generic.png"),
            b"NEAR-RASTER",
        );
        write(
            &root.join("MintX/mimetypes/96/text-x-generic.svg"),
            b"<svg>FAR-VECTOR</svg>",
        );
        vec![root.to_path_buf()]
    }

    fn found(
        index: &freedesktop::IconThemeIndex,
        name: &str,
        size: u32,
    ) -> (String, IconFormat, Vec<u8>) {
        let names = [name.to_string()];
        let icon = index
            .read(&names, size)
            .unwrap_or_else(|| panic!("{name} at {size}px must resolve"));
        (icon.icon_name, icon.format, icon.data)
    }

    /// Requirement 2.1: the theme's scalable form is preferred, so a larger
    /// configured size is not an upscaled bitmap. The raster losers in this
    /// fixture carry different bytes, so picking one would be visible.
    #[test]
    fn the_scalable_form_wins_over_a_same_size_raster() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = synthetic_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "Child");

        let (_, format, data) = found(&index, "text-x-generic", 48);
        assert_eq!(
            format,
            IconFormat::Svg,
            "the scalable form must win at its own size"
        );
        assert_eq!(data, b"<svg>CHILD</svg>", "wrong file won");

        // And at a size no fixed bucket covers, the scalable form still answers.
        let (_, big_format, big_data) = found(&index, "text-x-generic", 256);
        assert_eq!(big_format, IconFormat::Svg);
        assert_eq!(big_data, data, "the same scalable file serves every size");
    }

    /// Review Finding 1 / the Icon Theme Specification's second `LookupIcon`
    /// pass: when no subdirectory's `DirectoryMatchesSize` holds, the lookup
    /// must fall back to the subdirectory with the smallest
    /// `DirectorySizeDistance`, rather than answering `None`. Distances are
    /// computed here from the fixture, not copied from a brief: at 40px,
    /// bucket 16 is `|16-40| = 24` away and bucket 48 is `|48-40| = 8` away,
    /// so 48 must win; at 20px the nearer bucket flips to 16
    /// (`|16-20| = 4` vs `|48-20| = 28`). The two candidates carry different
    /// bytes, so a lookup that picked the wrong bucket, or answered `None`,
    /// cannot pass.
    #[test]
    fn an_off_bucket_size_falls_back_to_the_nearest_fixed_bucket() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = fixed_only_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "FixedOnly");

        let (_, _, near_48) = found(&index, "text-x-generic", 40);
        assert_eq!(near_48, b"BIG-48", "48 is the closer Fixed bucket to 40");

        let (_, _, near_16) = found(&index, "text-x-generic", 20);
        assert_eq!(near_16, b"SMALL-16", "16 is the closer Fixed bucket to 20");
    }

    /// Pins the fallback pass's actual ranking rule: candidates are ordered
    /// by `(format rank, DirectorySizeDistance)`, so format rank dominates
    /// distance unconditionally — an SVG wins over a PNG no matter how much
    /// closer the PNG's bucket is. This is deliberate: scalable artwork
    /// rescales cleanly to any requested size, so a distant vector answer is
    /// still a better answer than a near raster one. `fixed_only_theme`
    /// cannot exercise this because both its buckets are PNG; this fixture
    /// mirrors the Mint-X theme shape that surfaced the finding — a near
    /// PNG-only bucket and a far SVG-only bucket — and the two candidate
    /// files carry different bytes so a wrong pick cannot pass.
    #[test]
    fn format_rank_beats_distance_in_the_fallback_pass() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = mint_x_shaped_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "MintX");

        // At 17px the 16px PNG bucket is 1 away and the 96px SVG bucket is
        // 79 away. Distance alone would pick the PNG; format rank must win.
        let (_, format, data) = found(&index, "text-x-generic", 17);
        assert_eq!(
            format,
            IconFormat::Svg,
            "format rank must dominate distance: the far SVG bucket should win over the near PNG bucket"
        );
        assert_eq!(data, b"<svg>FAR-VECTOR</svg>", "wrong file won");
    }

    /// Requirement 2.1: inheritance is followed — parent themes and hicolor —
    /// and the nearer theme wins for a name both provide.
    #[test]
    fn inheritance_is_followed_and_the_nearer_theme_wins() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = synthetic_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "Child");

        let (_, _, zip) = found(&index, "application-zip", 48);
        assert_eq!(zip, b"PARENT-ZIP", "the parent theme must be reached");

        let (_, _, generic) = found(&index, "application-x-generic", 32);
        assert_eq!(generic, b"HICOLOR-GENERIC", "hicolor is the last resort");

        let (_, _, text) = found(&index, "text-x-generic", 48);
        assert_ne!(text, b"PARENT-TEXT", "the child's own answer must win");
    }

    /// Requirement: names are tried in order within a theme before moving out
    /// to its parents, which is how a generic fallback name reaches artwork.
    #[test]
    fn the_first_name_a_theme_can_answer_wins() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = synthetic_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "Child");

        let names = [
            "application-x-nonesuch".to_string(),
            "text-x-generic".to_string(),
        ];
        let icon = index.read(&names, 48).expect("the second name answers");
        assert_eq!(icon.icon_name, "text-x-generic");
        assert_eq!(icon.data, b"<svg>CHILD</svg>");
    }

    /// Requirement 2.1: an environment with no usable theme is reported, not
    /// papered over.
    #[test]
    fn an_empty_search_path_finds_no_theme() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = vec![dir.path().to_path_buf()];
        let index = freedesktop::IconThemeIndex::load(&roots, "Child");

        assert!(index.is_empty(), "no index.theme anywhere means no theme");
        assert!(index.read(&["text-x-generic".to_string()], 48).is_none());
    }

    /// A theme that inherits itself in a loop must terminate and still answer.
    #[test]
    fn an_inheritance_cycle_terminates() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        write(
            &root.join("Ping/index.theme"),
            b"[Icon Theme]\nName=Ping\nInherits=Pong\nDirectories=mimetypes/48\n\n[mimetypes/48]\nSize=48\nType=Fixed\n",
        );
        write(
            &root.join("Pong/index.theme"),
            b"[Icon Theme]\nName=Pong\nInherits=Ping\nDirectories=mimetypes/48\n\n[mimetypes/48]\nSize=48\nType=Fixed\n",
        );
        write(&root.join("Pong/mimetypes/48/text-x-generic.png"), b"PONG");

        let started = Instant::now();
        let index = freedesktop::IconThemeIndex::load(&[root.to_path_buf()], "Ping");
        let icon = index
            .read(&["text-x-generic".to_string()], 48)
            .expect("cycle still answers");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the cycle did not terminate promptly"
        );
        assert_eq!(icon.data, b"PONG");
    }

    /// Distinct names must produce distinct artwork — the whole user-visible
    /// point — proven here deterministically, and against the real theme below.
    #[test]
    fn distinct_names_yield_distinct_artwork() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roots = synthetic_theme(dir.path());
        let index = freedesktop::IconThemeIndex::load(&roots, "Child");

        let text = found(&index, "text-x-generic", 48).2;
        let zip = found(&index, "application-zip", 48).2;
        assert_ne!(text, zip, "two types must not share one picture");
    }

    // ---- native work is bounded and off the calling thread ------------------

    /// Requirement 2.2: synchronous native work does not wedge the caller.
    #[test]
    fn native_work_that_does_not_answer_is_reported_unavailable() {
        let started = Instant::now();
        let answer: Result<(), IconError> = bounded_native_call(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_secs(30));
        });
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(5),
            "the caller was held for {elapsed:?}"
        );
        assert!(
            matches!(answer, Err(IconError::Unavailable(_))),
            "a native call that does not answer is unavailable, got {answer:?}"
        );
        // The same helper returns real values when the work does finish.
        assert_eq!(bounded_native_call(Duration::from_secs(5), || 7u8), Ok(7u8));
    }

    // ---- Windows: SHGetFileInfo under SHGFI_USEFILEATTRIBUTES ---------------

    /// Requirement 2.2: the Windows probe is name-and-attributes only. The
    /// flag that guarantees it is asserted, and the name handed over is never a
    /// real path.
    #[test]
    fn the_windows_probe_never_names_a_real_file() {
        for px in [MIN_ICON_PX, 24, MAX_ICON_PX] {
            let flags = windows_icon_flags(IconSize::clamped(px), MIN_ICON_PX);
            assert_ne!(
                flags & windows_bits::SHGFI_USEFILEATTRIBUTES,
                0,
                "at {px}px the shell must answer from attributes, not the file"
            );
            assert_ne!(
                flags & windows_bits::SHGFI_ICON,
                0,
                "an icon must be asked for"
            );
        }
        assert_ne!(
            windows_icon_flags(IconSize::clamped(MIN_ICON_PX), MIN_ICON_PX),
            windows_icon_flags(IconSize::clamped(MAX_ICON_PX), MIN_ICON_PX),
            "size must change which icon the shell returns"
        );
        // At 150% scaling the small icon is 24 px and a medium row shows 24.
        assert_eq!(
            windows_size_flag(IconSize::clamped(24), 24),
            windows_bits::SHGFI_SMALLICON
        );
        assert_eq!(
            windows_size_flag(IconSize::clamped(30), 24),
            windows_bits::SHGFI_LARGEICON
        );

        let zip = windows_probe(&ContentType::new("ext/zip"));
        let folder = windows_probe(&ContentType::new(DIRECTORY_TYPE));
        let unknown = windows_probe(&ContentType::new(UNKNOWN_TYPE));

        assert_eq!(
            zip,
            (
                "quickthorn.zip".to_string(),
                windows_bits::FILE_ATTRIBUTE_NORMAL
            )
        );
        assert_eq!(
            folder.1,
            windows_bits::FILE_ATTRIBUTE_DIRECTORY,
            "a directory needs the directory attribute"
        );
        assert_eq!(unknown.1, windows_bits::FILE_ATTRIBUTE_NORMAL);
        assert!(
            !unknown.0.contains('.'),
            "an unknown type must not invent an extension"
        );
        assert_ne!(
            zip.1, folder.1,
            "file and directory must not ask the same question"
        );
        for (name, _) in [&zip, &folder, &unknown] {
            assert!(
                !name.contains('/') && !name.contains('\\'),
                "{name} must be a bare name, never a path"
            );
        }
    }

    /// Windows hands back BGRA; the frontend needs RGBA.
    #[test]
    fn windows_pixels_are_reordered_to_rgba() {
        // One opaque pixel: blue=1, green=2, red=3, alpha=255.
        let mut pixels = vec![1u8, 2, 3, 255, 9, 8, 7, 128];
        bgra_to_rgba(&mut pixels);
        assert_eq!(pixels, vec![3u8, 2, 1, 255, 7, 8, 9, 128]);
    }

    /// Requirement: legacy Windows icons whose color bitmap has all-zero alpha
    /// composite their 1-bit AND mask (0 = opaque, 1 = transparent), respecting
    /// 4-byte-padded DIB row strides.
    #[test]
    fn windows_mask_compositing_makes_legacy_non_alpha_icons_visible() {
        // 3x2 image, DIB 1-bit row stride is 4 bytes (32-bit aligned).
        // Row 0 mask bits: 0, 1, 0 -> 0b0100_0000 = 0x40
        // Row 1 mask bits: 1, 0, 1 -> 0b1010_0000 = 0xA0
        let mut rgba = vec![
            10, 20, 30, 0, 40, 50, 60, 0, 70, 80, 90, 0, // row 0
            11, 21, 31, 0, 41, 51, 61, 0, 71, 81, 91, 0, // row 1
        ];
        let mask = [0x40u8, 0, 0, 0, 0xA0u8, 0, 0, 0];
        composite_icon_mask(&mut rgba, &mask, 3, 2, 4);

        let alphas: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
        assert_eq!(
            alphas,
            vec![255, 0, 255, 0, 255, 0],
            "AND=0 must become opaque (255) and AND=1 must stay transparent (0)"
        );
    }

    /// Requirement: icons that already carry a real alpha channel keep their
    /// per-pixel alpha untouched even if a mask buffer is present.
    #[test]
    fn windows_mask_compositing_preserves_existing_alpha_channel() {
        let mut rgba = vec![10, 20, 30, 128, 40, 50, 60, 0];
        let mask = [0xFFu8, 0, 0, 0];
        composite_icon_mask(&mut rgba, &mask, 2, 1, 4);

        assert_eq!(rgba, vec![10, 20, 30, 128, 40, 50, 60, 0]);

        // Malformed dimensions or short stride must leave pixels unchanged without panicking.
        let mut untouched = vec![1u8, 2, 3, 0, 4, 5, 6, 0];
        let orig = untouched.clone();
        composite_icon_mask(&mut untouched, &[0u8; 4], 0, 1, 4);
        composite_icon_mask(&mut untouched, &[0u8; 4], MAX_ICON_PX + 1, 1, 64);
        composite_icon_mask(&mut untouched, &[0u8; 4], 2, 1, 0);
        assert_eq!(untouched, orig);
    }

    /// Requirement: monochrome Win32 icons (`hbmColor == NULL`) decode from the
    /// double-height AND + XOR mask into visible RGBA pixels.
    #[test]
    fn windows_monochrome_icon_mask_decodes_and_xor_planes() {
        // 4x1 monochrome icon -> 2 rows in mask (row 0 = AND, row 1 = XOR), stride = 4.
        // Pixels:
        //  0: AND=1, XOR=0 -> transparent (0, 0, 0, 0)
        //  1: AND=0, XOR=0 -> opaque black (0, 0, 0, 255)
        //  2: AND=0, XOR=1 -> opaque white (255, 255, 255, 255)
        //  3: AND=1, XOR=1 -> opaque white (255, 255, 255, 255)
        // AND bits: 1, 0, 0, 1 -> 0b1001_0000 = 0x90
        // XOR bits: 0, 0, 1, 1 -> 0b0011_0000 = 0x30
        let mask = [0x90u8, 0, 0, 0, 0x30u8, 0, 0, 0];
        let decoded =
            decode_monochrome_icon_mask(&mask, 4, 1, 4).expect("valid monochrome mask must decode");
        assert_eq!(
            decoded,
            vec![
                0, 0, 0, 0, // transparent
                0, 0, 0, 255, // opaque black
                255, 255, 255, 255, // opaque white
                255, 255, 255, 255, // inverted -> visible white
            ]
        );
        // Short buffer must return None rather than panic.
        assert_eq!(decode_monochrome_icon_mask(&[0u8; 4], 4, 1, 4), None);
    }

    /// Requirement: Windows generic unassociated-document index matches trigger
    /// fallback for files and unknown types, never for directories or distinct
    /// indices.
    #[test]
    fn windows_noassoc_filter_matches_only_unassociated_files() {
        assert!(windows_is_generic_noassoc(
            &ContentType::new("ext/pak"),
            42,
            Some(42)
        ));
        assert!(windows_is_generic_noassoc(
            &ContentType::new(UNKNOWN_TYPE),
            42,
            Some(42)
        ));
        assert!(!windows_is_generic_noassoc(
            &ContentType::new("ext/html"),
            7,
            Some(42)
        ));
        assert!(!windows_is_generic_noassoc(
            &ContentType::new(DIRECTORY_TYPE),
            42,
            Some(42)
        ));
        assert!(!windows_is_generic_noassoc(
            &ContentType::new("ext/pak"),
            42,
            None
        ));
    }

    /// Requirement: on Windows, an unregistered extension and extensionless
    /// unknown type return explicit absence (`IconAnswer::None`) rather than
    /// the generic blank sheet, while directories and registered types still
    /// resolve to themed icons.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_noassoc_unregistered_extension_returns_none_while_registered_resolves() {
        let source = OsFileTypeIcons::default();
        let px = IconSize::clamped(48);

        let unregistered = source
            .resolve(
                &ContentType::new("ext/__quickthorn_unregistered_test_ext__"),
                px,
            )
            .expect("unregistered extension must answer cleanly");
        assert_eq!(
            unregistered,
            IconAnswer::None,
            "unregistered Windows extension must report IconAnswer::None so Quickthorn uses bundled artwork"
        );

        let unknown = source
            .resolve(&ContentType::new(UNKNOWN_TYPE), px)
            .expect("unknown type must answer cleanly");
        assert_eq!(
            unknown,
            IconAnswer::None,
            "extensionless unknown type on Windows must fall back to bundled artwork"
        );

        let dir = source
            .resolve(&ContentType::new(DIRECTORY_TYPE), px)
            .expect("directory must answer cleanly");
        assert!(
            matches!(dir, IconAnswer::Icon(_)),
            "directories must still resolve to Windows folder icon, got {dir:?}"
        );

        let txt = source
            .resolve(&ContentType::new("ext/txt"), px)
            .expect("registered .txt must answer cleanly");
        assert!(
            matches!(txt, IconAnswer::Icon(_)),
            "registered .txt extension must still resolve to Windows themed icon, got {txt:?}"
        );
    }

    /// A row-sized request gets the shell's own small icon, not a larger one
    /// for the webview to shrink.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_row_sized_request_gets_the_small_shell_icon() {
        let small = windows_small_icon_px();
        for kind in ["ext/txt", DIRECTORY_TYPE] {
            let answer = OsFileTypeIcons::default()
                .resolve(&ContentType::new(kind), IconSize::clamped(small))
                .expect("the shell answers");
            let IconAnswer::Icon(icon) = answer else {
                panic!("{kind} has an icon");
            };
            assert_eq!(
                icon.format,
                IconFormat::Rgba8 {
                    width: small,
                    height: small
                },
                "{kind}"
            );
        }
    }

    /// A shortcut whose target does not answer holds the shortcut lock. Type
    /// icons must still arrive.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_stuck_shortcut_does_not_hold_back_type_icons() {
        let _stuck = WINDOWS_SHORTCUT_ICON_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let answer = OsFileTypeIcons::default()
            .resolve(&ContentType::new("ext/txt"), IconSize::clamped(16))
            .expect("type lookups do not wait for shortcuts");
        assert!(matches!(answer, IconAnswer::Icon(_)));
    }

    // ---- macOS: NSWorkspace, from the type alone ---------------------------

    /// Requirement 2.2: the macOS request is derived from the type alone — no
    /// path reaches AppKit.
    #[test]
    fn the_macos_request_is_derived_from_the_type_alone() {
        let zip = macos_file_type(&ContentType::new("ext/zip"));
        let folder = macos_file_type(&ContentType::new(DIRECTORY_TYPE));
        let unknown = macos_file_type(&ContentType::new(UNKNOWN_TYPE));

        assert_eq!(zip, "zip");
        assert_ne!(folder, zip);
        assert_ne!(unknown, zip);
        assert_ne!(unknown, folder, "an unknown type is not a folder");
        for value in [&zip, &folder, &unknown] {
            assert!(!value.is_empty(), "AppKit needs something to key on");
            assert!(!value.contains('/'), "{value} must not be a path");
        }
    }

    // ---- Linux, against the real icon theme on this host --------------------

    /// Requirement 2.1: distinct types yield *visibly distinct* icons from the
    /// real theme. Skipped, loudly, where the host has no usable theme.
    #[cfg(target_os = "linux")]
    #[test]
    fn distinct_types_yield_distinct_icons_from_the_real_theme() {
        let source = OsFileTypeIcons::default();
        let support = source.support();
        if !support.is_available() {
            eprintln!("SKIPPED: no usable icon theme here ({support:?})");
            return;
        }
        let size = IconSize::clamped(48);
        let names = [
            ("archive.zip", EntryKind::File),
            ("photo.png", EntryKind::File),
            ("notes.txt", EntryKind::File),
            ("paper.pdf", EntryKind::File),
            ("Documents", EntryKind::Directory),
        ];

        let mut seen: Vec<(String, Arc<ThemedIcon>)> = Vec::new();
        for (name, kind) in names {
            let content_type = source.content_type(name, kind);
            match source.resolve(&content_type, size) {
                Ok(IconAnswer::Icon(icon)) => {
                    assert!(!icon.data.is_empty(), "{name} resolved to empty artwork");
                    eprintln!(
                        "{name} -> {} -> {} ({:?}, {} bytes)",
                        content_type,
                        icon.icon_name,
                        icon.format,
                        icon.data.len()
                    );
                    seen.push((name.to_string(), icon));
                }
                other => panic!("{name} must resolve to a themed icon here, got {other:?}"),
            }
        }

        for left in 0..seen.len() {
            for right in (left + 1)..seen.len() {
                let (left_name, left_icon) = &seen[left];
                let (right_name, right_icon) = &seen[right];
                assert_ne!(
                    left_icon.data, right_icon.data,
                    "{left_name} and {right_name} were given the same picture"
                );
                assert_ne!(
                    left_icon.icon_name, right_icon.icon_name,
                    "{left_name} and {right_name} resolved to one themed name"
                );
            }
        }
    }

    /// Review Finding 1, worked example: Papirus's mimetype directories are
    /// all `Type=Fixed` with no scalable directory anywhere in its chain on
    /// this host, so before the closest-size fallback pass existed, every
    /// size that was not exactly one of Papirus's buckets answered `None` for
    /// every file type — the whole panel would have silently reverted to
    /// bundled artwork. 40px sits strictly between two of its buckets.
    /// Skipped, loudly, where Papirus is not installed.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_off_bucket_size_resolves_against_papirus_when_installed() {
        let roots = freedesktop::search_roots();
        let index = freedesktop::IconThemeIndex::load(&roots, "Papirus");
        // Not `index.is_empty()`: the index falls back to other themes.
        if !roots
            .iter()
            .any(|root| root.join("Papirus/index.theme").is_file())
        {
            eprintln!("SKIPPED: Papirus is not installed on this host");
            return;
        }
        let names = [
            "application-zip".to_string(),
            "package-x-generic".to_string(),
        ];
        let icon = index.read(&names, 40).unwrap_or_else(|| {
            panic!(
                "40px sits between Papirus's 32px and 48px mimetype buckets \
                 and must now resolve via the closest-size fallback pass"
            )
        });
        eprintln!(
            "Papirus at 40px -> {} ({:?}, {} bytes)",
            icon.icon_name,
            icon.format,
            icon.data.len()
        );
        assert!(!icon.data.is_empty(), "resolved icon must carry real bytes");
    }

    /// Requirement 2.1: an environment with no usable theme reports unavailable
    /// with a reason, and never claims an icon.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_environment_with_no_usable_theme_reports_unavailable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = OsFileTypeIcons::with_search_path(vec![dir.path().to_path_buf()], "Nowhere");

        let support = source.support();
        assert!(
            !support.is_available(),
            "an empty search path is not a usable theme"
        );
        assert!(
            support.reason().is_some_and(|reason| !reason.is_empty()),
            "the caller needs a reason it can show"
        );
        let content_type = source.content_type("archive.zip", EntryKind::File);
        assert!(
            matches!(
                source.resolve(&content_type, IconSize::clamped(48)),
                Err(IconError::Unavailable(_))
            ),
            "no theme must not be reported as a themed icon"
        );
    }

    /// Requirement 2.1: the real theme is reached through the running desktop's
    /// configured theme name, not a hard-coded one.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_configured_theme_name_is_read_from_the_desktop() {
        let name = current_theme_name();
        assert!(!name.is_empty(), "a theme name must always be produced");
        eprintln!("configured icon theme: {name}");
    }

    /// Review Minor 2: `RESOLVE_TIMEOUT`'s doc comment names "a hung network
    /// mount inside `XDG_DATA_DIRS`" as exactly what it protects the caller
    /// against, so loading the index — the directory walk and every
    /// `index.theme` read in the inheritance chain — must itself run inside
    /// that timeout, not on the calling thread before the timeout begins. A
    /// FIFO with no writer in place of `index.theme` makes that read block
    /// forever if it runs on the caller: before the fix, `recv_timeout` below
    /// never fires at all, because `support()` itself never returns.
    #[cfg(all(target_os = "linux", unix))]
    #[test]
    fn support_is_bounded_by_the_resolve_timeout_even_when_loading_the_index_hangs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let theme_dir = dir.path().join("Hung");
        std::fs::create_dir_all(&theme_dir).expect("theme dir");
        let fifo = theme_dir.join("index.theme");
        let raw =
            std::ffi::CString::new(fifo.to_str().expect("utf-8 fixture path")).expect("fifo path");
        let made = unsafe { libc::mkfifo(raw.as_ptr(), 0o600) };
        assert_eq!(made, 0, "mkfifo failed for {fifo:?}");

        let source = OsFileTypeIcons::with_search_path(vec![dir.path().to_path_buf()], "Hung");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(source.support());
        });

        // RESOLVE_TIMEOUT is 3s; the slack accounts for scheduling on a busy
        // host without weakening the guard — a load that ran on the caller
        // would never answer at all, not merely answer late.
        let outcome = rx.recv_timeout(Duration::from_secs(3) + Duration::from_millis(1500));
        let support = outcome.unwrap_or_else(|_| {
            panic!("support() must be bounded by RESOLVE_TIMEOUT; it never answered")
        });
        assert!(
            !support.is_available(),
            "an index.theme that cannot be read is not a usable theme"
        );
    }
}
