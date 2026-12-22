use std::ffi::{CStr, c_char};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

struct Wine {
    version: String,
    host: String,
}

fn wine() -> Option<&'static Wine> {
    static IS: OnceLock<Option<Wine>> = OnceLock::new();
    IS.get_or_init(|| {
        // SAFETY: lookups in ntdll, which is always there. The two are Wine's own and give C strings that stay.
        unsafe {
            let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
            if ntdll.is_null() {
                return None;
            }
            let text = |p: *const c_char| if p.is_null() { "?".to_owned() } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
            let version = GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast())?;
            let version = text(std::mem::transmute::<_, unsafe extern "C" fn() -> *const c_char>(version)());
            let (mut system, mut release) = (std::ptr::null(), std::ptr::null());
            if let Some(host) = GetProcAddress(ntdll, c"wine_get_host_version".as_ptr().cast()) {
                std::mem::transmute::<_, unsafe extern "C" fn(*mut *const c_char, *mut *const c_char)>(host)(&mut system, &mut release);
            }
            Some(Wine { version, host: format!("{} {}", text(system), text(release)) })
        }
    })
    .as_ref()
}

pub fn on() -> bool {
    wine().is_some()
}

pub fn line() -> Option<String> {
    let w = wine()?;
    let is = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let desktop = is("WINE_HOST_XDG_CURRENT_DESKTOP").or_else(|| is("XDG_CURRENT_DESKTOP")).unwrap_or_else(|| "?".into());
    let gamescope = is("GAMESCOPE_WAYLAND_DISPLAY").is_some() || desktop.eq_ignore_ascii_case("gamescope");
    let wayland = is("PROTON_ENABLE_WAYLAND").is_some_and(|v| v != "0");
    Some(format!("linux: Wine {} on {}, desktop {desktop}{}{}", w.version, w.host, if gamescope { ", in Gamescope" } else { "" }, if wayland { ", Wayland driver asked for" } else { "" }))
}

pub fn write(at: usize, what: &[u8]) -> bool {
    let mut put = 0;
    // SAFETY: from a buffer of ours; Wine checks where it goes before it copies, and a bad address fails the call.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), what.as_ptr().cast(), at as _, what.len(), &mut put) };
    ok != 0 && put == what.len()
}

const MINE: &str = "my-code.txt";
const THEIRS: &str = "friend-code.txt";

pub fn keep_code(dir: &Path, code: &str) -> bool {
    on() && kept(dir, code)
}

fn kept(dir: &Path, code: &str) -> bool {
    let done = fs::write(dir.join(MINE), code);
    crate::game::note(&match &done {
        Ok(()) => format!("linux: the join code is in {MINE} too"),
        Err(e) => format!("linux: the join code couldn't be written to {MINE}: {e}"),
    });
    done.is_ok()
}

pub fn friends_code(dir: &Path) -> Option<String> {
    on().then(|| from_file(dir)).flatten()
}

fn from_file(dir: &Path) -> Option<String> {
    let code = fs::read_to_string(dir.join(THEIRS)).ok().filter(|c| crate::link::parse_code(c).is_ok());
    crate::game::note(&format!("linux: no join code on the clipboard, {} in {THEIRS}", if code.is_some() { "but one" } else { "nor one" }));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_is_not_taken_for_wine() {
        assert_eq!(on(), line().is_some());
        if std::env::var_os("WINEUSERNAME").is_none() {
            let nowhere = Path::new(r"C:\nowhere");
            assert!(!on() && !keep_code(nowhere, "x") && friends_code(nowhere).is_none());
        }
    }

    #[test]
    fn bytes_are_written_where_that_can_be_and_nowhere_else() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READONLY, VirtualAlloc};
        let mut there = [1u8; 8];
        assert!(write(there.as_mut_ptr() as usize + 2, &[7, 8, 9]));
        assert_eq!(there, [1, 1, 7, 8, 9, 1, 1, 1]);
        // SAFETY: a page of our own.
        let fixed = unsafe { VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY) } as usize;
        assert!(fixed != 0 && !write(fixed, &[1]) && !write(16, &[1]));
        assert_eq!(crate::world::bytes(fixed, 1), Some(vec![0]));
    }

    #[test]
    fn a_code_goes_through_the_files_and_nonsense_does_not() {
        let dir = std::env::temp_dir().join(format!("duomp-wine-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(from_file(&dir).is_none());
        assert!(kept(&dir, "a code") && fs::read_to_string(dir.join(MINE)).unwrap() == "a code");
        fs::write(dir.join(THEIRS), "no code at all").unwrap();
        assert!(from_file(&dir).is_none());
        assert!(!kept(&dir.join("not there"), "a code"));
        let _ = fs::remove_dir_all(&dir);
    }
}
