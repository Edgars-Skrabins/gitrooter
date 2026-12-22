use std::ffi::OsStr;
use std::path::Path;

use crate::windows::system_open::Platform;

const WINDOWS_PROGRAMS: [&str; 40] = [
    "appinstaller",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bat",
    "chm",
    "cmd",
    "com",
    "cpl",
    "diagcab",
    "exe",
    "gadget",
    "hta",
    "inf",
    "jar",
    "jse",
    "library-ms",
    "lnk",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "pif",
    "rdp",
    "reg",
    "scf",
    "scr",
    "search-ms",
    "settingcontent-ms",
    "url",
    "vbe",
    "vbs",
    "website",
    "ws",
    "wsc",
    "wsf",
    "wsh",
];
const MACOS_PROGRAMS: [&str; 11] = [
    "action", "app", "command", "fileloc", "inetloc", "jar", "pkg", "scpt", "terminal", "tool",
    "workflow",
];
const LINUX_PROGRAMS: [&str; 4] = ["appimage", "desktop", "jar", "run"];
const INTERPRETERS: [&str; 24] = [
    "bash",
    "bun",
    "cmd",
    "cscript",
    "deno",
    "git-bash",
    "java",
    "javaw",
    "lua",
    "mmc",
    "msiexec",
    "mshta",
    "node",
    "perl",
    "php",
    "powershell",
    "pwsh",
    "py",
    "pyw",
    "ruby",
    "rubyw",
    "sh",
    "wperl",
    "wscript",
];
const PYTHON: &str = "python";

pub fn runs_when_opened(path: &Path) -> bool {
    let platform = Platform::current();
    let target = std::fs::canonicalize(path);
    std::iter::once(path)
        .chain(target.as_deref().ok())
        .any(|path| {
            is_program(platform, path)
                || opening_program(path).is_some_and(|program| is_interpreter(&program))
        })
}

fn is_program(platform: Platform, path: &Path) -> bool {
    let programs: &[&str] = match platform {
        Platform::Windows => &WINDOWS_PROGRAMS,
        Platform::MacOs => &MACOS_PROGRAMS,
        Platform::Linux => &LINUX_PROGRAMS,
    };
    lowercase(path.extension()).is_some_and(|extension| programs.contains(&extension.as_str()))
}

fn is_interpreter(program: &Path) -> bool {
    lowercase(program.file_stem())
        .is_some_and(|name| INTERPRETERS.contains(&name.as_str()) || name.starts_with(PYTHON))
}

fn lowercase(name: Option<&OsStr>) -> Option<String> {
    Some(name?.to_string_lossy().to_lowercase())
}

#[cfg(windows)]
fn opening_program(path: &Path) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::UI::Shell::{
        ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
    };

    const LONGEST_PATH: usize = 32_768;

    let mut extension = std::ffi::OsString::from(".");
    extension.push(path.extension()?);
    let extension: Vec<u16> = extension.encode_wide().chain([0]).collect();
    let mut program = vec![0_u16; LONGEST_PATH];
    let mut length = u32::try_from(program.len()).ok()?;
    let found = unsafe {
        AssocQueryStringW(
            ASSOCF_NOTRUNCATE,
            ASSOCSTR_EXECUTABLE,
            extension.as_ptr(),
            std::ptr::null(),
            program.as_mut_ptr(),
            &raw mut length,
        )
    };
    let end = program.iter().position(|unit| *unit == 0)?;
    (found == 0).then(|| std::ffi::OsString::from_wide(&program[..end]).into())
}

#[cfg(target_os = "macos")]
fn opening_program(path: &Path) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    const EXECUTABLE: u32 = 0o111;

    let metadata = std::fs::metadata(path).ok()?;
    let runs = metadata.is_file() && metadata.permissions().mode() & EXECUTABLE != 0;
    runs.then(|| std::path::PathBuf::from("sh"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn opening_program(_path: &Path) -> Option<std::path::PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_recognised_by_their_ending() {
        for name in ["setup.exe", "RUN.BAT", "a/b.lnk", "x.txt.vbs", "keys.reg"] {
            assert!(is_program(Platform::Windows, Path::new(name)), "{name}");
        }
        for name in ["main.rs", "exe", "notes.txt", "README", "a.exe/readme.md"] {
            assert!(!is_program(Platform::Windows, Path::new(name)), "{name}");
        }
        assert!(is_program(Platform::MacOs, Path::new("start.command")));
        assert!(is_program(Platform::Linux, Path::new("tool.desktop")));
        assert!(!is_program(Platform::Linux, Path::new("setup.exe")));
    }

    #[test]
    fn scripts_are_recognised_by_the_program_that_opens_them() {
        for name in ["wscript.exe", "Python3.13.exe", "bin/node", "PY.EXE"] {
            assert!(is_interpreter(Path::new(name)), "{name}");
        }
        for name in ["Code.exe", "notepad.exe", "shell-editor.exe", ""] {
            assert!(!is_interpreter(Path::new(name)), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_the_program_that_opens_a_file() {
        assert!(opening_program(Path::new("a.vbs")).is_some());
        assert!(opening_program(Path::new("no-extension")).is_none());
        assert!(!runs_when_opened(Path::new("notes.txt")));
    }
}
