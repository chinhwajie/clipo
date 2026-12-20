use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

#[cfg_attr(target_os = "macos", path = "updates/macos.rs")]
#[cfg_attr(target_os = "windows", path = "updates/windows.rs")]
#[cfg_attr(target_os = "linux", path = "updates/linux.rs")]
mod installer;

#[cfg(target_os = "windows")]
pub(crate) use installer::remove_previous_executable;
pub(crate) use installer::target as install_target;

pub(crate) const RELEASES_URL: &str = "https://github.com/chinhwajie/clipo/releases";
pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_API: &str = "https://api.github.com/repos/chinhwajie/clipo/releases/latest";
const MAX_PACKAGE_SIZE: u64 = 256 * 1024 * 1024;

fn fixture_origin() -> Option<String> {
    #[cfg(test)]
    return std::env::var("CLIPO_UPDATE_TEST_ORIGIN").ok();
    #[cfg(not(test))]
    None
}

#[derive(Clone, Debug)]
pub(crate) struct Update {
    pub version: Version,
    pub installer_url: String,
    package: String,
    size: u64,
    digest: Option<[u8; 32]>,
}

pub(crate) struct DownloadedUpdate {
    pub update: Update,
    directory: TempDir,
}

impl DownloadedUpdate {
    pub fn install(&self, target: &Path) -> Result<PathBuf> {
        let root = crate::core::settings::file::data_directory()?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("update.lock"))?;
        lock.try_lock()
            .context("Another Clipo update is in progress")?;
        installer::install(
            target,
            &self.directory.path().join(&self.update.package),
            &self.update.version,
        )?;
        Ok(target.to_owned())
    }
}

impl Update {
    pub fn can_download(&self) -> bool {
        self.digest.is_some() && (1..=MAX_PACKAGE_SIZE).contains(&self.size)
    }

    pub fn download(&self) -> Result<DownloadedUpdate> {
        ensure!(
            self.can_download(),
            "Missing or invalid release asset metadata"
        );
        let mut directory = tempfile::Builder::new();
        directory.prefix("clipo-update-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            directory.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = directory.tempdir()?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(fixture_origin().is_none())
            .max_redirects(3)
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        let mut response = agent
            .get(&self.installer_url)
            .header("User-Agent", concat!("Clipo/", env!("CARGO_PKG_VERSION")))
            .header("Accept-Encoding", "identity")
            .call()?;
        let mut package = File::create(directory.path().join(&self.package))?;
        copy_verified(
            response.body_mut().as_reader(),
            &mut package,
            self.size,
            self.digest.as_ref().context("Missing SHA-256 digest")?,
        )?;
        package.sync_all()?;
        Ok(DownloadedUpdate {
            update: self.clone(),
            directory,
        })
    }
}

fn copy_verified(
    input: impl Read,
    mut output: impl Write,
    size: u64,
    digest: &[u8; 32],
) -> Result<()> {
    let mut input = input.take(size + 1);
    let mut hash = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    let mut written = 0;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        written += count as u64;
        ensure!(written <= size, "Update exceeds its expected size");
        hash.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    ensure!(written == size, "Incomplete update package");
    ensure!(
        hash.finalize().as_slice() == digest,
        "Update failed SHA-256 verification"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

pub(crate) fn check() -> Result<Option<Update>> {
    let fixture = fixture_origin();
    let fixture_api = fixture.as_ref().map(|origin| format!("{origin}/latest"));
    let config = ureq::Agent::config_builder()
        .https_only(fixture.is_none())
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    let agent: ureq::Agent = config.into();
    let release: Release = agent
        .get(fixture_api.as_deref().unwrap_or(LATEST_API))
        .header("User-Agent", concat!("Clipo/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_json()?;
    let mut update = select_update(
        release,
        &Version::parse(CURRENT_VERSION)?,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?;
    if let (Some(update), Some(origin)) = (&mut update, fixture) {
        update.installer_url = format!("{origin}/download/v{}/{}", update.version, update.package);
    }
    Ok(update)
}

fn select_update(
    release: Release,
    installed: &Version,
    os: &str,
    arch: &str,
) -> Result<Option<Update>> {
    ensure!(!release.draft && !release.prerelease, "No stable release");
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .context("Invalid release tag")?,
    )?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Invalid stable version"
    );
    if version <= *installed {
        return Ok(None);
    }
    let package = match (os, arch) {
        ("macos", "aarch64") => format!("Clipo-{version}-macos-arm64.dmg"),
        ("windows", "x86_64") => format!("Clipo-{version}-windows-amd64.exe"),
        ("linux", "x86_64") => format!("clipo_{version}_amd64.deb"),
        _ => anyhow::bail!("No installer for this platform"),
    };
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == package && asset.state == "uploaded")
        .context("The release does not contain an installer for this platform")?;
    let digest = asset.digest.as_deref().and_then(|value| {
        let mut digest = [0; 32];
        hex::decode_to_slice(value.strip_prefix("sha256:")?, &mut digest).ok()?;
        Some(digest)
    });

    // Build the link from the fixed repository, parsed version, and known
    // package name. The API response does not choose a download destination.
    Ok(Some(Update {
        installer_url: format!("{RELEASES_URL}/download/v{version}/{package}"),
        version,
        package,
        size: asset.size,
        digest,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, asset: &str) -> Release {
        Release {
            tag_name: tag.to_owned(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: asset.to_owned(),
                state: "uploaded".to_owned(),
                size: 3,
                digest: Some(format!("sha256:{ABC_SHA256}")),
            }],
        }
    }

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn rejects_incomplete_oversized_and_modified_update_packages() {
        let mut output = Vec::new();
        let mut digest = [0; 32];
        hex::decode_to_slice(ABC_SHA256, &mut digest).unwrap();
        copy_verified(&b"abc"[..], &mut output, 3, &digest).unwrap();
        assert_eq!(output, b"abc");
        for bytes in [&b"ab"[..], &b"abcd"[..], &b"abd"[..]] {
            assert!(copy_verified(bytes, std::io::sink(), 3, &digest).is_err());
        }
    }

    #[test]
    fn only_offers_newer_releases_with_the_right_installer() {
        let installed = Version::new(0, 2, 1);
        let update = select_update(
            release("v0.2.10", "Clipo-0.2.10-macos-arm64.dmg"),
            &installed,
            "macos",
            "aarch64",
        )
        .unwrap()
        .unwrap();
        assert_eq!(update.version, Version::new(0, 2, 10));
        assert!(update.can_download());
        assert_eq!(
            update.installer_url,
            format!("{RELEASES_URL}/download/v0.2.10/Clipo-0.2.10-macos-arm64.dmg")
        );
        assert!(
            select_update(release("v0.2.0", ""), &installed, "macos", "aarch64")
                .unwrap()
                .is_none()
        );
        assert!(
            select_update(
                release("v0.2.10", "Clipo-0.2.10-windows-amd64.exe"),
                &installed,
                "linux",
                "x86_64",
            )
            .is_err()
        );
        assert!(
            select_update(
                release("v0.2.10-rc.1", "Clipo-0.2.10-macos-arm64.dmg"),
                &installed,
                "macos",
                "aarch64",
            )
            .is_err()
        );
    }
}
