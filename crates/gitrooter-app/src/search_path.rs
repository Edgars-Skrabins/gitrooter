use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, RegType};
use winreg::{RegKey, RegValue};

const ENVIRONMENT_KEY: &str = "Environment";
const PATH_VALUE: &str = "Path";
const SEPARATOR: char = ';';
const BROADCAST_TIMEOUT_MILLIS: u32 = 1000;

pub fn add(folder: &Path) -> io::Result<()> {
    change(ENVIRONMENT_KEY, |path| with_folder(path, folder))
}

pub fn remove(folder: &Path) -> io::Result<()> {
    change(ENVIRONMENT_KEY, |path| without_folder(path, folder))
}

fn change(key: &str, edit: impl FnOnce(&str) -> String) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let key = user.open_subkey_with_flags(key, KEY_READ | KEY_WRITE)?;
    let (current, kind) = match key.get_raw_value(PATH_VALUE) {
        Ok(value) => (decode(&value.bytes)?, value.vtype),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (String::new(), RegType::REG_EXPAND_SZ)
        }
        Err(error) => return Err(error),
    };
    if !matches!(kind, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let changed = edit(&current);
    if changed == current {
        return Ok(());
    }
    key.set_raw_value(
        PATH_VALUE,
        &RegValue {
            bytes: encode(&changed).into(),
            vtype: kind,
        },
    )?;
    announce_change();
    Ok(())
}

fn with_folder(path: &str, folder: &Path) -> String {
    if path.split(SEPARATOR).any(|entry| is_folder(entry, folder)) {
        return path.to_owned();
    }
    let folder = folder.display();
    if path.is_empty() || path.ends_with(SEPARATOR) {
        format!("{path}{folder}")
    } else {
        format!("{path}{SEPARATOR}{folder}")
    }
}

fn without_folder(path: &str, folder: &Path) -> String {
    path.split(SEPARATOR)
        .filter(|entry| !is_folder(entry, folder))
        .collect::<Vec<_>>()
        .join(&SEPARATOR.to_string())
}

fn is_folder(entry: &str, folder: &Path) -> bool {
    let plain = |text: &str| {
        text.trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    plain(entry) == plain(&folder.to_string_lossy())
}

fn decode(bytes: &[u8]) -> io::Result<String> {
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    OsString::from_wide(&units)
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

fn encode(text: &str) -> Vec<u8> {
    wide(text).into_iter().flat_map(u16::to_le_bytes).collect()
}

fn wide(text: &str) -> Vec<u16> {
    OsString::from(text).encode_wide().chain([0]).collect()
}

fn announce_change() {
    let area = wide(ENVIRONMENT_KEY);
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            area.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            BROADCAST_TIMEOUT_MILLIS,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    const FOLDER: &str = r"C:\Apps\GitRooter";

    #[test]
    fn a_folder_is_added_once() {
        let folder = Path::new(FOLDER);
        assert_eq!(with_folder("", folder), FOLDER);
        assert_eq!(with_folder(r"C:\a", folder), format!(r"C:\a;{FOLDER}"));
        assert_eq!(with_folder(r"C:\a;", folder), format!(r"C:\a;{FOLDER}"));
        let present = r#"C:\a;"c:\apps\gitrooter\";D:\b"#;
        assert_eq!(with_folder(present, folder), present);
    }

    #[test]
    fn only_the_folder_is_removed() {
        let folder = Path::new(FOLDER);
        assert_eq!(
            without_folder(r"%HOME%\bin;c:\apps\gitrooter\;;D:\b;", folder),
            r"%HOME%\bin;;D:\b;"
        );
        assert_eq!(without_folder(FOLDER, folder), "");
    }

    #[test]
    fn long_paths_and_their_type_survive() {
        let name = format!(r"Software\GitRooterTest-{}", Uuid::new_v4());
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = user.create_subkey(&name).unwrap();
        let original = vec![r"%USERPROFILE%\some\long\folder"; 400].join(";");
        key.set_raw_value(
            PATH_VALUE,
            &RegValue {
                bytes: encode(&original).into(),
                vtype: RegType::REG_EXPAND_SZ,
            },
        )
        .unwrap();
        let folder = Path::new(FOLDER);
        change(&name, |path| with_folder(path, folder)).unwrap();
        let added = key.get_raw_value(PATH_VALUE).unwrap();
        change(&name, |path| without_folder(path, folder)).unwrap();
        let removed = key.get_raw_value(PATH_VALUE).unwrap();
        user.delete_subkey_all(&name).unwrap();
        assert_eq!(
            decode(&added.bytes).unwrap(),
            format!("{original};{FOLDER}")
        );
        assert_eq!(added.vtype, RegType::REG_EXPAND_SZ);
        assert_eq!(decode(&removed.bytes).unwrap(), original);
    }
}
