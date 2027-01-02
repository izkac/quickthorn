//! Windows Explorer `IContextMenu` / `IContextMenu2` / `IContextMenu3` host.
//!
//! Runs inside the isolated `--quickthorn-shell-menu-worker` process on a dedicated
//! STA thread (`OleInitialize`). Also exposes direct STA helpers for Windows
//! unit tests and `OsShellMenu::list_items` / `invoke_verb`.

use std::cell::RefCell;
use std::ffi::{c_void, OsString};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{mpsc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, BOOL, HSTRING, PCSTR, PCWSTR, PSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Globalization::{GetACP, WideCharToMultiByte, CP_ACP, CP_UTF8};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Console::{
    GetStdHandle, SetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Ole::{OleFlushClipboard, OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardState, SetKeyboardState, VK_DOWN, VK_LSHIFT, VK_RSHIFT, VK_SHIFT,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, SHBindToObject, SHBindToParent,
    SHGetDesktopFolder, SHParseDisplayName, CMF_CANRENAME, CMF_EXPLORE, CMF_EXTENDEDVERBS,
    CMF_ITEMMENU, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFOEX, GCS_VERBA, GCS_VERBW,
    SEE_MASK_UNICODE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetMenuItemCount, GetMenuItemInfoW, InsertMenuItemW,
    PeekMessageW, PostMessageW, RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TrackPopupMenuEx, TranslateMessage, HMENU, HWND_TOPMOST, MENUITEMINFOW,
    MFT_SEPARATOR, MFT_STRING, MIIM_FTYPE, MIIM_ID, MIIM_STRING, MIIM_SUBMENU, MSG, PM_REMOVE,
    SPI_GETHIGHCONTRAST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPMPARAMS, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TPM_TOPALIGN, WM_DRAWITEM, WM_INITMENUPOPUP, WM_KEYDOWN, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::{
    same_parent_dir, QuickthornDelegatedVerb, QuickthornMenuEntry, ShellMenuAnchor, ShellMenuError,
    ShellMenuItemInfo, ShellMenuOptions, ShellMenuOutcome, ShellMenuTarget, WorkerErrorKind,
    WorkerEvent, WorkerRequest,
};

const CMD_FIRST: u32 = 1;
const CMD_LAST: u32 = 0x7FFF;
const QUICKTHORN_CMD_FIRST: u32 = 0x8000;
const MAX_QUICKTHORN_ITEMS: usize = 64;
const WORKER_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/// Grant foreground-window activation rights to the worker PID before it calls
/// `TrackPopupMenuEx`.
pub(crate) fn allow_set_foreground_window(pid: u32) {
    // SAFETY: Win32 API taking a process ID; failure is non-fatal (best-effort).
    let _ = unsafe { AllowSetForegroundWindow(pid) };
}

/// Owned shell PIDL allocated by `SHParseDisplayName` (`CoTaskMemFree` on drop).
struct Pidl(*mut ITEMIDLIST);

impl Pidl {
    fn parse(path: &Path) -> Result<Self, ShellMenuError> {
        let wide = HSTRING::from(path.as_os_str());
        let mut raw: *mut ITEMIDLIST = ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated UTF-16; `raw` receives a CoTaskMem PIDL.
        unsafe {
            SHParseDisplayName(&wide, None, &mut raw, 0, None).map_err(|err| {
                ShellMenuError::Unavailable(format!(
                    "Windows could not resolve {} for Explorer menu: {err}",
                    path.display()
                ))
            })?;
        }
        if raw.is_null() {
            return Err(ShellMenuError::Unavailable(format!(
                "Windows returned an empty shell item for {}",
                path.display()
            )));
        }
        Ok(Self(raw))
    }

    fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0 as *const ITEMIDLIST
    }
}

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: PIDLs returned by SHParseDisplayName are freed with CoTaskMemFree.
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
        }
    }
}

/// Owned `HMENU` destroyed automatically on drop.
struct OwnedMenu(HMENU);

impl OwnedMenu {
    fn create() -> Result<Self, ShellMenuError> {
        // SAFETY: Creates a fresh popup HMENU with no external invariants.
        let menu = unsafe { CreatePopupMenu() }
            .map_err(|err| ShellMenuError::Unavailable(format!("CreatePopupMenu failed: {err}")))?;
        Ok(Self(menu))
    }
}

impl Drop for OwnedMenu {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreatePopupMenu` and is owned solely by `Self`.
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }
}

/// Owned hidden tool window used to host `TrackPopupMenuEx` and forward
/// `WM_INITMENUPOPUP` / `WM_DRAWITEM` / `WM_MEASUREITEM` / `WM_MENUCHAR`.
struct HiddenWindow(HWND);

impl HiddenWindow {
    fn create() -> Result<Self, ShellMenuError> {
        let class_name = w!("QuickthornShellMenuWorkerWindow");
        // SAFETY: Standard Win32 class registration + hidden popup window creation
        // on the worker's STA thread with no cross-process owner HWND.
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|err| {
                ShellMenuError::Unavailable(format!("GetModuleHandleW failed: {err}"))
            })?;
            let wc = WNDCLASSW {
                lpfnWndProc: Some(menu_wnd_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            // Ignore ERROR_CLASS_ALREADY_EXISTS on repeated calls in the same process.
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class_name,
                w!("Quickthorn Shell Menu"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|err| {
                ShellMenuError::Unavailable(format!("failed to create hidden menu window: {err}"))
            })?;
            Ok(Self(hwnd))
        }
    }

    fn hwnd(&self) -> HWND {
        self.0
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created on this same STA thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
}

/// RAII OLE STA guard: initializes OLE for clipboard + shell COM extensions,
/// flushes clipboard on exit so "Copy as path" survives helper exit.
struct OleStaGuard;

impl OleStaGuard {
    fn init() -> Result<Self, ShellMenuError> {
        // SAFETY: Called once at the entry of a dedicated STA worker thread.
        unsafe {
            OleInitialize(None).map_err(|err| {
                ShellMenuError::Unavailable(format!("OleInitialize failed: {err}"))
            })?;
        }
        Ok(Self)
    }
}

impl Drop for OleStaGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with `OleInitialize` on the same STA thread.
        unsafe {
            let _ = OleFlushClipboard();
            OleUninitialize();
        }
    }
}

#[derive(Clone)]
struct ActiveContextMenu {
    cm2: Option<IContextMenu2>,
    cm3: Option<IContextMenu3>,
}

thread_local! {
    static ACTIVE_MENU: RefCell<Option<ActiveContextMenu>> = const { RefCell::new(None) };
}

struct ActiveMenuGuard;

impl ActiveMenuGuard {
    fn install(cm: &IContextMenu) -> Self {
        let cm3 = cm.cast::<IContextMenu3>().ok();
        let cm2 = cm.cast::<IContextMenu2>().ok();
        ACTIVE_MENU.with(|slot| {
            *slot.borrow_mut() = Some(ActiveContextMenu { cm2, cm3 });
        });
        Self
    }
}

impl Drop for ActiveMenuGuard {
    fn drop(&mut self) {
        ACTIVE_MENU.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }
}

/// Shows the 1×1 tool window at the popup anchor so `SetForegroundWindow` and
/// `TrackPopupMenuEx` can take activation, and always hides it again on drop.
struct PopupWindowGuard(HWND);

impl PopupWindowGuard {
    fn show_at(hwnd: HWND, x: i32, y: i32) -> Self {
        // SAFETY: `hwnd` is owned by this STA thread.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                1,
                1,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
        Self(hwnd)
    }
}

impl Drop for PopupWindowGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is owned by this STA thread.
        unsafe {
            let _ = ShowWindow(self.0, SW_HIDE);
        }
    }
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        // Clone COM pointers and drop the RefCell borrow BEFORE calling into
        // third-party handlers, because WM_INITMENUPOPUP routinely inserts
        // owner-draw items that re-enter menu_wnd_proc with WM_MEASUREITEM.
        let active = ACTIVE_MENU.with(|slot| slot.borrow().clone());
        if let Some(active) = active {
            if let Some(cm3) = &active.cm3 {
                let mut result = LRESULT(0);
                if unsafe { cm3.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result)) }.is_ok() {
                    return result;
                }
            }
            if let Some(cm2) = &active.cm2 {
                if unsafe { cm2.HandleMenuMsg(msg, wparam, lparam) }.is_ok() {
                    return LRESULT(0);
                }
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

struct UxThemeDarkProcs {
    set_mode: Option<extern "system" fn(i32) -> i32>,
    flush_themes: Option<extern "system" fn()>,
}

// Function pointers live in system `uxtheme.dll` for the lifetime of the worker.
unsafe impl Send for UxThemeDarkProcs {}
unsafe impl Sync for UxThemeDarkProcs {}

static UXTHEME_PROCS: OnceLock<UxThemeDarkProcs> = OnceLock::new();

/// True on Windows 10 1903 (build 18362) or newer, where `uxtheme.dll`
/// ordinals 135 (`SetPreferredAppMode`) and 136 (`FlushMenuThemes`) exist.
fn windows_build_supports_dark_menus() -> bool {
    #[repr(C)]
    struct RtlOsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }
    // SAFETY: `RtlGetVersion` is a documented ntdll export taking `RTL_OSVERSIONINFOW`.
    unsafe {
        let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
            return false;
        };
        let Some(proc_fn) = GetProcAddress(ntdll, PCSTR(c"RtlGetVersion".as_ptr() as *const u8))
        else {
            return false;
        };
        let rtl_get_version: extern "system" fn(*mut RtlOsVersionInfoW) -> i32 =
            std::mem::transmute(proc_fn);
        let mut info = RtlOsVersionInfoW {
            dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
            dw_major_version: 0,
            dw_minor_version: 0,
            dw_build_number: 0,
            dw_platform_id: 0,
            sz_csd_version: [0; 128],
        };
        rtl_get_version(&mut info) == 0 && info.dw_build_number >= 18_362
    }
}

/// Apply best-effort dark mode for native popup menus on Windows 10 1903+ / 11,
/// leaving Windows High Contrast completely untouched.
fn apply_best_effort_dark_mode(dark: bool) {
    if is_high_contrast_active() {
        return;
    }
    #[repr(i32)]
    #[allow(dead_code)]
    enum PreferredAppMode {
        Default = 0,
        AllowDark = 1,
        ForceDark = 2,
        ForceLight = 3,
    }
    let procs = UXTHEME_PROCS.get_or_init(|| {
        if !windows_build_supports_dark_menus() {
            return UxThemeDarkProcs {
                set_mode: None,
                flush_themes: None,
            };
        }
        // SAFETY: Loaded once per worker process and guarded by build >= 18362.
        unsafe {
            let Ok(module) = LoadLibraryW(w!("uxtheme.dll")) else {
                return UxThemeDarkProcs {
                    set_mode: None,
                    flush_themes: None,
                };
            };
            let set_mode = GetProcAddress(module, PCSTR(135usize as *const u8))
                .map(|p| std::mem::transmute::<_, extern "system" fn(i32) -> i32>(p));
            let flush_themes = GetProcAddress(module, PCSTR(136usize as *const u8))
                .map(|p| std::mem::transmute::<_, extern "system" fn()>(p));
            UxThemeDarkProcs {
                set_mode,
                flush_themes,
            }
        }
    });
    if let Some(set_mode) = procs.set_mode {
        let mode = if dark {
            PreferredAppMode::ForceDark as i32
        } else {
            PreferredAppMode::ForceLight as i32
        };
        let _ = set_mode(mode);
    }
    if let Some(flush) = procs.flush_themes {
        flush();
    }
}

fn is_high_contrast_active() -> bool {
    #[repr(C)]
    struct HighContrastW {
        cb_size: u32,
        dw_flags: u32,
        lpsz_default_scheme: PWSTR,
    }
    const HCF_HIGHCONTRASTON: u32 = 0x0000_0001;
    let mut hc = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: PWSTR::null(),
    };
    // SAFETY: `hc.cb_size` matches `HIGHCONTRASTW` expected by `SPI_GETHIGHCONTRAST`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cb_size,
            Some(&mut hc as *mut HighContrastW as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && (hc.dw_flags & HCF_HIGHCONTRASTON) != 0
}

/// Duplicate inherited stdin/stdout into private non-inheritable handles and
/// point `STD_INPUT_HANDLE` / `STD_OUTPUT_HANDLE` to `NUL` so third-party shell
/// extensions cannot corrupt the JSON pipe and child tools do not inherit it.
fn isolate_protocol_pipes() -> Result<(File, File), ShellMenuError> {
    // SAFETY: Standard Win32 handle duplication on current process stdio handles.
    unsafe {
        let proc = GetCurrentProcess();
        let raw_in = GetStdHandle(STD_INPUT_HANDLE).map_err(|err| {
            ShellMenuError::Unavailable(format!("GetStdHandle(stdin) failed: {err}"))
        })?;
        let raw_out = GetStdHandle(STD_OUTPUT_HANDLE).map_err(|err| {
            ShellMenuError::Unavailable(format!("GetStdHandle(stdout) failed: {err}"))
        })?;

        let mut priv_in = HANDLE::default();
        DuplicateHandle(
            proc,
            raw_in,
            proc,
            &mut priv_in,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )
        .map_err(|err| {
            ShellMenuError::Unavailable(format!("DuplicateHandle(stdin) failed: {err}"))
        })?;

        let mut priv_out = HANDLE::default();
        if let Err(err) = DuplicateHandle(
            proc,
            raw_out,
            proc,
            &mut priv_out,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        ) {
            let _ = CloseHandle(priv_in);
            return Err(ShellMenuError::Unavailable(format!(
                "DuplicateHandle(stdout) failed: {err}"
            )));
        }

        // Redirect C runtime fds 0/1 and Win32 STD_INPUT/STD_OUTPUT_HANDLE to
        // separate NUL handles so closing the temporary CRT fd never invalidates
        // the handle installed with SetStdHandle. Fail closed on any error so
        // child tools spawned by shell extensions can never inherit our pipe.
        const O_RDONLY: i32 = 0x0000;
        const O_WRONLY: i32 = 0x0001;
        const O_BINARY: i32 = 0x8000;
        extern "C" {
            fn _get_osfhandle(fd: i32) -> isize;
            fn _open_osfhandle(osfhandle: isize, flags: i32) -> i32;
            fn _dup2(fd1: i32, fd2: i32) -> i32;
            fn _close(fd: i32) -> i32;
        }

        let redirect_channel = |std_id,
                                target_fd: i32,
                                write: bool,
                                raw_orig: HANDLE,
                                label: &str|
         -> Result<(), ShellMenuError> {
            let open_nul = || {
                OpenOptions::new()
                    .read(!write)
                    .write(write)
                    .open("NUL")
                    .map_err(|err| {
                        ShellMenuError::Unavailable(format!(
                            "failed to open NUL for {label}: {err}"
                        ))
                    })
            };
            let crt_owned_orig = _get_osfhandle(target_fd) == raw_orig.0 as isize;
            let nul_win32 = open_nul()?;
            let nul_crt = open_nul()?;
            let crt_flags = if write {
                O_WRONLY | O_BINARY
            } else {
                O_RDONLY | O_BINARY
            };
            let raw_crt = nul_crt.into_raw_handle();
            let crt_fd = _open_osfhandle(raw_crt as isize, crt_flags);
            if crt_fd < 0 {
                let _ = CloseHandle(HANDLE(raw_crt));
                return Err(ShellMenuError::Unavailable(format!(
                    "_open_osfhandle(NUL) failed for {label}"
                )));
            }
            let dup_rc = _dup2(crt_fd, target_fd);
            let _ = _close(crt_fd);
            if dup_rc != 0 {
                return Err(ShellMenuError::Unavailable(format!(
                    "_dup2(NUL, {target_fd}) failed for {label}"
                )));
            }
            let nul_win32_h = HANDLE(nul_win32.as_raw_handle());
            SetStdHandle(std_id, nul_win32_h).map_err(|err| {
                ShellMenuError::Unavailable(format!("SetStdHandle({label}) failed: {err}"))
            })?;
            // Win32 standard handle table now owns `nul_win32_h`.
            std::mem::forget(nul_win32);
            // If CRT owned `raw_orig`, `_dup2` already closed it (and Windows may
            // have recycled that handle value); only close `raw_orig` when CRT did
            // not wrap it.
            if !crt_owned_orig && !raw_orig.is_invalid() {
                let _ = CloseHandle(raw_orig);
            }
            Ok(())
        };

        if let Err(err) = redirect_channel(STD_OUTPUT_HANDLE, 1, true, raw_out, "stdout") {
            let _ = CloseHandle(priv_in);
            let _ = CloseHandle(priv_out);
            return Err(err);
        }
        if let Err(err) = redirect_channel(STD_INPUT_HANDLE, 0, false, raw_in, "stdin") {
            let _ = CloseHandle(priv_in);
            let _ = CloseHandle(priv_out);
            return Err(err);
        }

        let in_file = File::from_raw_handle(priv_in.0 as RawHandle);
        let out_file = File::from_raw_handle(priv_out.0 as RawHandle);
        Ok((in_file, out_file))
    }
}

fn write_event(out: &mut File, event: &WorkerEvent) -> bool {
    let Ok(mut line) = serde_json::to_string(event) else {
        return false;
    };
    line.push('\n');
    out.write_all(line.as_bytes()).is_ok() && out.flush().is_ok()
}

fn pump_pending_messages() {
    let mut msg = MSG::default();
    // SAFETY: Standard Win32 message drain on the STA thread.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Worker process main loop (`--quickthorn-shell-menu-worker`).
pub(super) fn run_worker() -> i32 {
    // SAFETY: Best-effort DPI awareness before creating any HWND/HMENU.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let Ok((in_file, mut out_file)) = isolate_protocol_pipes() else {
        return 1;
    };
    let Ok(_ole) = OleStaGuard::init() else {
        let _ = write_event(
            &mut out_file,
            &WorkerEvent::Error {
                kind: WorkerErrorKind::Unavailable,
                message: "OleInitialize failed in shell menu worker".to_owned(),
            },
        );
        return 1;
    };
    let Ok(window) = HiddenWindow::create() else {
        let _ = write_event(
            &mut out_file,
            &WorkerEvent::Error {
                kind: WorkerErrorKind::Unavailable,
                message: "failed to create hidden shell menu window".to_owned(),
            },
        );
        return 1;
    };

    let (tx, rx) = mpsc::channel::<Option<WorkerRequest>>();
    let reader_handle = thread::Builder::new()
        .name("quickthorn-shell-menu-in".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(in_file);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = tx.send(None);
                        break;
                    }
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Ok(req) = serde_json::from_str::<WorkerRequest>(trimmed) {
                            let shutdown = matches!(req, WorkerRequest::Shutdown);
                            if tx.send(Some(req)).is_err() || shutdown {
                                break;
                            }
                        }
                    }
                }
            }
        });
    if reader_handle.is_err() {
        return 1;
    }

    let mut last_activity = Instant::now();
    loop {
        pump_pending_messages();
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Some(WorkerRequest::Shutdown))
            | Ok(None)
            | Err(mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
            Ok(Some(WorkerRequest::ShowPopup {
                target,
                anchor,
                options,
            })) => {
                handle_show_popup(window.hwnd(), &target, anchor, options, &mut out_file);
                last_activity = Instant::now();
            }
            Ok(Some(WorkerRequest::ListItems {
                target,
                extended_verbs,
            })) => {
                match list_items_on_sta(window.hwnd(), &target, extended_verbs) {
                    Ok(items) => {
                        let _ = write_event(&mut out_file, &WorkerEvent::Items { items });
                    }
                    Err(err) => {
                        let _ = write_event(&mut out_file, &error_to_event(err));
                    }
                }
                last_activity = Instant::now();
            }
            Ok(Some(WorkerRequest::InvokeVerb {
                target,
                verb,
                extended_verbs,
            })) => {
                handle_invoke_verb(window.hwnd(), &target, &verb, extended_verbs, &mut out_file);
                last_activity = Instant::now();
            }
            Ok(Some(WorkerRequest::WarmUp)) => {
                handle_warm_up(window.hwnd(), &mut out_file);
                last_activity = Instant::now();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_activity.elapsed() >= WORKER_IDLE_TIMEOUT {
                    break;
                }
            }
        }
    }

    // Flush clipboard before exiting so Copy-as-path data remains available.
    // SAFETY: Running on the STA thread initialized by `OleStaGuard`.
    unsafe {
        let _ = OleFlushClipboard();
    }
    0
}

fn error_to_event(err: ShellMenuError) -> WorkerEvent {
    match err {
        ShellMenuError::Refused(message) => WorkerEvent::Error {
            kind: WorkerErrorKind::Refused,
            message,
        },
        other => WorkerEvent::Error {
            kind: WorkerErrorKind::Unavailable,
            message: other.to_string(),
        },
    }
}

fn handle_warm_up(hwnd: HWND, out: &mut File) {
    // Run one read-only background menu query on the temp directory so Windows
    // loads installed shell-extension DLLs into this warm worker ahead of time.
    let target = ShellMenuTarget::FolderBackground {
        path: std::env::temp_dir(),
    };
    let _ = build_context_menu(hwnd, &target, false);
    let _ = write_event(out, &WorkerEvent::Warmed);
}

/// Prepend Quickthorn-owned quick actions at positions `0..N` of `menu` (followed by
/// a separator) using command IDs starting at `QUICKTHORN_CMD_FIRST`, completely
/// disjoint from the shell's `[CMD_FIRST, CMD_LAST]` range.
fn prepend_quickthorn_menu_items(menu: HMENU, items: &[QuickthornMenuEntry]) -> Vec<String> {
    let mut inserted_ids = Vec::new();
    for entry in items.iter().take(MAX_QUICKTHORN_ITEMS) {
        if entry.id.is_empty() || entry.label.is_empty() {
            continue;
        }
        let pos = inserted_ids.len() as u32;
        let cmd_id = QUICKTHORN_CMD_FIRST + pos;
        let mut wide: Vec<u16> = entry
            .label
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mii = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_FTYPE | MIIM_STRING,
            fType: MFT_STRING,
            wID: cmd_id,
            dwTypeData: PWSTR(wide.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: `menu` is owned by this STA thread and `wide` stays valid across the call.
        let ok = unsafe { InsertMenuItemW(menu, pos, true, &mii).is_ok() };
        if ok {
            inserted_ids.push(entry.id.clone());
        }
    }
    if !inserted_ids.is_empty() {
        let sep = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE,
            fType: MFT_SEPARATOR,
            ..Default::default()
        };
        // SAFETY: `menu` is owned by this STA thread; inserts separator directly below Quickthorn items.
        let _ = unsafe { InsertMenuItemW(menu, inserted_ids.len() as u32, true, &sep) };
    }
    inserted_ids
}

fn handle_show_popup(
    hwnd: HWND,
    target: &ShellMenuTarget,
    anchor: ShellMenuAnchor,
    options: ShellMenuOptions,
    out: &mut File,
) {
    apply_best_effort_dark_mode(options.dark_mode);
    let built = build_context_menu(hwnd, target, options.extended_verbs);
    let (cm, menu, working_dir) = match built {
        Ok(parts) => parts,
        Err(err) => {
            let _ = write_event(out, &error_to_event(err));
            return;
        }
    };
    let quickthorn_item_ids = prepend_quickthorn_menu_items(menu.0, &options.quickthorn_items);

    // Signal construction done BEFORE TrackPopupMenuEx so the host stops its
    // build-timeout watchdog and never kills a menu the user is reading.
    if !write_event(out, &WorkerEvent::Ready) {
        return;
    }

    let _guard = ActiveMenuGuard::install(&cm);
    let _visible = PopupWindowGuard::show_at(hwnd, anchor.x, anchor.y);

    // SAFETY: `hwnd` (now visible at anchor) and `menu.0` belong to this STA thread.
    let cmd_id: u32 = unsafe {
        if !SetForegroundWindow(hwnd).as_bool() {
            // Best-effort retry after yielding messages if foreground handoff lagged.
            pump_pending_messages();
            let _ = SetForegroundWindow(hwnd);
        }
        if options.keyboard {
            // lParam = 1 sets repeat count to 1 so the Win32 menu loop selects the first item.
            let _ = PostMessageW(
                Some(hwnd),
                WM_KEYDOWN,
                WPARAM(VK_DOWN.0 as usize),
                LPARAM(1),
            );
        }
        let tpm_params = anchor.exclude_rect.map(|r| TPMPARAMS {
            cbSize: std::mem::size_of::<TPMPARAMS>() as u32,
            rcExclude: RECT {
                left: r[0],
                top: r[1],
                right: r[2],
                bottom: r[3],
            },
        });
        let params_opt = tpm_params.as_ref().map(|p| p as *const TPMPARAMS);
        let mut flags = (TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN).0;
        if !options.right_button_held {
            flags |= TPM_RIGHTBUTTON.0;
        }
        // With TPM_RETURNCMD, TrackPopupMenuEx returns the selected menu item ID
        // directly in the BOOL wrapper's inner i32 (0 when cancelled).
        let raw: BOOL = TrackPopupMenuEx(menu.0, flags, anchor.x, anchor.y, hwnd, params_opt);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        raw.0 as u32
    };
    drop(_visible);

    if cmd_id >= QUICKTHORN_CMD_FIRST {
        let idx = (cmd_id - QUICKTHORN_CMD_FIRST) as usize;
        let outcome = match quickthorn_item_ids.get(idx) {
            Some(id) => ShellMenuOutcome::QuickthornAction { id: id.clone() },
            None => ShellMenuOutcome::Cancelled,
        };
        let _ = write_event(out, &WorkerEvent::PopupDone { outcome });
        return;
    }

    if !(CMD_FIRST..=CMD_LAST).contains(&cmd_id) {
        let _ = write_event(
            out,
            &WorkerEvent::PopupDone {
                outcome: ShellMenuOutcome::Cancelled,
            },
        );
        return;
    }

    let offset = cmd_id - CMD_FIRST;
    let verb = get_command_verb(&cm, offset);
    if let Some(delegated) = verb
        .as_deref()
        .and_then(QuickthornDelegatedVerb::from_canonical_verb)
    {
        let _ = write_event(
            out,
            &WorkerEvent::PopupDone {
                outcome: ShellMenuOutcome::DelegateToQuickthorn { verb: delegated },
            },
        );
        return;
    }

    if !write_event(out, &WorkerEvent::Invoking) {
        return;
    }
    match invoke_command_by_offset(&cm, hwnd, offset, &working_dir, Some(anchor)) {
        Ok(()) => {
            pump_pending_messages();
            // SAFETY: STA thread initialized with OleInitialize.
            unsafe {
                let _ = OleFlushClipboard();
            }
            let _ = write_event(
                out,
                &WorkerEvent::PopupDone {
                    outcome: ShellMenuOutcome::Invoked { verb },
                },
            );
        }
        Err(err) => {
            let _ = write_event(out, &error_to_event(err));
        }
    }
}

fn handle_invoke_verb(
    hwnd: HWND,
    target: &ShellMenuTarget,
    verb: &str,
    extended_verbs: bool,
    out: &mut File,
) {
    let built = build_context_menu(hwnd, target, extended_verbs);
    let (cm, menu, working_dir) = match built {
        Ok(parts) => parts,
        Err(err) => {
            let _ = write_event(out, &error_to_event(err));
            return;
        }
    };
    let Some(offset) = find_verb_offset(&cm, menu.0, verb) else {
        let _ = write_event(
            out,
            &WorkerEvent::Error {
                kind: WorkerErrorKind::Unavailable,
                message: format!("shell menu verb '{verb}' was not found for this target"),
            },
        );
        return;
    };
    if !write_event(out, &WorkerEvent::Invoking) {
        return;
    }
    match invoke_command_by_offset(&cm, hwnd, offset, &working_dir, None) {
        Ok(()) => {
            pump_pending_messages();
            unsafe {
                let _ = OleFlushClipboard();
            }
            let _ = write_event(
                out,
                &WorkerEvent::PopupDone {
                    outcome: ShellMenuOutcome::Invoked {
                        verb: Some(verb.to_owned()),
                    },
                },
            );
        }
        Err(err) => {
            let _ = write_event(out, &error_to_event(err));
        }
    }
}

/// Build an `IContextMenu` and populate an `HMENU` for `target`.
fn build_context_menu(
    hwnd: HWND,
    target: &ShellMenuTarget,
    extended_verbs: bool,
) -> Result<(IContextMenu, OwnedMenu, PathBuf), ShellMenuError> {
    let (cm, working_dir) = match target {
        ShellMenuTarget::Items { paths } => {
            if paths.is_empty() {
                return Err(ShellMenuError::Refused(
                    "no items are chosen for the system menu".to_owned(),
                ));
            }
            let mut pidls = Vec::with_capacity(paths.len());
            for path in paths {
                pidls.push(Pidl::parse(path)?);
            }
            let first_parent = paths[0].parent();
            let all_same_parent = match first_parent {
                Some(expected) => paths
                    .iter()
                    .skip(1)
                    .all(|p| p.parent().is_some_and(|dir| same_parent_dir(expected, dir))),
                None => false,
            };
            let cm: IContextMenu = if all_same_parent {
                let mut first_child: *mut ITEMIDLIST = ptr::null_mut();
                // SAFETY: `pidls[0]` is a valid absolute PIDL; `SHBindToParent` returns
                // the parent `IShellFolder` and a pointer to the last ID within `pidls[0]`.
                let parent_folder: IShellFolder = unsafe {
                    SHBindToParent(pidls[0].as_ptr(), Some(&mut first_child)).map_err(|err| {
                        ShellMenuError::Unavailable(format!(
                            "SHBindToParent failed for {}: {err}",
                            paths[0].display()
                        ))
                    })?
                };
                let mut child_ptrs: Vec<*const ITEMIDLIST> = Vec::with_capacity(pidls.len());
                for pidl in &pidls {
                    child_ptrs.push(il_find_last_id(pidl.as_ptr()));
                }
                // SAFETY: Every pointer in `child_ptrs` points into a live PIDL in `pidls`
                // sharing `parent_folder` as parent.
                unsafe {
                    parent_folder
                        .GetUIObjectOf::<IContextMenu>(hwnd, &child_ptrs, None)
                        .map_err(|err| {
                            ShellMenuError::Unavailable(format!(
                                "Windows Explorer menu could not be created for these items: {err}"
                            ))
                        })?
                }
            } else {
                // Multi-folder selection (e.g. Find results): bind via the Desktop
                // shell folder using full absolute PIDLs.
                // SAFETY: `SHGetDesktopFolder` returns the root `IShellFolder` on this STA.
                let desktop: IShellFolder = unsafe {
                    SHGetDesktopFolder().map_err(|err| {
                        ShellMenuError::Unavailable(format!("SHGetDesktopFolder failed: {err}"))
                    })?
                };
                let abs_ptrs: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| p.as_ptr()).collect();
                // SAFETY: Every pointer in `abs_ptrs` is a live absolute PIDL in `pidls`.
                unsafe {
                    desktop
                        .GetUIObjectOf::<IContextMenu>(hwnd, &abs_ptrs, None)
                        .map_err(|err| {
                            ShellMenuError::Unavailable(format!(
                                "Windows Explorer menu could not be created across multiple folders: {err}"
                            ))
                        })?
                }
            };
            let dir = paths[0]
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| paths[0].clone());
            (cm, dir)
        }
        ShellMenuTarget::FolderBackground { path } => {
            let pidl = Pidl::parse(path)?;
            // SAFETY: `pidl` is a valid absolute PIDL for the directory.
            let folder: IShellFolder = unsafe {
                SHBindToObject(None, pidl.as_ptr(), None).map_err(|err| {
                    ShellMenuError::Unavailable(format!(
                        "SHBindToObject failed for {}: {err}",
                        path.display()
                    ))
                })?
            };
            // SAFETY: `CreateViewObject` requests the folder background `IContextMenu`.
            let cm: IContextMenu = unsafe {
                folder.CreateViewObject(hwnd).map_err(|err| {
                    ShellMenuError::Unavailable(format!(
                        "Windows Explorer background menu could not be created for {}: {err}",
                        path.display()
                    ))
                })?
            };
            (cm, path.clone())
        }
    };

    let menu = OwnedMenu::create()?;
    let base_flags = match target {
        ShellMenuTarget::Items { .. } => CMF_NORMAL | CMF_EXPLORE | CMF_ITEMMENU | CMF_CANRENAME,
        ShellMenuTarget::FolderBackground { .. } => CMF_NORMAL | CMF_EXPLORE,
    };
    let flags = base_flags | if extended_verbs { CMF_EXTENDEDVERBS } else { 0 };
    // SAFETY: `menu.0` is a freshly created HMENU; command IDs occupy [CMD_FIRST, CMD_LAST].
    unsafe {
        cm.QueryContextMenu(menu.0, 0, CMD_FIRST, CMD_LAST, flags)
            .ok()
            .map_err(|err| {
                ShellMenuError::Unavailable(format!("QueryContextMenu failed: {err}"))
            })?;
    }
    Ok((cm, menu, working_dir))
}

/// Walk an `ITEMIDLIST` chain and return a pointer to its last `SHITEMID`
/// (equivalent to Win32 `ILFindLastID`).
fn il_find_last_id(mut pidl: *const ITEMIDLIST) -> *const ITEMIDLIST {
    if pidl.is_null() {
        return pidl;
    }
    let mut last = pidl;
    // SAFETY: Valid `ITEMIDLIST` chains are terminated by a zero `cb` length.
    unsafe {
        while (*pidl).mkid.cb != 0 {
            last = pidl;
            pidl = (pidl as *const u8).add((*pidl).mkid.cb as usize) as *const ITEMIDLIST;
        }
    }
    last
}

fn get_command_verb(cm: &IContextMenu, offset: u32) -> Option<String> {
    let mut ansi_buf = [0u8; 256];
    // SAFETY: Buffer is writable for 256 bytes; `GCS_VERBA` writes a NUL-terminated ASCII verb.
    let ansi_ok = unsafe {
        cm.GetCommandString(
            offset as usize,
            GCS_VERBA,
            None,
            PSTR(ansi_buf.as_mut_ptr()),
            ansi_buf.len() as u32,
        )
    }
    .is_ok();
    if ansi_ok {
        let len = ansi_buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(ansi_buf.len());
        if len > 0 {
            let text = String::from_utf8_lossy(&ansi_buf[..len]).trim().to_owned();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }

    let mut wide_buf = [0u16; 256];
    // SAFETY: Buffer is writable for 256 u16s; `GCS_VERBW` writes a NUL-terminated UTF-16 verb.
    let wide_ok = unsafe {
        cm.GetCommandString(
            offset as usize,
            GCS_VERBW,
            None,
            PSTR(wide_buf.as_mut_ptr() as *mut u8),
            wide_buf.len() as u32,
        )
    }
    .is_ok();
    if wide_ok {
        let len = wide_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(wide_buf.len());
        if len > 0 {
            let text = OsString::from_wide(&wide_buf[..len])
                .to_string_lossy()
                .trim()
                .to_owned();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

/// Clear Shift in this worker thread's keyboard state table immediately before
/// `InvokeCommand` so shell handlers calling `GetKeyState(VK_SHIFT)` on this
/// thread do not treat a held Shift (e.g. from `Shift+Right-click`) as
/// permanent-delete or another Shift-modified action.
fn clear_worker_shift_state() {
    let mut state = [0u8; 256];
    // SAFETY: `state` is a 256-byte virtual-key state table per Win32 docs.
    unsafe {
        if GetKeyboardState(&mut state).is_ok() {
            state[VK_SHIFT.0 as usize] &= !0x80;
            state[VK_LSHIFT.0 as usize] &= !0x80;
            state[VK_RSHIFT.0 as usize] &= !0x80;
            let _ = SetKeyboardState(&state);
        }
    }
}

/// Convert UTF-16 `wide` (including trailing NUL) to the active Windows ANSI
/// code page (`CP_ACP`) for `CMINVOKECOMMANDINFOEX::lpDirectory`. Returns `None`
/// on conversion failure or if any character required a lossy default-char
/// substitution so `lpDirectory` stays NULL while `lpDirectoryW` carries the
/// lossless Unicode path.
fn wide_to_acp_nul(wide_with_nul: &[u16]) -> Option<Vec<u8>> {
    // SAFETY: `wide_with_nul` is NUL-terminated UTF-16; two-pass Win32 ACP conversion.
    unsafe {
        let is_utf8_acp = GetACP() == CP_UTF8;
        let mut used_default = BOOL(0);
        let used_default_ptr = if is_utf8_acp {
            None
        } else {
            Some(&mut used_default as *mut BOOL)
        };
        let needed = WideCharToMultiByte(
            CP_ACP,
            0,
            wide_with_nul,
            None,
            PCSTR::null(),
            used_default_ptr,
        );
        if needed <= 0 || (!is_utf8_acp && used_default.as_bool()) {
            return None;
        }
        used_default = BOOL(0);
        let mut buf = vec![0u8; needed as usize];
        let written = WideCharToMultiByte(
            CP_ACP,
            0,
            wide_with_nul,
            Some(&mut buf),
            PCSTR::null(),
            used_default_ptr,
        );
        if written <= 0 || (!is_utf8_acp && used_default.as_bool()) {
            return None;
        }
        buf.truncate(written as usize);
        if !buf.ends_with(&[0]) {
            buf.push(0);
        }
        Some(buf)
    }
}

fn invoke_command_by_offset(
    cm: &IContextMenu,
    hwnd: HWND,
    offset: u32,
    working_dir: &Path,
    anchor: Option<ShellMenuAnchor>,
) -> Result<(), ShellMenuError> {
    clear_worker_shift_state();
    let dir_wide: Vec<u16> = working_dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dir_ansi = wide_to_acp_nul(&dir_wide);
    let lp_directory = dir_ansi
        .as_ref()
        .map(|buf| PCSTR(buf.as_ptr()))
        .unwrap_or(PCSTR::null());
    let mut f_mask = SEE_MASK_UNICODE;
    let pt_invoke = match anchor {
        Some(a) => {
            f_mask |= CMIC_MASK_PTINVOKE;
            POINT { x: a.x, y: a.y }
        }
        None => POINT::default(),
    };
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: f_mask,
        hwnd,
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectory: lp_directory,
        lpDirectoryW: PCWSTR(dir_wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: pt_invoke,
        ..Default::default()
    };
    // SAFETY: `info` is valid for the duration of `InvokeCommand` and `cbSize`
    // matches `CMINVOKECOMMANDINFOEX`; `dir_wide`/`dir_ansi` outlive the call.
    unsafe {
        cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const _)
            .map_err(|err| {
                ShellMenuError::Unavailable(format!("Explorer menu command failed: {err}"))
            })
    }
}

fn list_items_on_sta(
    hwnd: HWND,
    target: &ShellMenuTarget,
    extended_verbs: bool,
) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError> {
    let (cm, menu, _dir) = build_context_menu(hwnd, target, extended_verbs)?;
    // SAFETY: `menu.0` is an owned HMENU populated by `QueryContextMenu`.
    let count = unsafe { GetMenuItemCount(Some(menu.0)) };
    if count <= 0 {
        return Ok(Vec::new());
    }
    let mut items = Vec::with_capacity(count as usize);
    for pos in 0..(count as u32) {
        let mut label_buf = [0u16; 256];
        let mut info = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_FTYPE | MIIM_STRING | MIIM_SUBMENU,
            dwTypeData: PWSTR(label_buf.as_mut_ptr()),
            cch: label_buf.len() as u32,
            ..Default::default()
        };
        // SAFETY: `info.dwTypeData` points to a 256-u16 stack buffer matching `info.cch`.
        if unsafe { GetMenuItemInfoW(menu.0, pos, true, &mut info) }.is_err() {
            continue;
        }
        if (info.fType.0 & MFT_SEPARATOR.0) != 0 {
            continue;
        }
        let len = (info.cch as usize).min(label_buf.len());
        let label = OsString::from_wide(&label_buf[..len])
            .to_string_lossy()
            .replace('&', "")
            .trim()
            .to_owned();
        let is_submenu = !info.hSubMenu.is_invalid();
        let verb = if info.wID >= CMD_FIRST && info.wID <= CMD_LAST {
            get_command_verb(&cm, info.wID - CMD_FIRST)
        } else {
            None
        };
        items.push(ShellMenuItemInfo {
            id: info.wID,
            label,
            verb,
            is_submenu,
        });
    }
    Ok(items)
}

fn find_verb_offset(cm: &IContextMenu, hmenu: HMENU, wanted: &str) -> Option<u32> {
    // SAFETY: `hmenu` is an owned popup menu populated by `QueryContextMenu`.
    let count = unsafe { GetMenuItemCount(Some(hmenu)) };
    if count <= 0 {
        return None;
    }
    for pos in 0..(count as u32) {
        let mut info = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_FTYPE,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(hmenu, pos, true, &mut info) }.is_err() {
            continue;
        }
        if (info.fType.0 & MFT_SEPARATOR.0) != 0 {
            continue;
        }
        if info.wID >= CMD_FIRST && info.wID <= CMD_LAST {
            let offset = info.wID - CMD_FIRST;
            if let Some(verb) = get_command_verb(cm, offset) {
                if verb.eq_ignore_ascii_case(wanted) {
                    return Some(offset);
                }
            }
        }
    }
    None
}

/// Test-only direct STA helper so unit tests can inspect real Windows menus
/// without spawning the test binary as a worker process.
///
/// All callers share one thread that is never shut down, as in the worker. Shutting
/// OLE down lets Windows unload menu add-ons that may still be running their own
/// threads, which would crash the whole test process.
#[cfg(test)]
fn list_items_direct(
    target: &ShellMenuTarget,
    extended_verbs: bool,
) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError> {
    type Reply = Result<Vec<ShellMenuItemInfo>, ShellMenuError>;
    type Job = (ShellMenuTarget, bool, mpsc::Sender<Reply>);
    static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

    let gone = || ShellMenuError::Unavailable("the shell menu STA thread ended".to_owned());
    let jobs = JOBS.get_or_init(|| {
        let (jobs, incoming) = mpsc::channel::<Job>();
        thread::spawn(move || {
            let _ole = OleStaGuard::init().expect("start OLE");
            let window = HiddenWindow::create().expect("create the hidden menu window");
            loop {
                pump_pending_messages();
                match incoming.recv_timeout(Duration::from_millis(100)) {
                    Ok((target, extended_verbs, reply)) => {
                        let _ =
                            reply.send(list_items_on_sta(window.hwnd(), &target, extended_verbs));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        jobs
    });
    let (reply, answer) = mpsc::channel();
    jobs.send((target.clone(), extended_verbs, reply))
        .map_err(|_| gone())?;
    answer.recv().map_err(|_| gone())?
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use windows::core::{implement, ComObject, HRESULT};
    use windows::Win32::UI::Shell::{
        IContextMenu2_Impl, IContextMenu3_Impl, IContextMenu_Impl, CMINVOKECOMMANDINFO,
    };
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    use super::*;
    use crate::shell_menu::ShellMenuRequest;

    #[implement(IContextMenu, IContextMenu2, IContextMenu3)]
    struct ReentrantMenu {
        hwnd: HWND,
        init_calls: Arc<AtomicUsize>,
        measure_calls: Arc<AtomicUsize>,
    }

    impl IContextMenu_Impl for ReentrantMenu_Impl {
        fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
            HRESULT(0)
        }
        fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> windows::core::Result<()> {
            Ok(())
        }
        fn GetCommandString(
            &self,
            _: usize,
            _: u32,
            _: *const u32,
            _: PSTR,
            _: u32,
        ) -> windows::core::Result<()> {
            Ok(())
        }
    }

    impl IContextMenu2_Impl for ReentrantMenu_Impl {
        fn HandleMenuMsg(&self, _: u32, _: WPARAM, _: LPARAM) -> windows::core::Result<()> {
            Ok(())
        }
    }

    impl IContextMenu3_Impl for ReentrantMenu_Impl {
        fn HandleMenuMsg2(
            &self,
            umsg: u32,
            _: WPARAM,
            _: LPARAM,
            plresult: *mut LRESULT,
        ) -> windows::core::Result<()> {
            if umsg == WM_INITMENUPOPUP {
                self.init_calls.fetch_add(1, Ordering::SeqCst);
                // Simulate an extension inserting owner-draw items that synchronously
                // send WM_MEASUREITEM back into menu_wnd_proc while WM_INITMENUPOPUP is active.
                unsafe {
                    let _ =
                        SendMessageW(self.hwnd, WM_MEASUREITEM, Some(WPARAM(0)), Some(LPARAM(0)));
                }
                if !plresult.is_null() {
                    unsafe { *plresult = LRESULT(1) };
                }
                return Ok(());
            }
            if umsg == WM_MEASUREITEM {
                self.measure_calls.fetch_add(1, Ordering::SeqCst);
                if !plresult.is_null() {
                    unsafe { *plresult = LRESULT(42) };
                }
                return Ok(());
            }
            Ok(())
        }
    }

    #[test]
    fn reentrant_wm_measureitem_inside_wm_initmenupopup_does_not_panic() {
        let init_calls = Arc::new(AtomicUsize::new(0));
        let measure_calls = Arc::new(AtomicUsize::new(0));
        let init_c = Arc::clone(&init_calls);
        let measure_c = Arc::clone(&measure_calls);

        thread::spawn(move || {
            let _ole = OleStaGuard::init().expect("ole");
            let window = HiddenWindow::create().expect("window");
            let fake = ComObject::new(ReentrantMenu {
                hwnd: window.hwnd(),
                init_calls: init_c,
                measure_calls: measure_c,
            });
            let cm: IContextMenu = fake.to_interface();
            let _guard = ActiveMenuGuard::install(&cm);
            let res = unsafe {
                SendMessageW(
                    window.hwnd(),
                    WM_INITMENUPOPUP,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                )
            };
            assert_eq!(res, LRESULT(1));
        })
        .join()
        .expect("reentrant wndproc thread must not panic");

        assert_eq!(init_calls.load(Ordering::SeqCst), 1);
        assert_eq!(measure_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn real_windows_file_menu_lists_items_and_standard_verbs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("probe.txt");
        std::fs::write(&file, "hello").expect("write probe file");

        let req = ShellMenuRequest::items(vec![file]).expect("valid request");
        let items = list_items_direct(req.target(), false).expect("list items for real local file");
        assert!(
            !items.is_empty(),
            "real Windows file menu must return top-level items"
        );
        assert!(
            items.iter().any(|item| item
                .verb
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case("properties"))),
            "expected canonical 'properties' verb in items: {items:?}"
        );
        assert!(
            items.iter().any(|item| item
                .verb
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case("rename"))),
            "expected canonical 'rename' verb with CMF_CANRENAME: {items:?}"
        );
    }

    #[test]
    fn wide_to_acp_nul_rejects_lossy_substitution_when_acp_is_not_utf8() {
        let ascii: Vec<u16> = "C:\\work\\alpha"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let converted = wide_to_acp_nul(&ascii).expect("ASCII must convert losslessly");
        assert_eq!(converted, b"C:\\work\\alpha\0");

        let unicode_only: Vec<u16> = "C:\\work\\\u{2603}"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Read-only Win32 query for the active ANSI code page.
        let is_utf8 = unsafe { GetACP() == CP_UTF8 };
        if is_utf8 {
            let utf8 = wide_to_acp_nul(&unicode_only).expect("UTF-8 ACP converts losslessly");
            assert_eq!(utf8, "C:\\work\\\u{2603}\0".as_bytes());
        } else {
            assert!(
                wide_to_acp_nul(&unicode_only).is_none(),
                "lossy CP_ACP conversion must return None so lpDirectory stays NULL"
            );
        }
    }

    #[test]
    fn clear_worker_shift_state_clears_shift_bits_on_calling_thread() {
        thread::spawn(|| {
            let mut state = [0u8; 256];
            // SAFETY: 256-byte virtual-key table on a dedicated test thread.
            unsafe {
                GetKeyboardState(&mut state).expect("GetKeyboardState");
                state[VK_SHIFT.0 as usize] |= 0x80;
                state[VK_LSHIFT.0 as usize] |= 0x80;
                state[VK_RSHIFT.0 as usize] |= 0x80;
                SetKeyboardState(&state).expect("SetKeyboardState");
            }
            clear_worker_shift_state();
            let mut after = [0u8; 256];
            // SAFETY: 256-byte virtual-key table on the same test thread.
            unsafe {
                GetKeyboardState(&mut after).expect("GetKeyboardState after");
            }
            assert_eq!(after[VK_SHIFT.0 as usize] & 0x80, 0);
            assert_eq!(after[VK_LSHIFT.0 as usize] & 0x80, 0);
            assert_eq!(after[VK_RSHIFT.0 as usize] & 0x80, 0);
        })
        .join()
        .expect("shift-state test thread must not panic");
    }

    #[test]
    fn prepend_quickthorn_menu_items_places_entries_above_shell_items_with_disjoint_ids() {
        let menu = OwnedMenu::create().expect("create menu");
        let mut shell_label: Vec<u16> = "ShellItem\0".encode_utf16().collect();
        let shell_mii = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_FTYPE | MIIM_STRING,
            fType: MFT_STRING,
            wID: CMD_FIRST,
            dwTypeData: PWSTR(shell_label.as_mut_ptr()),
            ..Default::default()
        };
        unsafe {
            InsertMenuItemW(menu.0, 0, true, &shell_mii).expect("insert shell item");
        }

        let ids = prepend_quickthorn_menu_items(
            menu.0,
            &[
                QuickthornMenuEntry {
                    id: "view.open".to_owned(),
                    label: "View\tF3".to_owned(),
                },
                QuickthornMenuEntry {
                    id: "file.copy".to_owned(),
                    label: "Copy to Other Pane...\tF5".to_owned(),
                },
            ],
        );
        assert_eq!(ids, vec!["view.open", "file.copy"]);
        let count = unsafe { GetMenuItemCount(Some(menu.0)) };
        assert_eq!(count, 4, "2 Quickthorn items + 1 separator + 1 shell item");

        let read_item = |pos: u32| {
            let mut mii = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_ID | MIIM_FTYPE,
                ..Default::default()
            };
            unsafe {
                GetMenuItemInfoW(menu.0, pos, true, &mut mii).expect("GetMenuItemInfoW");
            }
            (mii.wID, mii.fType)
        };
        assert_eq!(read_item(0).0, QUICKTHORN_CMD_FIRST);
        assert_eq!(read_item(1).0, QUICKTHORN_CMD_FIRST + 1);
        assert_ne!(read_item(2).1 & MFT_SEPARATOR, Default::default());
        assert_eq!(read_item(3).0, CMD_FIRST);
    }

    #[test]
    fn real_windows_multi_folder_menu_lists_items() {
        let dir_a = tempfile::tempdir().expect("tempdir a");
        let dir_b = tempfile::tempdir().expect("tempdir b");
        let file_a = dir_a.path().join("alpha.txt");
        let file_b = dir_b.path().join("beta.txt");
        std::fs::write(&file_a, "a").expect("write a");
        std::fs::write(&file_b, "b").expect("write b");

        let req = ShellMenuRequest::items(vec![file_a, file_b]).expect("valid multi-folder req");
        let items = list_items_direct(req.target(), false)
            .expect("list items across two folders via Desktop IShellFolder");
        assert!(
            !items.is_empty(),
            "real Windows multi-folder shell menu must return top-level items"
        );
    }

    #[test]
    fn real_windows_folder_background_menu_lists_items() {
        let dir = tempfile::tempdir().expect("tempdir");
        let req = ShellMenuRequest::folder_background(dir.path().to_path_buf())
            .expect("valid folder background request");
        let items =
            list_items_direct(req.target(), false).expect("list items for real folder background");
        assert!(
            !items.is_empty(),
            "real Windows folder background menu must return top-level items"
        );
    }
}
