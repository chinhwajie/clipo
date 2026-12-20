use std::time::Duration;

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;

pub(crate) const RELEASES_URL: &str = "https://github.com/chinhwajie/clipo/releases";
pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_API: &str = "https://api.github.com/repos/chinhwajie/clipo/releases/latest";

#[derive(Debug)]
pub(crate) struct Update {
    pub version: Version,
    pub installer_url: String,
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
}

pub(crate) fn check() -> Result<Option<Update>> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    let agent: ureq::Agent = config.into();
    let release: Release = agent
        .get(LATEST_API)
        .header("User-Agent", concat!("Clipo/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_json()?;
    select_update(
        release,
        &Version::parse(CURRENT_VERSION)?,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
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
    ensure!(
        release
            .assets
            .iter()
            .any(|asset| asset.name == package && asset.state == "uploaded"),
        "The release does not contain an installer for this platform"
    );

    // Build the link from the fixed repository, parsed version, and known
    // package name. The API response does not choose a download destination.
    Ok(Some(Update {
        installer_url: format!("{RELEASES_URL}/download/v{version}/{package}"),
        version,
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
            }],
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
