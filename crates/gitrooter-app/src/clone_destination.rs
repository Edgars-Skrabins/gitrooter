use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub fn unique_destination(root: &Path, name: &str) -> PathBuf {
    let mut candidate = root.join(name);
    let mut suffix = 2u32;
    while is_occupied(&candidate) {
        candidate = root.join(format!("{name}-{suffix}"));
        suffix += 1;
    }
    candidate
}

pub fn create_destination(root: &Path, name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let mut candidate = root.join(name);
    let mut suffix = 2u32;
    loop {
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                candidate = root.join(format!("{name}-{suffix}"));
                suffix += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

fn is_occupied(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn free_name_is_used_as_is() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            unique_destination(dir.path(), "hello"),
            dir.path().join("hello")
        );
    }

    #[test]
    fn missing_root_is_not_an_obstacle() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("not").join("yet");
        assert_eq!(unique_destination(&root, "hello"), root.join("hello"));
    }

    #[test]
    fn existing_folders_get_a_numeric_suffix() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("hello")).unwrap();
        assert_eq!(
            unique_destination(dir.path(), "hello"),
            dir.path().join("hello-2")
        );
        fs::create_dir(dir.path().join("hello-2")).unwrap();
        fs::write(dir.path().join("hello-3"), "file").unwrap();
        assert_eq!(
            unique_destination(dir.path(), "hello"),
            dir.path().join("hello-4")
        );
    }

    #[test]
    fn creates_a_fresh_folder_each_time() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("root");
        let first = create_destination(&root, "hello").unwrap();
        fs::write(root.join("hello-2"), "file").unwrap();
        let second = create_destination(&root, "hello").unwrap();
        assert_eq!(first, root.join("hello"));
        assert_eq!(second, root.join("hello-3"));
        assert!(second.is_dir());
        assert!(fs::read_dir(&second).unwrap().next().is_none());
    }

    #[test]
    fn suffix_starts_over_for_each_name() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("hello")).unwrap();
        fs::create_dir(dir.path().join("hello-2")).unwrap();
        assert_eq!(
            unique_destination(dir.path(), "world"),
            dir.path().join("world")
        );
    }
}
