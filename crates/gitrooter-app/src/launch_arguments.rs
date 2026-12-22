use std::ffi::OsString;
use std::path::PathBuf;

const FLAG_PREFIX: &str = "--";
const GALLERY_FLAG: &str = "--gallery";
const ATTACHED_FLAG: &str = "--attached";
const ADD_TO_PATH_FLAG: &str = "--add-to-path";
const REMOVE_FROM_PATH_FLAG: &str = "--remove-from-path";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchCommand {
    Open {
        repository: Option<PathBuf>,
        attached: bool,
    },
    Gallery,
    AddToPath,
    RemoveFromPath,
}

pub fn launch_command(args: impl IntoIterator<Item = OsString>) -> LaunchCommand {
    let (flags, plain): (Vec<OsString>, Vec<OsString>) = args
        .into_iter()
        .partition(|arg| arg.to_string_lossy().starts_with(FLAG_PREFIX));
    let given = |flag: &str| flags.iter().any(|arg| arg == flag);
    if given(GALLERY_FLAG) {
        LaunchCommand::Gallery
    } else if given(ADD_TO_PATH_FLAG) {
        LaunchCommand::AddToPath
    } else if given(REMOVE_FROM_PATH_FLAG) {
        LaunchCommand::RemoveFromPath
    } else {
        LaunchCommand::Open {
            repository: plain.into_iter().next().map(absolute),
            attached: given(ATTACHED_FLAG),
        }
    }
}

pub fn attached_arguments(repository: PathBuf) -> [OsString; 2] {
    [OsString::from(ATTACHED_FLAG), repository.into_os_string()]
}

fn absolute(path: OsString) -> PathBuf {
    std::path::absolute(&path).unwrap_or_else(|_| PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(values: &[&str]) -> LaunchCommand {
        launch_command(values.iter().map(OsString::from))
    }

    fn open(repository: Option<PathBuf>, attached: bool) -> LaunchCommand {
        LaunchCommand::Open {
            repository,
            attached,
        }
    }

    #[test]
    fn the_first_plain_argument_is_the_repository() {
        let current = std::env::current_dir().unwrap();
        assert_eq!(
            command(&["app", "other"]),
            open(Some(current.join("app")), false)
        );
        assert_eq!(command(&["."]), open(Some(current), false));
        assert_eq!(command(&[]), open(None, false));
    }

    #[test]
    fn flags_are_not_repositories() {
        let current = std::env::current_dir().unwrap();
        assert_eq!(
            command(&["--verbose", "app"]),
            open(Some(current.join("app")), false)
        );
        assert_eq!(command(&["--gallery"]), LaunchCommand::Gallery);
        assert_eq!(command(&["--add-to-path"]), LaunchCommand::AddToPath);
        assert_eq!(
            command(&["--remove-from-path"]),
            LaunchCommand::RemoveFromPath
        );
        assert_eq!(
            launch_command(attached_arguments(current.clone())),
            open(Some(current), true)
        );
    }
}
