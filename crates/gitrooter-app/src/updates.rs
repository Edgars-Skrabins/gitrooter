use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use anyhow::bail;
use gitrooter_github::{Release, ReleaseAsset, ReleaseFeed};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;

const DIGEST_PREFIX: &str = "sha256:";
const INSTALLER_SUFFIX: &str = "_x64-setup.exe";
const PORTABLE_SUFFIX: &str = "_x64-portable.exe";
const UNINSTALLER: &str = "uninstall.exe";
const INSTALLER_FILE: &str = "gitrooter-setup.exe";
const NEW_EXTENSION: &str = "new";
const OLD_EXTENSION: &str = "old";
const REMOVE_ATTEMPTS: u32 = 5;
const REMOVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installation {
    Installed { executable: PathBuf },
    Portable { executable: PathBuf },
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub page: String,
    pub package: Option<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyUpdate {
    installation: Installation,
    package: PathBuf,
}

impl Installation {
    pub fn detect() -> Installation {
        match std::env::current_exe() {
            Ok(executable) if cfg!(all(windows, target_arch = "x86_64")) => Self::of(executable),
            _ => Installation::Unsupported,
        }
    }

    fn of(executable: PathBuf) -> Installation {
        if executable.with_file_name(UNINSTALLER).is_file() {
            Installation::Installed { executable }
        } else {
            Installation::Portable { executable }
        }
    }

    fn package_suffix(&self) -> Option<&'static str> {
        match self {
            Installation::Installed { .. } => Some(INSTALLER_SUFFIX),
            Installation::Portable { .. } => Some(PORTABLE_SUFFIX),
            Installation::Unsupported => None,
        }
    }

    pub fn package_path(&self, updates_dir: &Path) -> PathBuf {
        match self {
            Installation::Portable { executable } => {
                with_extra_extension(executable, NEW_EXTENSION)
            }
            _ => updates_dir.join(INSTALLER_FILE),
        }
    }

    pub fn remove_leftovers(&self, updates_dir: &Path) {
        let mut leftovers = vec![updates_dir.join(INSTALLER_FILE)];
        if let Installation::Portable { executable } = self {
            leftovers.push(with_extra_extension(executable, NEW_EXTENSION));
            leftovers.push(with_extra_extension(executable, OLD_EXTENSION));
        }
        for leftover in leftovers {
            if let Err(error) = remove_when_free(&leftover) {
                tracing::warn!(%error, path = %leftover.display(), "could not remove an old update file");
            }
        }
    }
}

fn remove_when_free(path: &Path) -> io::Result<()> {
    let mut attempts = REMOVE_ATTEMPTS;
    loop {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) if attempts > 1 => {
                attempts -= 1;
                thread::sleep(REMOVE_DELAY);
            }
            removed => return removed,
        }
    }
}

pub fn newer_release(
    current: &str,
    installation: &Installation,
    release: &Release,
) -> Option<Update> {
    let version = release.tag.strip_prefix('v').unwrap_or(&release.tag);
    if version_numbers(version)? <= version_numbers(current)? {
        return None;
    }
    let package = installation.package_suffix().and_then(|suffix| {
        release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with(suffix) && checksum(asset).is_some())
    });
    Some(Update {
        version: version.to_owned(),
        page: release.page.clone(),
        package: package.cloned(),
    })
}

fn version_numbers(version: &str) -> Option<[u64; 3]> {
    let numbers: Vec<u64> = version
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    numbers.try_into().ok()
}

fn checksum(asset: &ReleaseAsset) -> Option<&str> {
    asset.digest.as_deref()?.strip_prefix(DIGEST_PREFIX)
}

pub async fn download(
    feed: &ReleaseFeed,
    package: &ReleaseAsset,
    target: &Path,
    progress: &UnboundedSender<f32>,
) -> anyhow::Result<()> {
    let downloaded = write_package(feed, package, target, progress).await;
    if downloaded.is_err() {
        let _ = fs::remove_file(target);
    }
    downloaded
}

async fn write_package(
    feed: &ReleaseFeed,
    package: &ReleaseAsset,
    target: &Path,
    progress: &UnboundedSender<f32>,
) -> anyhow::Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = File::create(target)?;
    let mut download = feed.download(package).await?;
    let mut hasher = Sha256::new();
    let mut received = 0_u64;
    while let Some(chunk) = download.chunk().await? {
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        received += chunk.len() as u64;
        let _ = progress.send((received as f64 / package.size.max(1) as f64).min(1.0) as f32);
    }
    file.sync_all()?;
    let found: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !checksum(package).is_some_and(|expected| expected.eq_ignore_ascii_case(&found)) {
        bail!("the downloaded file does not match the one on GitHub");
    }
    Ok(())
}

impl ReadyUpdate {
    pub fn new(installation: Installation, package: PathBuf) -> ReadyUpdate {
        ReadyUpdate {
            installation,
            package,
        }
    }

    pub fn start(&self) -> io::Result<()> {
        match &self.installation {
            Installation::Installed { executable } => {
                let mut installer = Command::new(&self.package);
                installer.args(["/P", "/R", "/NS"]);
                install_into(&mut installer, executable.parent());
                installer.spawn()?;
            }
            Installation::Portable { executable } => {
                replace_executable(executable, &self.package)?;
                Command::new(executable).spawn()?;
            }
            Installation::Unsupported => return Err(io::ErrorKind::Unsupported.into()),
        }
        Ok(())
    }
}

#[cfg(windows)]
fn install_into(installer: &mut Command, folder: Option<&Path>) {
    use std::os::windows::process::CommandExt;
    if let Some(folder) = folder {
        let mut argument = std::ffi::OsString::from("/D=");
        argument.push(folder);
        installer.raw_arg(argument);
    }
}

#[cfg(not(windows))]
fn install_into(_installer: &mut Command, _folder: Option<&Path>) {}

fn replace_executable(executable: &Path, package: &Path) -> io::Result<()> {
    let old = with_extra_extension(executable, OLD_EXTENSION);
    fs::rename(executable, &old)?;
    if let Err(error) = fs::rename(package, executable) {
        fs::rename(&old, executable)?;
        return Err(error);
    }
    Ok(())
}

fn with_extra_extension(path: &Path, extension: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use gitrooter_github::{GitHubAuth, GitHubConfig, KeyringTokenStore};
    use tempfile::TempDir;
    use tokio::sync::mpsc::unbounded_channel;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn asset(name: &str, digest: Option<&str>) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://github.com/{name}"),
            size: 5,
            digest: digest.map(str::to_owned),
        }
    }

    fn release(tag: &str, digest: Option<&str>) -> Release {
        Release {
            tag: tag.to_owned(),
            page: "https://github.com/release".to_owned(),
            assets: vec![
                asset("SHA256SUMS.txt", digest),
                asset("gitrooter_1.10.0_x64-portable.exe", digest),
                asset("gitrooter_1.10.0_x64-setup.exe", digest),
            ],
        }
    }

    fn installed() -> Installation {
        Installation::Installed {
            executable: PathBuf::from("gitrooter.exe"),
        }
    }

    fn portable(executable: PathBuf) -> Installation {
        Installation::Portable { executable }
    }

    #[test]
    fn only_newer_versions_are_updates() {
        let newer = |current: &str, tag: &str| {
            newer_release(current, &installed(), &release(tag, Some("sha256:1")))
                .map(|update| update.version)
        };
        assert_eq!(newer("1.9.0", "v1.10.0").as_deref(), Some("1.10.0"));
        assert_eq!(newer("1.10.0", "v1.10.0"), None);
        assert_eq!(newer("2.0.0", "v1.10.0"), None);
        assert_eq!(newer("1.0.0", "nightly"), None);
        assert_eq!(newer("1.0.0", "v1.10.0-beta"), None);
    }

    #[test]
    fn the_package_fits_the_installation() {
        let package = |installation: &Installation, digest| {
            newer_release("1.0.0", installation, &release("v1.10.0", digest))
                .unwrap()
                .package
                .map(|package| package.name)
        };
        let digest = Some("sha256:1");
        assert_eq!(
            package(&installed(), digest).as_deref(),
            Some("gitrooter_1.10.0_x64-setup.exe")
        );
        assert_eq!(
            package(&portable(PathBuf::from("gitrooter.exe")), digest).as_deref(),
            Some("gitrooter_1.10.0_x64-portable.exe")
        );
        assert_eq!(package(&Installation::Unsupported, digest), None);
        assert_eq!(package(&installed(), None), None);
    }

    #[test]
    fn an_uninstaller_marks_an_installed_app() {
        let dir = TempDir::new().unwrap();
        let executable = dir.path().join("gitrooter.exe");
        assert_eq!(
            Installation::of(executable.clone()),
            portable(executable.clone())
        );
        fs::write(dir.path().join(UNINSTALLER), "").unwrap();
        assert_eq!(
            Installation::of(executable.clone()),
            Installation::Installed { executable }
        );
    }

    #[test]
    fn the_portable_app_is_replaced_or_kept() {
        let dir = TempDir::new().unwrap();
        let executable = dir.path().join("gitrooter.exe");
        fs::write(&executable, "first").unwrap();
        let installation = portable(executable.clone());
        let package = installation.package_path(dir.path());
        assert!(replace_executable(&executable, &package).is_err());
        assert_eq!(fs::read_to_string(&executable).unwrap(), "first");
        fs::write(&package, "second").unwrap();
        replace_executable(&executable, &package).unwrap();
        assert_eq!(fs::read_to_string(&executable).unwrap(), "second");
        installation.remove_leftovers(dir.path());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn downloads_with_a_wrong_checksum_are_dropped() {
        let server = MockServer::start().await;
        Mock::given(path("/package"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"hello"))
            .mount(&server)
            .await;
        let config = GitHubConfig {
            api_base: server.uri(),
        };
        let feed = GitHubAuth::new(config, Box::new(KeyringTokenStore::new())).releases();
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("updates").join("package");
        let (progress, mut reported) = unbounded_channel();
        let mut package = asset("package", Some(&format!("{DIGEST_PREFIX}{HELLO_SHA256}")));
        package.url = format!("{}/package", server.uri());
        download(&feed, &package, &target, &progress).await.unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "hello");
        assert_eq!(reported.recv().await, Some(1.0));
        package.digest = Some(format!("{DIGEST_PREFIX}{}", "0".repeat(64)));
        assert!(download(&feed, &package, &target, &progress).await.is_err());
        assert!(!target.exists());
    }
}
