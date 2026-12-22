use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use anyhow::{Context, Result, ensure};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, SW_SHOWNORMAL};

use crate::ports::{How, Port};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}

fn path_of(id: u32) -> Option<PathBuf> {
    let (mut buf, mut n) = ([0u16; 1024], 1024);
    // SAFETY: a handle we own, closed here, and our buffer with its size.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if h.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| PathBuf::from(text(&buf[..n as usize])))
    }
}

pub fn game_runs(port: &Port) -> bool {
    // SAFETY: a snapshot we own, closed here, and an entry with its size set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut more, mut found) = (Process32FirstW(snap, &mut p) != 0, false);
        while more && !found {
            let name = text(&p.szExeFile);
            found = port.is_game(&name, None) && port.is_game(&name, path_of(p.th32ProcessID).as_deref());
            more = Process32NextW(snap, &mut p) != 0;
        }
        CloseHandle(snap);
        found
    }
}

pub fn drives() -> Vec<PathBuf> {
    const FIXED: u32 = 3;
    // SAFETY: no pointers but a path that ends in a nought.
    unsafe {
        let all = GetLogicalDrives();
        (0..26u8).filter(|i| all >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i) as char)).filter(|d| GetDriveTypeW(wide(d).as_ptr()) == FIXED).map(PathBuf::from).collect()
    }
}

pub fn installed() -> Vec<PathBuf> {
    const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut found = vec![];
    // SAFETY: a key we own, closed here, and our buffers with their sizes.
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(LIST).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return found;
        }
        for i in 0..2000 {
            let (mut name, mut n) = ([0u16; 256], 256);
            if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            if !text(&name).to_lowercase().contains("vodka") {
                continue;
            }
            let (mut at, mut size) = ([0u16; 1024], 2048);
            if RegGetValueW(key, name.as_ptr(), wide("InstallLocation").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), at.as_mut_ptr().cast(), &mut size) == 0 {
                found.push(PathBuf::from(text(&at)));
            }
        }
        RegCloseKey(key);
    }
    found
}

pub fn open(what: impl AsRef<OsStr>, folder: Option<&Path>, small: bool) -> Result<()> {
    let (verb, what, folder) = (wide("open"), wide(what), folder.map(wide));
    // SAFETY: strings that end in a nought, alive over the call.
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), std::ptr::null(), folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()),
            if small { SW_SHOWMINNOACTIVE } else { SW_SHOWNORMAL })
    } as usize;
    ensure!(r > 32, "Windows couldn't open it ({r})");
    Ok(())
}

pub fn play(port: &Port) -> Result<(String, Option<Child>)> {
    let name = port.kind.name();
    let mut child = None;
    match port.how() {
        How::Game { file, args } => {
            if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
                open(&file, Some(&port.folder), true)?;
            } else {
                const NO_WINDOW: u32 = 0x0800_0000;
                child = Some(Command::new(&file).args(&args).current_dir(&port.folder).creation_flags(NO_WINDOW).spawn().with_context(|| format!("Couldn't start {}", file.display()))?);
            }
            Ok((format!("Starting the game through {name}. This can take a few minutes."), child))
        }
        How::Setup(file) => {
            open(&file, Some(&port.folder), false)?;
            Ok((format!("{name} doesn't know where your game is yet. Choose its folder in the window that opened, then press Play again."), None))
        }
        How::Launcher(file) => {
            open(&file, file.parent(), false)?;
            Ok((format!("{name}'s own launcher is open. Start the game from there."), None))
        }
        How::Unknown => anyhow::bail!("Press the port button, then \"Choose your port\", and pick the file you normally start {name} with."),
    }
}

pub fn choose(owner: HWND) -> Option<PathBuf> {
    let (mut file, title) = ([0u16; 2048], wide("Choose the file you start your port with"));
    let kinds = wide("Port (*.exe, *.cmd, *.bat)\0*.exe;*.cmd;*.bat\0");
    // SAFETY: a plain structure, and buffers that outlive the call.
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = kinds.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.lpstrTitle = title.as_ptr();
        o.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
        (GetOpenFileNameW(&mut o) != 0).then(|| PathBuf::from(text(&file)))
    }
}
