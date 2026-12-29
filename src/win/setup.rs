//! Installing Skyshot into Program Files and removing it again.
//!
//! There is no separate installer program: the same exe does it. Named "Skyshot-Setup.exe" it
//! offers to install itself when it is opened; the Install button in the tray panel does the
//! same. What the user sees of it is the window in setupwin.rs. Writing to Program Files needs administrator rights, so that part runs in a second,
//! elevated copy of the exe (Windows asks for consent), and everything that belongs to the user
//! (settings, starting with Windows) stays in the ordinary one.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Skyshot";
const NO_WINDOW: u32 = 0x0800_0000;

/// A folder Windows names in the environment. Missing or not a whole path (a stripped-down
/// environment), it becomes a path that does not exist, so that nothing is ever installed
/// into, or removed from, a folder relative to wherever this was started.
fn env_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(std::env::var_os(name).unwrap_or_default());
    if p.is_absolute() {
        p
    } else {
        PathBuf::from(r"\\?\Z:\skyshot-no-such-folder")
    }
}

/// %ProgramFiles%\Skyshot
pub fn program_dir() -> PathBuf {
    env_dir("ProgramFiles").join("Skyshot")
}

/// Where versions before 1.0 installed themselves, without administrator rights.
fn old_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join("Skyshot")
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

/// Whether this copy runs from an installed place.
pub fn installed() -> bool {
    exe_dir().map(|d| same(&d, &program_dir()) || same(&d, &old_dir())).unwrap_or(false)
}

/// Whether this exe is the download meant for installing ("Skyshot-Setup.exe").
pub fn is_setup_name() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .map(|s| s.contains("setup"))
        .unwrap_or(false)
}

/// Runs this exe again as administrator with the given arguments and waits for it.
/// None when the consent prompt was declined.
fn elevated(args: &str) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    unsafe {
        let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(args));
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = 0x40; // SEE_MASK_NOCLOSEPROCESS
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return None;
        }
        // Leave time for other copies to finish writing a recording.
        const WAIT_MS: u32 = 120_000;
        let mut code = 0u32;
        let finished = WaitForSingleObject(info.hProcess, WAIT_MS) == WAIT_OBJECT_0 && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        Some(if finished { code } else { 1 })
    }
}

/// Makes room for replacing or removing the installed program: every other running Skyshot
/// (but the two processes of this install or uninstall) is asked to leave, by telling its tray
/// window to close. A copy that is recording finishes the recording, keeps the file and
/// quits; this waits for that, for as long as a minute. False when a recording is still
/// being written after that: then nothing may be replaced, and the user tries again.
/// What is still running afterwards is ended only if it is the installed program itself (its
/// file has to be free); a copy run from somewhere else is never ended.
fn stop_others(keep: u32) -> bool {
    unsafe {
        use windows_sys::Win32::System::Threading::{CreateMutexW, OpenProcess, QueryFullProcessImageNameW, TerminateProcess};
        // Said first, and for as long as this process lives: no copy starts a recording from
        // here on (see rec.rs), so that none can begin between the last look and the
        // replacing of the program. (Never closed: it goes when this process ends.)
        CreateMutexW(std::ptr::null(), 0, wide(super::rec::INSTALLING).as_ptr());
        // A copy that is recording is asked nothing: being asked to close stops its recording
        // (what was recorded would be kept, what comes next would not be). The page says that
        // a recording is going on; the user stops it and installs again.
        if super::rec::recording_somewhere() {
            return false;
        }
        let class = wide("SkyshotTray");
        let mut asked: Vec<HANDLE> = Vec::new();
        let mut w: HWND = std::ptr::null_mut();
        loop {
            w = FindWindowExW(std::ptr::null_mut(), w, class.as_ptr(), std::ptr::null());
            if w.is_null() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == 0 || pid == keep || pid == std::process::id() {
                continue;
            }
            // (to wait for it, to ask where it runs from, and to end it if it must be)
            let h = OpenProcess(0x0010_0000 | 0x1000 | 0x0001 /* SYNCHRONIZE, QUERY_LIMITED_INFORMATION, TERMINATE */, 0, pid);
            PostMessageW(w, WM_CLOSE, 0, 0);
            if !h.is_null() {
                asked.push(h);
            }
        }
        let done = |asked: Vec<HANDLE>| {
            for h in asked {
                CloseHandle(h);
            }
        };
        // A recording is being stopped and its file finished: waited for, never cut short.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while super::rec::recording_somewhere() {
            if std::time::Instant::now() > until {
                done(asked);
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        // (then each copy has a moment to quit)
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        for h in &asked {
            let left = until.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
            WaitForSingleObject(*h, left);
        }
        let installed = [program_dir().join("skyshot.exe"), old_dir().join("skyshot.exe")];
        for h in &asked {
            if WaitForSingleObject(*h, 0) == 0 {
                continue; // (it has quit)
            }
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            let path = if QueryFullProcessImageNameW(*h, 0, buf.as_mut_ptr(), &mut n) != 0 { PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])) } else { PathBuf::new() };
            if installed.iter().any(|i| same(i, &path)) && !super::rec::recording_somewhere() {
                TerminateProcess(*h, 1);
                WaitForSingleObject(*h, 3000);
            }
        }
        done(asked);
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    true
}

/// Remove only the file we saw, even if an installation follows immediately.
const CLEANUP: &str = r#"
for ($attempt = 0; $attempt -lt 60; $attempt++) {
    [System.Threading.Thread]::Sleep(250)
    try {
        $f = [System.IO.FileInfo]::new($env:SKYSHOT_REMOVE_FILE)
        if (!$f.Exists) { return }
        for ($p = $f; $null -ne $p; ) {
            if ($p.LinkType -eq 'Junction' -or $p.LinkType -eq 'SymbolicLink') { return }
            if ($p -is [System.IO.FileInfo]) { $p = $p.Directory } else { $p = $p.Parent }
        }
        $stamp = '{0}-{1}-{2}' -f $f.CreationTimeUtc.ToFileTimeUtc(), $f.LastWriteTimeUtc.ToFileTimeUtc(), $f.Length
        if ($stamp -ne $env:SKYSHOT_REMOVE_STAMP) { return }
        [System.IO.File]::Delete($f.FullName)
        try { [System.IO.Directory]::Delete($f.DirectoryName) } catch {}
        return
    } catch {}
}
"#;

fn cleanup_command(file: &Path) -> Option<std::process::Command> {
    use std::os::windows::fs::MetadataExt;
    let name = file.file_name()?.to_str()?;
    if !["skyshot.exe", "Skyshot-Setup.exe"].iter().any(|n| name.eq_ignore_ascii_case(n))
        || !plain_directory(file.parent()?) {
        return None;
    }
    let m = std::fs::symlink_metadata(file).ok()?;
    if !m.is_file() {
        return None;
    }
    let stamp = format!("{}-{}-{}", m.creation_time(), m.last_write_time(), m.file_size());
    let mut command = std::process::Command::new(crate::output::system_tool(r"WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", CLEANUP])
        .env("SKYSHOT_REMOVE_FILE", file)
        .env("SKYSHOT_REMOVE_STAMP", stamp)
        .creation_flags(NO_WINDOW)
        .current_dir(crate::output::system_tool(""));
    Some(command)
}

fn remove_dir_later(dir: &Path) -> bool {
    cleanup_command(&dir.join("skyshot.exe")).is_some_and(|mut cmd| cmd.spawn().is_ok())
}

fn shortcut(link: &Path, target: &Path) {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(l) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) {
            let _ = l.SetPath(&HSTRING::from(target.as_os_str()));
            let _ = l.SetDescription(&HSTRING::from("Screenshots and screen recording"));
            if let Ok(pf) = l.cast::<IPersistFile>() {
                let _ = pf.Save(&HSTRING::from(link.as_os_str()), windows::Win32::Foundation::BOOL(1));
            }
        }
    }
}

fn common_shortcut() -> PathBuf {
    env_dir("ProgramData").join("Microsoft\\Windows\\Start Menu\\Programs\\Skyshot.lnk")
}

fn user_shortcut() -> PathBuf {
    env_dir("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Skyshot.lnk")
}

unsafe fn reg_str(name: &str, value: &str) {
    let v = wide(value);
    RegSetKeyValueW(HKEY_LOCAL_MACHINE, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), REG_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32);
}

unsafe fn reg_num(name: &str, value: u32) {
    RegSetKeyValueW(HKEY_LOCAL_MACHINE, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const u32 as *const _, 4);
}

/// Install from the running installer. Only a file we created may be
/// written or removed. A neighbour named skyshot.new may belong to someone else.
fn replace_program(new: &Path, target: &Path, tries: usize) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    if !target.parent().is_some_and(plain_directory) { return false; }
    const READ_ONLY: u32 = 1; // FILE_SHARE_READ, no writing or replacement during the copy.
    let Ok(mut source) = std::fs::OpenOptions::new().read(true).share_mode(READ_ONLY).open(new) else { return false };
    let Ok(info) = source.metadata() else { return false };
    if !info.is_file() || info.len() == 0 {
        return false;
    }
    install_bytes(&mut source, info.len(), target, tries)
}

/// Rename the exact file being filled. Closing it to rename by path
/// would allow the name to start designating another file meanwhile.
fn publish_program(file: &std::fs::File, target: &Path) -> bool {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{FileRenameInfo, SetFileInformationByHandle, FILE_RENAME_INFO};
    if !target.is_absolute() { return false; }
    let name: Vec<u16> = target.as_os_str().encode_wide().collect();
    let bytes = std::mem::size_of_val(name.as_slice());
    let Ok(len) = u32::try_from(size_of::<FILE_RENAME_INFO>() + bytes) else { return false };
    // The variable-length UTF-16 name follows the pointer-aligned header.
    // A null RootDirectory uses the absolute name. Lengths are in bytes.
    let mut data = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    let info = data.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*info).Anonymous.ReplaceIfExists = 1;
        (*info).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), std::ptr::addr_of_mut!((*info).FileName).cast::<u16>(), name.len());
        SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, info.cast(), len) != 0
    }
}

/// A staged installer or program stays exclusive until it is complete.
/// DELETE permits publication and cleanup by handle without reopening a path.
fn new_part(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::DELETE;
    std::fs::File::options().write(true).create_new(true)
        .access_mode(GENERIC_WRITE | DELETE).share_mode(0).open(path)
}

fn discard_part(file: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO};
    let discard = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo, std::ptr::from_ref(&discard).cast(), size_of::<FILE_DISPOSITION_INFO>() as u32);
    }
}

fn install_bytes(source: &mut impl std::io::Read, size: u64, target: &Path, tries: usize) -> bool {
    // Flush the exact number of bytes on the destination volume before
    // the single rename. A short read is a failed copy too.
    const RETRY: std::time::Duration = std::time::Duration::from_millis(250);
    let suffix = u64::from_le_bytes(crate::sync::proto::random());
    let part = target.with_file_name(format!(".Skyshot-{suffix:016x}.part"));
    let Ok(mut file) = new_part(&part) else { return false };
    let whole = std::io::copy(source, &mut file).is_ok_and(|n| n == size) && file.sync_all().is_ok();
    if whole {
        for attempt in 0..tries {
            if attempt > 0 {
                std::thread::sleep(RETRY);
            }
            if publish_program(&file, target) {
                return true;
            }
        }
    }
    discard_part(&file);
    false
}

/// The administrator's part of installing (`--install-elevated <pid of the asking process>`).
/// Returns the process exit code: 0 when it worked.
pub fn install_elevated(asker: u32) -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    let dir = program_dir();
    let dst = dir.join("skyshot.exe");
    // (a recording that could not be finished in time: nothing is replaced)
    if !stop_others(asker) {
        return 3;
    }
    if std::fs::create_dir_all(&dir).is_err() {
        return 1;
    }
    if !same(&exe, &dst) {
        // (copied whole beside it first, then put in its place: a failure halfway leaves the
        // installed program as it was)
        if !replace_program(&exe, &dst, 1) { return 1; }
    }
    shortcut(&common_shortcut(), &dst);
    unsafe {
        // The entry under "Installed apps", with its Uninstall button.
        for (name, value) in uninstall_entry(&dir, &dst) {
            reg_str(name, &value);
        }
        reg_num("NoModify", 1);
        reg_num("NoRepair", 1);
        reg_num("EstimatedSize", std::fs::metadata(&dst).map(|m| (m.len() / 1024) as u32).unwrap_or(1024));
    }
    0
}

/// Asks Windows for permission and runs the administrator's part; the exit code of that part
/// (0 when it worked), or None when permission was declined. (Called from the installer
/// window's working thread.)
pub fn install_admin() -> Option<u32> {
    elevated(&format!("--install-elevated {}", std::process::id()))
}

/// Whether Skyshot runs for this user now (it has its icon by the clock).
fn runs() -> bool {
    unsafe { !FindWindowW(wide("SkyshotTray").as_ptr(), std::ptr::null()).is_null() }
}

/// The copy to start again after an install or an update that failed: the one there, when
/// Skyshot `ran` before and was asked to leave for it. One that `runs` still (permission was
/// declined, a recording goes on) stays as it is.
fn comes_back(ran: bool, runs: bool, places: &[PathBuf]) -> Option<&PathBuf> {
    places.iter().find(|p| ran && !runs && p.is_file())
}

/// Starts the old copy again after a failure (`comes_back`).
fn start_old(ran: bool, places: &[PathBuf]) {
    if let Some(exe) = comes_back(ran, runs(), places) {
        start(exe);
    }
}

/// Starts an installed copy, at the user's own level.
fn start(exe: &Path) {
    if running_as_admin() {
        // (run as administrator, as from winget in an administrator's terminal: started
        // by Explorer, at the user's own level. Started from here it ran as administrator,
        // and then the right-click entry, which runs at the user's level, could not reach
        // it, and all it opened had administrator's rights)
        let _ = std::process::Command::new("explorer.exe").arg(exe).spawn();
    } else {
        let _ = std::process::Command::new(exe).spawn();
    }
}

/// Installs into Program Files and starts the installed copy, through the installer's window.
/// `fresh` is the Setup download: starting with Windows is offered switched on unless an
/// installed copy already has it off. False when it did not happen.
pub fn install(fresh: bool) -> bool {
    install_with(fresh, false)
}

/// The same; `now` starts the work at once, without the page that asks.
fn install_with(fresh: bool, now: bool) -> bool {
    let dst = program_dir().join("skyshot.exe");
    let (had, ran) = (dst.exists(), runs());
    let offer = if fresh && !had { true } else { crate::autostart_on() };
    let super::setupwin::Outcome::Installed { autostart } = super::setupwin::run(super::setupwin::Mode::Install, offer, now) else {
        // (a failure halfway: the copy that was asked to leave for it is still whole)
        start_old(ran, &[dst, old_dir().join("skyshot.exe")]);
        return false;
    };
    // What an earlier per-user install left behind.
    forget_user_install();
    if autostart {
        crate::write_autostart(&dst);
    } else {
        crate::remove_run_entry();
    }
    crate::release_instance_lock();
    let _ = std::process::Command::new(&dst).spawn();
    true
}

/// A silent install (`Skyshot-Setup.exe /S`, for winget and for administrators): no window and
/// no question, only Windows' own consent prompt when this is not run as administrator. It does
/// what the installer's window does: into Program Files, a Start menu entry, the entry under
/// "Installed apps"; starting with Windows is on for a new install and stays as it was for an
/// update. A new install is not started (it starts with Windows, or from the Start menu); an
/// update starts the new copy again, as Skyshot was closed to replace it.
/// Returns the exit code: 0 when it worked, 1 when it failed, 2 when the administrator's part
/// could not be started (consent declined), 3 when a recording could not be finished in time.
pub fn install_silent() -> i32 {
    let ran = runs();
    let code = install_quietly();
    if code != 0 {
        start_old(ran, &[program_dir(), old_dir()].map(|d| d.join("skyshot.exe")));
    }
    code
}

/// The work of `install_silent`.
fn install_quietly() -> i32 {
    let had = program_dir().join("skyshot.exe").exists();
    // (no administrator and no machine-wide copy to update: installed for this user alone,
    // with no consent prompt. winget's own checks run so, and a prompt no one answers failed
    // them three times)
    if !had && !running_as_admin() {
        return install_for_user();
    }
    let autostart = if had { crate::autostart_on() } else { true };
    // (already run as administrator, as winget runs a machine-wide installer: the work is done
    // here, with no second process and no consent prompt that no one could answer)
    let code = if running_as_admin() {
        install_elevated(std::process::id())
    } else {
        match elevated(&format!("--install-elevated {}", std::process::id())) {
            None => return 2,
            Some(c) if c > 3 => return 1,
            Some(c) => c as i32,
        }
    };
    if code != 0 {
        return code;
    }
    install_silent_rest(had, autostart)
}

/// A silent install without administrator rights: into this user's own programs folder
/// (`old_dir`), with a Start menu entry and an entry under "Installed apps" for this user
/// only. Starting with Windows is on for a new install and stays as it was for an update; an
/// update starts the new copy again. The exit codes are `install_silent`'s.
fn install_for_user() -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    let dir = old_dir();
    let dst = dir.join("skyshot.exe");
    let had = dst.exists();
    let autostart = if had { crate::autostart_on() } else { true };
    if !stop_others(std::process::id()) {
        return 3;
    }
    if std::fs::create_dir_all(&dir).is_err() {
        return 1;
    }
    if !same(&exe, &dst) {
        // (copied whole beside it first, then put in its place, as for Program Files)
        if !replace_program(&exe, &dst, 1) { return 1; }
    }
    shortcut(&user_shortcut(), &dst);
    unsafe {
        for (name, value) in uninstall_entry(&dir, &dst) {
            let v = wide(&value);
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), REG_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32);
        }
        for (name, value) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", std::fs::metadata(&dst).map(|m| (m.len() / 1024) as u32).unwrap_or(1024))] {
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const u32 as *const _, 4);
        }
    }
    if autostart {
        crate::write_autostart(&dst);
    } else {
        crate::remove_run_entry();
    }
    if had {
        let _ = std::process::Command::new(&dst).spawn();
    }
    0
}

/// The words of the entry under "Installed apps" (its numbers apart).
fn uninstall_entry(dir: &Path, dst: &Path) -> [(&'static str, String); 7] {
    [
        ("DisplayName", "Skyshot".into()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
        ("Publisher", "Skyshot (open source)".into()),
        ("DisplayIcon", dst.to_string_lossy().into_owned()),
        ("InstallLocation", dir.to_string_lossy().into_owned()),
        ("UninstallString", format!("\"{}\" --uninstall", dst.display())),
        ("URLInfoAbout", "https://github.com/zoranmod/skyshot".into()),
    ]
}

/// What a copy installed for one user leaves (`install_for_user`), taken away once Skyshot
/// is installed for everyone or removed: its Start menu entry, its entry under "Installed
/// apps" and its folder.
fn forget_user_install() {
    let _ = std::fs::remove_file(user_shortcut());
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr());
    }
    if old_dir().is_dir() {
        remove_dir_later(&old_dir());
    }
}

/// This process runs as administrator (an elevated token).
fn running_as_admin() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

/// What a silent install does once the program is in place: the shortcuts left by an older
/// install, starting with Windows, and Skyshot started again after an update.
fn install_silent_rest(had: bool, autostart: bool) -> i32 {
    let dst = program_dir().join("skyshot.exe");
    forget_user_install();
    if autostart {
        crate::write_autostart(&dst);
    } else {
        crate::remove_run_entry();
    }
    if had {
        start(&dst);
    }
    0
}

/// Opened as "Skyshot-Setup.exe": the installer's window, and that is all.
pub fn run_setup() {
    install(true);
}

/// Opened by a running Skyshot that downloaded this installer to update itself
/// (`Skyshot-Setup.exe --update`): the work starts at once, and starting with Windows stays
/// as it was. The download's folder in Temp is cleared afterwards.
pub fn run_update() {
    // (a copy installed for this user alone, as winget installs it without administrator
    // rights, is updated where it is, with no consent prompt)
    if user_install_only() {
        if install_for_user() != 0 {
            unsafe {
                MessageBoxW(std::ptr::null_mut(), wide("Skyshot could not be updated: its program file could not be replaced.\n\nNothing was changed. Start Skyshot again and try once more.").as_ptr(), wide("Skyshot").as_ptr(), MB_OK | MB_ICONWARNING);
            }
            // (the copy that was asked to leave is started again, as it was)
            start_old(true, &[old_dir().join("skyshot.exe")]);
        }
    } else {
        install_with(false, true);
    }
    clear_download();
}

/// Skyshot is installed for this user alone (`install_for_user`), not for everyone.
fn user_install_only() -> bool {
    !program_dir().join("skyshot.exe").exists() && old_dir().join("skyshot.exe").exists()
}

/// Clears the folder an update was downloaded into, once this installer has quit.
fn clear_download() {
    // Only a download of Skyshot's own: a folder "Skyshot-Update-<16 hex digits>" straight in
    // this user's Temp (update.rs makes it so), and only the installer in it.
    let own = |d: &PathBuf| {
        let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let tail = name.strip_prefix("Skyshot-Update-").unwrap_or("");
        let in_temp = match (d.parent().and_then(|p| p.canonicalize().ok()), std::env::temp_dir().canonicalize().ok()) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        tail.len() == 16 && tail.bytes().all(|b| b.is_ascii_hexdigit()) && in_temp
    };
    if let (Some(d), Ok(exe)) = (exe_dir().filter(own), std::env::current_exe()) {
        if exe.parent() == Some(&d) {
            if let Some(mut cmd) = cleanup_command(&exe) { let _ = cmd.spawn(); }
        }
    }
}

fn plain_directory(dir: &Path) -> bool {
    use std::path::{Component, Prefix};
    // Check parents before children. Cloud files can have reparse points without redirecting the path.
    dir.is_absolute() && matches!(dir.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && !dir.components().any(|c| c == Component::ParentDir)
        && dir.ancestors().collect::<Vec<_>>().into_iter().rev().all(|d| d.symlink_metadata().is_ok_and(|m| m.is_dir()))
}

pub fn portable_target(target: &Path) -> bool {
    target.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("skyshot.exe"))
        && target.parent().is_some_and(plain_directory)
        && target.symlink_metadata().is_ok_and(|m| m.is_file())
        && target.parent().is_some_and(|p| plain_directory(&p.join(crate::config::PORTABLE_FOLDER)))
}

/// Puts the program `new` in the place of the portable copy `target`: copied whole beside it
/// first, then put in its place, so that a failure halfway leaves the copy as it was. The
/// copy may still be quitting: tried again for a few seconds.
pub fn replace_portable(new: &Path, target: &Path) -> bool {
    // A portable copy can still be quitting for five seconds.
    const TRIES: usize = 20;
    portable_target(target) && replace_program(new, target, TRIES)
}

/// Opened by a running portable Skyshot that downloaded this installer to update itself
/// (`Skyshot-Setup.exe --update-portable <its skyshot.exe>`): that copy is asked to leave, is
/// replaced where it is, and is started again. Nothing is installed, and nothing is written
/// to this PC. The download's folder in Temp is cleared afterwards, as after any update.
pub fn run_update_portable(target: &Path) {
    let done = portable_target(target) && stop_others(0) && std::env::current_exe().map(|new| replace_portable(&new, target)).unwrap_or(false);
    if done {
        let _ = std::process::Command::new(target).spawn();
    } else {
        unsafe {
            MessageBoxW(std::ptr::null_mut(), wide("Skyshot could not be updated: its program file could not be replaced.\n\nNothing was changed. Start Skyshot again and try once more, or download the new skyshot.exe and put it in the place of the old one.").as_ptr(), wide("Skyshot").as_ptr(), MB_OK | MB_ICONWARNING);
        }
        // (the copy that was asked to leave is started again, as it was)
        if portable_target(target) {
            start_old(true, &[target.to_path_buf()]);
        }
    }
    clear_download();
}

/// The administrator's part of removing (`--uninstall-elevated <pid of the asking process>`).
pub fn uninstall_elevated(asker: u32) -> i32 {
    if !stop_others(asker) {
        return 3;
    }
    if !remove_dir_later(&program_dir()) { return 1; }
    unsafe {
        RegDeleteTreeW(HKEY_LOCAL_MACHINE, wide(UNINSTALL_KEY).as_ptr());
    }
    let _ = std::fs::remove_file(common_shortcut());
    0
}

/// What removing Skyshot does, in this order (`removing`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// The administrator's part (`uninstall_elevated`): every running copy is asked to leave,
    /// and what is there for everyone goes, the program too.
    Elevated,
    /// Every other running copy is asked to leave: its program file cannot be deleted while it
    /// runs, and it would write its settings and its history again.
    StopOthers,
    /// What is this user's own: the settings, starting with Windows, the menu entries.
    Traces,
    /// The program's own folder, for a copy installed for this user alone.
    Program,
    /// This copy itself ends.
    Leave,
}

/// The steps of removing the copy in Program Files, or one installed for this user alone.
/// While a recording goes on there are none: Skyshot would not go, and its settings would.
fn removing(in_program_files: bool, recording: bool) -> &'static [Step] {
    match (recording, in_program_files) {
        (true, _) => &[],
        (_, true) => &[Step::Elevated, Step::Traces, Step::Leave],
        (_, false) => &[Step::StopOthers, Step::Traces, Step::Program, Step::Leave],
    }
}

/// Do not run the user cleanup if the administrator declined, could not
/// stop a recording, or failed after the helper had started.
fn removed_by_admin(run: impl FnOnce(&str) -> Option<u32>) -> Result<(), Option<u32>> {
    match run(&format!("--uninstall-elevated {}", std::process::id())) {
        Some(0) => Ok(()),
        other => Err(other),
    }
}

/// Removes Skyshot from this PC after asking: the autostart entry, the Start menu entry, the
/// settings and the program folder. Screenshots and recordings are left alone.
pub fn uninstall() {
    if !matches!(super::setupwin::run(super::setupwin::Mode::Remove, false, false), super::setupwin::Outcome::Remove) {
        return;
    }
    let in_program_files = exe_dir().map(|d| same(&d, &program_dir())).unwrap_or(false);
    let steps = removing(in_program_files, super::rec::recording_somewhere());
    if steps.is_empty() {
        return not_removed();
    }
    for step in steps {
        match step {
            Step::Elevated => match removed_by_admin(elevated) {
                Ok(()) => {}
                Err(Some(3)) => return not_removed(),
                Err(_) => return,
            },
            Step::StopOthers if !stop_others(std::process::id()) => return not_removed(),
            Step::StopOthers => {}
            Step::Traces => remove_traces(),
            Step::Program => {
                if let Some(d) = exe_dir().filter(|d| same(d, &old_dir())) {
                    remove_dir_later(&d);
                }
            }
            Step::Leave => unsafe {
                let tray = crate::tray_hwnd();
                if !tray.is_null() {
                    DestroyWindow(tray);
                }
            },
        }
    }
}

/// Says that a recording goes on, and that nothing was removed.
fn not_removed() {
    let said = format!("Skyshot was not removed.\n\n{}", crate::ui::setup::RECORDING);
    unsafe {
        MessageBoxW(std::ptr::null_mut(), wide(&said).as_ptr(), wide("Skyshot").as_ptr(), MB_OK | MB_ICONWARNING);
    }
}

/// Takes away what is this user's own of an installed copy.
fn remove_traces() {
    crate::remove_run_entry();
    crate::desktop_menu(false);
    super::jump::clear();
    let _ = std::fs::remove_file(user_shortcut());
    unsafe {
        // (a copy installed for this user alone has its entry here)
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr());
    }
    // (the settings folder itself: `config::dir` could be a portable copy's, which is the
    // user's own folder and is never removed; an installed copy is never portable)
    let data = env_dir("APPDATA").join("Skyshot");
    let drops = std::env::temp_dir().join("Skyshot drag");
    let mut left = Vec::new();
    if !remove_data(&data) { left.push(data.display().to_string()); }
    if !remove_drags(&drops) { left.push(drops.display().to_string()); }
    if !left.is_empty() {
        let note = format!("Some files could not be removed. Close any apps using them and check these locations.\n\n{}", left.join("\n"));
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(&note).as_ptr(), wide("Skyshot").as_ptr(), MB_OK | MB_ICONWARNING); }
    }
}

fn remove_drags(dir: &Path) -> bool {
    if !plain_directory(dir) { return matches!(dir.try_exists(), Ok(false)); }
    let done = crate::output::drag_sweep(dir, 0);
    let _ = std::fs::remove_dir(dir);
    done
}

/// Someone can save a picture right beside the settings. Remove only files
/// owned by this installation and do not descend into a redirected folder.
fn remove_data(dir: &Path) -> bool {
    if !plain_directory(dir) {
        return matches!(dir.try_exists(), Ok(false));
    }
    let mut done = true;
    for name in [
        "config.json", "config.json.bad", "config.json.replaced", "history.json", "history.json.bad",
        "history-cleared", "history-unpinned.json", "sync.json", "sync.json.bad", "group.key",
    ] {
        if let Err(e) = std::fs::remove_file(dir.join(name)) {
            done &= e.kind() == std::io::ErrorKind::NotFound;
        }
    }
    let history = dir.join("history");
    if plain_directory(&history) {
        let Some(files) = crate::history::own_files_in(&history) else { return false };
        for (_, path) in files {
            done &= std::fs::remove_file(path).is_ok();
        }
        let _ = std::fs::remove_dir(history);
    } else if history.try_exists().unwrap_or(true) {
        done = false;
    }
    let _ = std::fs::remove_dir(dir);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_forgets_a_fresh_drop_and_reports_one_still_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("recent drops");
        let recent = dir.join("Screenshot 1789000000001.png");
        let busy = dir.join("Screenshot 1789000000002.png");
        let own = dir.join("My picture.png");
        for p in [&recent, &busy, &own] { std::fs::write(p, b"picture").unwrap(); }
        let held = std::fs::File::options().read(true).share_mode(0).open(&busy).unwrap();
        assert!(!remove_drags(&dir));
        assert!(!recent.exists() && busy.exists());
        drop(held);
        assert!(remove_drags(&dir));
        assert!(!busy.exists());
        assert_eq!(std::fs::read(&own).unwrap(), b"picture");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn removal_reports_a_settings_file_that_is_still_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("still in use");
        let file = dir.join("history.json");
        std::fs::write(&file, b"copied text").unwrap();
        let busy = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        assert!(!remove_data(&dir));
        drop(busy);
        assert!(remove_data(&dir));
        assert!(!file.exists());
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("skyshot-setup-tests-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Removing a copy asks every other running one to leave before anything is deleted, the
    /// copy installed for this user alone too: else its program stays, runs on, and writes its
    /// history again. While a recording goes on nothing at all is done.
    #[test]
    fn removing_stops_what_runs_first_and_does_nothing_over_a_recording() {
        for in_program_files in [true, false] {
            let steps = removing(in_program_files, false);
            let at = |s: Step| steps.iter().position(|k| *k == s);
            // (in Program Files the administrator's part asks them)
            let stops = at(if in_program_files { Step::Elevated } else { Step::StopOthers }).expect("nothing asks the others to leave");
            assert!(stops < at(Step::Traces).unwrap(), "the settings go while Skyshot runs");
            assert!(at(Step::Program).is_none_or(|p| stops < p), "the program goes while it runs");
            assert_eq!(at(Step::Program).is_some(), !in_program_files);
            assert_eq!(steps.last(), Some(&Step::Leave));
            assert!(removing(in_program_files, true).is_empty(), "something is removed over a recording");
        }
    }

    /// An update that fails after the running copy was asked to leave starts the old one again,
    /// for each of the three kinds of install; one that still runs, or did not run before, is
    /// not started.
    #[test]
    fn an_update_that_fails_brings_the_old_copy_back() {
        let d = folder("back");
        let (all, one, portable, none) = (d.join("all.exe"), d.join("one.exe"), d.join("portable.exe"), d.join("none.exe"));
        for f in [&all, &one, &portable] {
            std::fs::write(f, b"MZ").unwrap();
        }
        for (places, old) in [(vec![all.clone(), one.clone()], &all), (vec![none.clone(), one.clone()], &one), (vec![one.clone()], &one), (vec![portable.clone()], &portable)] {
            assert_eq!(comes_back(true, false, &places), Some(old));
            assert_eq!(comes_back(true, true, &places), None, "a second copy of one that runs");
            assert_eq!(comes_back(false, false, &places), None, "Skyshot was not running");
        }
        assert_eq!(comes_back(true, false, &[none]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_installed_apps_entry_names_the_copy_it_removes() {
        let (dir, dst) = (PathBuf::from("C:\\Users\\u\\AppData\\Local\\Programs\\Skyshot"), PathBuf::from("C:\\Users\\u\\AppData\\Local\\Programs\\Skyshot\\skyshot.exe"));
        let e: std::collections::HashMap<_, _> = uninstall_entry(&dir, &dst).into_iter().collect();
        assert_eq!(e["DisplayName"], "Skyshot");
        assert_eq!(e["DisplayVersion"], env!("CARGO_PKG_VERSION"));
        assert_eq!(e["InstallLocation"], dir.to_string_lossy());
        assert_eq!(e["UninstallString"], format!("\"{}\" --uninstall", dst.display()));
        // (one entry per user is in the user's own folder, as winget's per-user install puts it)
        assert!(old_dir().ends_with("Programs\\Skyshot"));
    }

    #[test]
    fn an_install_in_progress_keeps_its_staging_file_exclusive() {
        struct Source<'a> { dir: &'a Path, checked: bool, writable: bool, moved: bool }
        impl std::io::Read for Source<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.checked || buf.is_empty() { return Ok(0); }
                self.checked = true;
                let staging = std::fs::read_dir(self.dir)?.flatten()
                    .map(|e| e.path()).find(|p| p.extension().is_some_and(|ext| ext == "part")).unwrap();
                self.writable = std::fs::OpenOptions::new().write(true).open(&staging).is_ok();
                self.moved = std::fs::rename(&staging, self.dir.join("aside")).is_ok();
                buf[0] = 7;
                Ok(1)
            }
        }
        let d = folder("stage-access");
        let dst = d.join("skyshot.exe");
        std::fs::write(&dst, [4]).unwrap();
        let mut bytes = Source { dir: &d, checked: false, writable: false, moved: false };
        let complete = install_bytes(&mut bytes, 1, &dst, 1);
        assert!(bytes.checked && !bytes.writable && !bytes.moved);
        assert!(complete && std::fs::read(&dst).unwrap() == [7]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_update_keeps_other_files_beside_the_program() {
        let d = folder("neighbour");
        let (exe, update) = (d.join("skyshot.exe"), d.join("download.exe"));
        std::fs::create_dir(d.join(crate::config::PORTABLE_FOLDER)).unwrap();
        let neighbour = d.join("skyshot.new");
        assert!(!portable_target(&update));
        assert!(!portable_target(&d.join(crate::config::PORTABLE_FOLDER).join("..").join("skyshot.exe")));
        std::fs::write(&exe, b"MZ old").unwrap();
        std::fs::write(&neighbour, b"other work").unwrap();
        let failed = !replace_portable(&update, &exe);
        let after_failure = std::fs::read(&neighbour).ok();
        std::fs::write(&neighbour, b"other work").unwrap();
        std::fs::write(&update, b"MZ new").unwrap();
        assert!(!portable_target(&update));
        let done = replace_portable(&update, &exe);
        let after_success = std::fs::read(&neighbour).ok();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        std::fs::write(&update, []).unwrap();
        let refused_empty = !replace_portable(&update, &exe);
        let current = std::fs::read(&exe).unwrap();
        let count = std::fs::read_dir(&d).unwrap().count();
        let _ = std::fs::remove_dir_all(d);
        assert!(failed && done);
        assert_eq!(after_failure.as_deref(), Some(&b"other work"[..]), "an unsuccessful update deleted a neighbour");
        assert_eq!(after_success, after_failure, "a successful update replaced a neighbour");
        assert!(refused_empty && current == b"MZ new", "an empty download replaced a program");
        assert_eq!(count, 4);
    }

    #[test]
    fn removing_the_program_does_not_expand_a_path_or_schedule_recursive_deletion() {
        let dir = folder("literal-uninstall");
        let parent = dir.join("work %TEMP% & notes");
        std::fs::create_dir(&parent).unwrap();
        let program = parent.join("skyshot.exe");
        std::fs::write(&program, b"MZ fake").unwrap();
        // Inspect only. Never start a child or invoke the system shell.
        let command = cleanup_command(&program).unwrap();
        let args = command.get_args().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ");
        assert!(!args.contains("%TEMP%") && !args.contains("rmdir /s"));
        assert!(!Path::new(command.get_program()).ends_with("cmd.exe"));
        let other = parent.join("holiday.mp4");
        std::fs::write(&other, b"saved here").unwrap();
        assert!(cleanup_command(&other).is_none());
        assert!(command.get_envs().any(|(k, v)| k == "SKYSHOT_REMOVE_FILE" && v == Some(program.as_os_str())));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Read from the program as it lies in memory: a build without the word to the linker
    /// (.cargo/config.toml) takes a version.dll that lies beside the installer.
    #[test]
    fn the_libraries_it_is_linked_with_come_from_system32_alone() {
        const SEARCH_SYSTEM32: u16 = 0x800;
        // (of a 64-bit program: where its header lies, the tenth directory in it, and the flags there)
        const HEADER: usize = 0x3c;
        const LOAD_CONFIG: usize = 24 + 112 + 10 * 8;
        const FLAGS: usize = 78;
        unsafe {
            let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) as *const u8;
            let word = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
            let config = word(word(HEADER) + LOAD_CONFIG);
            assert!(config != 0 && word(config) > FLAGS);
            assert_eq!(base.add(config + FLAGS).cast::<u16>().read_unaligned(), SEARCH_SYSTEM32);
        }
    }

    #[test]
    fn uninstall_leaves_captures_and_neighbours_in_the_settings_folder() {
        let d = folder("owned data");
        let history = d.join("history");
        std::fs::create_dir(&history).unwrap();
        let settings = ["config.json", "config.json.bad", "history.json", "history-cleared", "history-unpinned.json", "sync.json", "group.key"];
        for name in settings {
            std::fs::write(d.join(name), b"settings").unwrap();
        }
        let picture = history.join("0123456789abcdef01234567.png");
        let small = history.join("0123456789abcdef01234567-t.png");
        std::fs::write(&picture, b"private").unwrap();
        std::fs::write(&small, b"private").unwrap();
        let mine = [d.join("Screenshot 7.png"), d.join("Recording 2.mp4"), history.join("notes.txt")];
        for p in &mine {
            std::fs::write(p, b"keep").unwrap();
        }
        remove_data(&d);
        assert!(mine.iter().all(|p| std::fs::read(p).is_ok_and(|v| v == b"keep")), "uninstall removed unrelated files");
        assert!(!picture.exists() && !small.exists());
        assert!(settings.iter().all(|n| !d.join(n).exists()));
        for p in mine {
            std::fs::remove_file(p).unwrap();
        }
        remove_data(&d);
        assert!(!d.exists(), "empty folders are removed");
    }

    #[test]
    fn a_failed_admin_removal_never_clears_settings() {
        for code in [None, Some(1), Some(3), Some(259), Some(0)] {
            let result = removed_by_admin(|args| {
                assert!(args.starts_with("--uninstall-elevated "));
                code
            });
            if code == Some(3) {
                assert_eq!(result, Err(Some(3)));
            }
            let clear = result.is_ok();
            assert_eq!(clear, code == Some(0), "started is not finished: {code:?}");
        }
    }

    #[test]
    fn an_update_replaces_a_portable_copy_where_it_is_and_nothing_else() {
        let d = folder("portable");
        let (new, old) = (d.join("Skyshot-Setup.exe"), d.join("stick").join("skyshot.exe"));
        std::fs::create_dir_all(d.join("stick")).unwrap();
        std::fs::write(&new, b"MZ new").unwrap();
        std::fs::write(&old, b"MZ old").unwrap();
        // (no "Skyshot data" beside it: not a portable copy, and it is left alone)
        assert!(!portable_target(&old) && !replace_portable(&new, &old));
        assert_eq!(std::fs::read(&old).unwrap(), b"MZ old");
        let data = d.join("stick").join(crate::config::PORTABLE_FOLDER);
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("config.json"), b"{}").unwrap();
        // (not a program, not there, not a whole path: never written)
        std::fs::write(d.join("stick").join("notes.txt"), b"mine").unwrap();
        assert!(!portable_target(&d.join("stick").join("notes.txt")) && !portable_target(&d.join("stick").join("other.exe")) && !portable_target(Path::new("skyshot.exe")));
        assert!(!replace_portable(&new, &d.join("stick").join("notes.txt")));
        assert_eq!(std::fs::read(d.join("stick").join("notes.txt")).unwrap(), b"mine");
        // (the copy: replaced in its place, its folder as it was, nothing left beside it)
        assert!(portable_target(&old) && replace_portable(&new, &old));
        assert_eq!(std::fs::read(&old).unwrap(), b"MZ new");
        assert_eq!(std::fs::read(data.join("config.json")).unwrap(), b"{}");
        let mut names: Vec<String> = std::fs::read_dir(d.join("stick")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        names.sort();
        assert_eq!(names, ["Skyshot data", "notes.txt", "skyshot.exe"]);
        // (a new program that is not there: the copy stays as it is)
        assert!(!replace_portable(&d.join("gone.exe"), &old));
        assert_eq!(std::fs::read(&old).unwrap(), b"MZ new");
        let _ = std::fs::remove_dir_all(&d);
    }
}
