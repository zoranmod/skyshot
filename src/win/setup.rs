//! Installing Skyshot into Program Files and removing it again.
//!
//! There is no separate installer program: the same exe does it. Named "Skyshot-Setup.exe" it
//! offers to install itself when it is opened; the Install button in the tray panel does the
//! same. Writing to Program Files needs administrator rights, so that part runs in a second,
//! elevated copy of the exe (Windows asks for consent), and everything that belongs to the user
//! (settings, starting with Windows) stays in the ordinary one.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Skyshot";
const NO_WINDOW: u32 = 0x0800_0000;

fn env_dir(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_default())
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

fn message(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Skyshot").as_ptr(), flags | MB_TOPMOST) }
}

/// Runs this exe again as administrator with the given arguments and waits for it.
/// None when the consent prompt was declined.
fn elevated(args: &str, wait: bool) -> Option<u32> {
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
        let mut code = 0u32;
        if wait {
            WaitForSingleObject(info.hProcess, 120_000);
            GetExitCodeProcess(info.hProcess, &mut code);
        }
        CloseHandle(info.hProcess);
        Some(code)
    }
}

/// Stops every running Skyshot except the two processes of this install or uninstall.
fn stop_others(keep: u32) {
    let _ = std::process::Command::new("taskkill.exe")
        .args(["/F", "/IM", "skyshot.exe", "/FI", &format!("PID ne {keep}"), "/FI", &format!("PID ne {}", std::process::id())])
        .creation_flags(NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(400));
}

/// Deletes a folder a moment from now, once the programs in it have quit.
fn remove_dir_later(dir: &Path) {
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
        .creation_flags(NO_WINDOW)
        .current_dir(std::env::temp_dir())
        .spawn();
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

/// The administrator's part of installing (`--install-elevated <pid of the asking process>`).
/// Returns the process exit code: 0 when it worked.
pub fn install_elevated(asker: u32) -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    let dir = program_dir();
    let dst = dir.join("skyshot.exe");
    stop_others(asker);
    if std::fs::create_dir_all(&dir).is_err() {
        return 1;
    }
    if !same(&exe, &dst) && std::fs::copy(&exe, &dst).is_err() {
        return 1;
    }
    shortcut(&common_shortcut(), &dst);
    unsafe {
        // The entry under "Installed apps", with its Uninstall button.
        reg_str("DisplayName", "Skyshot");
        reg_str("DisplayVersion", env!("CARGO_PKG_VERSION"));
        reg_str("Publisher", "Skyshot (open source)");
        reg_str("DisplayIcon", &dst.to_string_lossy());
        reg_str("InstallLocation", &dir.to_string_lossy());
        reg_str("UninstallString", &format!("\"{}\" --uninstall", dst.display()));
        reg_str("URLInfoAbout", "https://github.com/zoranmod/skyshot");
        reg_num("NoModify", 1);
        reg_num("NoRepair", 1);
        reg_num("EstimatedSize", std::fs::metadata(&dst).map(|m| (m.len() / 1024) as u32).unwrap_or(1024));
    }
    0
}

/// Installs into Program Files and starts the installed copy. `fresh` is the Setup download:
/// it also switches on starting with Windows. False when it did not happen.
pub fn install(fresh: bool) -> bool {
    let Some(code) = elevated(&format!("--install-elevated {}", std::process::id()), true) else { return false };
    if code != 0 {
        message("Skyshot could not be installed into Program Files.", MB_OK | MB_ICONWARNING);
        return false;
    }
    let dst = program_dir().join("skyshot.exe");
    // What an earlier per-user install left behind.
    let _ = std::fs::remove_file(user_shortcut());
    if old_dir().is_dir() {
        remove_dir_later(&old_dir());
    }
    if fresh || crate::autostart_on() {
        crate::write_autostart(&dst);
    }
    crate::release_instance_lock();
    let _ = std::process::Command::new(&dst).spawn();
    true
}

/// Opened as "Skyshot-Setup.exe": ask, install, done.
pub fn run_setup() {
    let ask = message(
        "Install Skyshot on this PC?\n\nIt goes into Program Files, gets a Start menu entry and starts with Windows (you can switch that off in its tray panel). Windows will ask for permission.",
        MB_OKCANCEL | MB_ICONINFORMATION,
    );
    if ask == IDOK && install(true) {
        message("Skyshot is installed and running. Look for the feather in the tray, or press Print Screen.", MB_OK | MB_ICONINFORMATION);
    }
}

/// The administrator's part of removing (`--uninstall-elevated <pid of the asking process>`).
pub fn uninstall_elevated(asker: u32) -> i32 {
    // (the asking process quits by itself right after starting this one)
    std::thread::sleep(std::time::Duration::from_millis(600));
    stop_others(asker);
    unsafe {
        RegDeleteTreeW(HKEY_LOCAL_MACHINE, wide(UNINSTALL_KEY).as_ptr());
    }
    let _ = std::fs::remove_file(common_shortcut());
    remove_dir_later(&program_dir());
    0
}

/// Removes Skyshot from this PC after asking: the autostart entry, the Start menu entry, the
/// settings and the program folder. Screenshots and recordings are left alone.
pub fn uninstall() {
    let ask = message(
        "Remove Skyshot from this PC?\n\nYour screenshots and recordings stay where they are.",
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    );
    if ask != IDYES {
        return;
    }
    let in_program_files = exe_dir().map(|d| same(&d, &program_dir())).unwrap_or(false);
    if in_program_files && elevated(&format!("--uninstall-elevated {}", std::process::id()), false).is_none() {
        return; // permission was declined: nothing is removed
    }
    crate::remove_run_entry();
    let _ = std::fs::remove_file(user_shortcut());
    let _ = std::fs::remove_dir_all(env_dir("APPDATA").join("Skyshot"));
    if !in_program_files {
        if let Some(d) = exe_dir().filter(|d| same(d, &old_dir())) {
            remove_dir_later(&d);
        }
    }
    unsafe {
        let tray = crate::tray_hwnd();
        if !tray.is_null() {
            DestroyWindow(tray);
        }
    }
}
