//! The few Win32 calls std has no word for: the system code page, short
//! (8.3) names, drive labels, known folders, junctions, Start menu
//! shortcuts, the kit's hidden process, the window and the Open dialog.

use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Globalization::{CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, WideCharToMultiByte};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FindClose, FindFirstFileW, GetLogicalDrives, GetShortPathNameW, GetVolumeInformationW, WIN32_FIND_DATAW,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows::core::{BOOL, GUID, PCSTR, PCWSTR};

/// NUL-terminated UTF-16 for a W call.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Bytes in the system code page, as an ANSI program (the game's fopen) reads them.
pub fn acp_to_string(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    // SAFETY: the first call only measures; the second writes at most n units.
    let n = unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None) };
    let mut w = vec![0u16; n.max(0) as usize];
    unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut w)) };
    String::from_utf16_lossy(&w)
}

/// The path in the system code page, or None when a letter is not there.
fn to_acp(path: &Path) -> Option<Vec<u8>> {
    const WC_NO_BEST_FIT_CHARS: u32 = 0x400;
    let w: Vec<u16> = path.as_os_str().encode_wide().collect();
    if w.is_empty() {
        return Some(Vec::new());
    }
    let mut lossy = BOOL(0);
    // SAFETY: measure, then write into a buffer of that size; `lossy` outlives the call.
    let n = unsafe { WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, None, PCSTR::null(), Some(&mut lossy)) };
    if n <= 0 || lossy.as_bool() {
        return None;
    }
    let mut out = vec![0u8; n as usize];
    unsafe { WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, Some(&mut out), PCSTR::null(), None) };
    Some(out)
}

/// A path a C program opening files in the system code page can open: the
/// code page when every letter is there, else the folder's short (ASCII) name
/// and the file's, else the path in UTF-8.
pub fn c_path(path: &Path) -> Vec<u8> {
    if let Some(b) = to_acp(path) {
        return b;
    }
    let utf8 = path.to_string_lossy().into_owned().into_bytes();
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return utf8 };
    let mut buf = vec![0u16; 1040];
    // SAFETY: NUL-terminated input; the output buffer's length is passed.
    let k = unsafe { GetShortPathNameW(PCWSTR(wide(dir).as_ptr()), Some(&mut buf)) } as usize;
    if k == 0 || k >= buf.len() || buf[..k].iter().any(|&c| c > 0x7F) {
        return utf8;
    }
    let mut out: Vec<u8> = buf[..k].iter().map(|&c| c as u8).collect();
    out.push(b'\\');
    out.extend_from_slice(name.to_string_lossy().as_bytes());
    out
}

/// Drive letters with a disc, a partition or a mount behind them (bit 0 = A:).
pub fn logical_drives() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetLogicalDrives() }
}

pub fn volume_label(root: &str) -> String {
    let mut label = vec![0u16; 261];
    // SAFETY: NUL-terminated root; the label buffer's length is passed.
    let ok = unsafe { GetVolumeInformationW(PCWSTR(wide(root).as_ptr()), Some(&mut label), None, None, None, None) };
    if ok.is_err() {
        return String::new();
    }
    let n = label.iter().position(|&c| c == 0).unwrap_or(label.len());
    String::from_utf16_lossy(&label[..n])
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is copied, then freed with the allocator that made it.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(p.as_wide()));
        CoTaskMemFree(Some(p.0 as *const _));
        Some(path)
    }
}

/// A junction (mount point) at `link` pointing at `target`; `link` must not exist.
pub fn make_junction(link: &Path, target: &Path) -> bool {
    let Ok(target) = std::path::absolute(target) else { return false };
    let t = target.to_string_lossy();
    let t = t.trim_end_matches('\\');
    let sub: Vec<u16> = format!("\\??\\{t}").encode_utf16().collect();
    let print: Vec<u16> = t.encode_utf16().collect();
    if std::fs::create_dir(link).is_err() {
        return false;
    }
    // REPARSE_DATA_BUFFER, mount point: tag, data length, reserved, then the
    // substitute and print names' offsets and lengths (bytes), then both names
    // NUL-terminated.
    let (sub_len, print_len) = (sub.len() * 2, print.len() * 2);
    let data_len = 8 + sub_len + 2 + print_len + 2;
    let mut buf = Vec::with_capacity(8 + data_len);
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend_from_slice(&(data_len as u16).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    for v in [0, sub_len, sub_len + 2, print_len] {
        buf.extend_from_slice(&(v as u16).to_le_bytes());
    }
    for c in sub.iter().chain(&[0]).chain(&print).chain(&[0]) {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    let set = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
        .open(link)
        .is_ok_and(|dir| {
            let mut got = 0u32;
            // SAFETY: the handle lives as long as `dir`; the input buffer's length is passed.
            unsafe {
                DeviceIoControl(
                    HANDLE(dir.as_raw_handle()),
                    FSCTL_SET_REPARSE_POINT,
                    Some(buf.as_ptr().cast()),
                    buf.len() as u32,
                    None,
                    0,
                    Some(&mut got),
                    None,
                )
            }
            .is_ok()
        });
    if !set {
        let _ = std::fs::remove_dir(link);
    }
    set
}

pub fn is_junction(path: &Path) -> bool {
    let mut d = WIN32_FIND_DATAW::default();
    let p = wide(path.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']));
    // SAFETY: NUL-terminated path; `d` outlives the call; the handle is closed.
    unsafe {
        let Ok(h) = FindFirstFileW(PCWSTR(p.as_ptr()), &mut d) else { return false };
        let _ = FindClose(h);
    }
    let dir_link = FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0;
    d.dwFileAttributes & dir_link == dir_link && d.dwReserved0 == IO_REPARSE_TAG_MOUNT_POINT
}

/// Removes the link only; what it points at stays.
pub fn remove_junction(path: &Path) -> bool {
    is_junction(path) && std::fs::remove_dir(path).is_ok()
}

/// `<dir>\<name>.lnk` starting `exe` in `work_dir`, with the exe's icon.
pub fn make_shortcut(lnk: &Path, exe: &Path, work_dir: &Path, description: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface as _;
    // SAFETY: COM calls on this thread with NUL-terminated strings that outlive
    // each call. CoInitializeEx may report the thread already initialized: fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        sl.SetPath(PCWSTR(wide(exe).as_ptr()))?;
        sl.SetWorkingDirectory(PCWSTR(wide(work_dir).as_ptr()))?;
        sl.SetIconLocation(PCWSTR(wide(exe).as_ptr()), 0)?;
        sl.SetDescription(PCWSTR(wide(description).as_ptr()))?;
        sl.cast::<IPersistFile>()?.Save(PCWSTR(wide(lnk).as_ptr()), true)
    }
}

// ---- the kit's process, the window, the file dialog ---------------------------------

/// A program run with no window, in a job that ends it and everything it
/// started (the kit's compilers) on `stop` or when the launcher closes.
pub struct HiddenProcess {
    process: HANDLE,
    job: HANDLE,
}

impl HiddenProcess {
    /// `args` go after the quoted program on the command line, as written.
    pub fn start(exe: &Path, args: &str, dir: &Path) -> windows::core::Result<HiddenProcess> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        use windows::Win32::System::Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
            TerminateProcess,
        };
        let mut cmd = wide(format!("\"{}\" {args}", exe.display()));
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        // SAFETY: plain Win32 calls; every handle made here is closed on each
        // path or kept in the result, which closes it on drop.
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null())?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let limits_ptr = std::ptr::from_ref(&limits).cast();
            let started = SetInformationJobObject(job, JobObjectExtendedLimitInformation, limits_ptr, size_of_val(&limits) as u32)
                .and_then(|()| {
                    // suspended until it is in the job, so nothing it starts escapes it
                    CreateProcessW(
                        PCWSTR(wide(exe).as_ptr()),
                        Some(windows::core::PWSTR(cmd.as_mut_ptr())),
                        None,
                        None,
                        false,
                        CREATE_NO_WINDOW | CREATE_SUSPENDED,
                        None,
                        PCWSTR(wide(dir).as_ptr()),
                        &si,
                        &mut pi,
                    )
                });
            if let Err(e) = started {
                let _ = CloseHandle(job);
                return Err(e);
            }
            if let Err(e) = AssignProcessToJobObject(job, pi.hProcess) {
                let _ = TerminateProcess(pi.hProcess, 1);
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
                let _ = CloseHandle(job);
                return Err(e);
            }
            ResumeThread(pi.hThread);
            let _ = CloseHandle(pi.hThread);
            Ok(HiddenProcess { process: pi.hProcess, job })
        }
    }

    /// The exit code once it has ended.
    pub fn exit_code(&self) -> Option<u32> {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        let mut code = 0u32;
        // SAFETY: the handle is open while self lives.
        unsafe { (WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 && GetExitCodeProcess(self.process, &mut code).is_ok()).then_some(code) }
    }

    /// Ends it and everything it started; waits up to 5 s for the program itself.
    pub fn stop(&self) {
        use windows::Win32::System::JobObjects::TerminateJobObject;
        use windows::Win32::System::Threading::WaitForSingleObject;
        // SAFETY: both handles are open while self lives.
        unsafe {
            let _ = TerminateJobObject(self.job, 1);
            WaitForSingleObject(self.process, 5000);
        }
    }
}

impl Drop for HiddenProcess {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        // SAFETY: owned handles, closed once. Closing the job ends what is still in it.
        unsafe {
            let _ = CloseHandle(self.process);
            let _ = CloseHandle(self.job);
        }
    }
}

/// Hides or shows the launcher's window (hidden while the game runs).
pub fn show_window(hwnd: isize, show: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, SetForegroundWindow, ShowWindow};
    let h = HWND(hwnd as *mut _);
    // SAFETY: a window of this process; a stale handle only makes the calls fail.
    unsafe {
        let _ = ShowWindow(h, if show { SW_SHOW } else { SW_HIDE });
        if show {
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Windows' Open dialog for one file matching `spec` ("*.cue", "*.png;*.jpg"),
/// owned by `owner`, starting in `start`. It blocks until closed: call it off
/// the UI thread. None: cancelled.
pub fn pick_file(owner: isize, title: &str, filter_name: &str, spec: &str, start: Option<&Path>) -> Option<PathBuf> {
    pick(owner, title, Some((filter_name, spec)), start)
}

/// The same dialog choosing a folder.
pub fn pick_folder(owner: isize, title: &str, start: Option<&Path>) -> Option<PathBuf> {
    pick(owner, title, None, start)
}

/// A file matching `filter` (its name, its spec), or a folder without one.
fn pick(owner: isize, title: &str, filter: Option<(&str, &str)>, start: Option<&Path>) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    let (name, spec, title) = (wide(filter.map_or("", |f| f.0)), wide(filter.map_or("", |f| f.1)), wide(title));
    // SAFETY: COM on this thread with strings that outlive each call; the
    // returned path is freed with CoTaskMemFree as the API asks.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if filter.is_some() {
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }]).ok()?;
            d.SetOptions(FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        } else {
            d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        }
        d.SetTitle(PCWSTR(title.as_ptr())).ok()?;
        if let Some(dir) = start.filter(|d| d.is_dir()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(dir).as_ptr()), None) {
                let _ = d.SetFolder(&item);
            }
        }
        d.Show(Some(HWND(owner as *mut _))).ok()?;
        let raw = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// Whether a screen is in HDR now ("Use HDR" in Windows): an output whose
/// colors are HDR10's. Asked each time Settings opens; cheap.
pub fn screen_in_hdr() -> bool {
    // PSX_LAUNCHER_TEST_HDR (on, off) stands in for the screen in the photo tests
    match std::env::var("PSX_LAUNCHER_TEST_HDR").as_deref() {
        Ok("on") => return true,
        Ok("off") => return false,
        _ => {}
    }
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
    use windows::core::Interface as _;
    // SAFETY: COM objects this function creates and drops; no pointers kept.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return false };
        (0..).map_while(|a| factory.EnumAdapters1(a).ok()).any(|adapter| {
            (0..).map_while(|o| adapter.EnumOutputs(o).ok()).any(|output| {
                output
                    .cast::<IDXGIOutput6>()
                    .and_then(|o6| o6.GetDesc1())
                    .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
            })
        })
    }
}
