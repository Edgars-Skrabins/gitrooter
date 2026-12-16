use std::ffi::OsString;
use std::path::PathBuf;

const FLAG_PREFIX: &str = "--";

pub fn repository_argument(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    args.into_iter()
        .find(|arg| !arg.to_string_lossy().starts_with(FLAG_PREFIX))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_means_no_repository() {
        assert_eq!(repository_argument(arguments(&[])), None);
    }

    #[test]
    fn the_first_plain_argument_is_the_repository() {
        assert_eq!(
            repository_argument(arguments(&["D:\\repos\\app", "other"])),
            Some(PathBuf::from("D:\\repos\\app"))
        );
    }

    #[test]
    fn flags_are_skipped() {
        assert_eq!(
            repository_argument(arguments(&["--verbose", "repo"])),
            Some(PathBuf::from("repo"))
        );
        assert_eq!(repository_argument(arguments(&["--gallery"])), None);
    }
}
