use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Result, ensure};
use semver::Version;

use super::CURRENT_VERSION;

const PKEXEC: &str = "/usr/bin/pkexec";
const APT_GET: &str = "/usr/bin/apt-get";

pub(crate) fn target() -> Result<PathBuf> {
    let executable = std::env::current_exe()?;
    ensure!(
        executable == Path::new("/usr/bin/clipo")
            && Path::new(PKEXEC).is_file()
            && Path::new(APT_GET).is_file(),
        "Clipo is not running from a supported Debian package installation"
    );
    Ok(executable)
}

pub(super) fn install(executable: &Path, package: &Path, version: &Version) -> Result<()> {
    ensure!(target()? == executable, "The installed application moved");
    ensure!(
        installed_version()? == CURRENT_VERSION,
        "The installed version has changed"
    );
    let output = Command::new(PKEXEC)
        .args(["--disable-internal-agent", APT_GET, "install", "-y", "--"])
        .arg(package)
        .output()?;
    ensure!(
        output.status.success(),
        "Clipo package installation failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    ensure!(
        installed_version()? == version.to_string(),
        "The package manager did not install the new version"
    );
    Ok(())
}

fn installed_version() -> Result<String> {
    let output = Command::new("/usr/bin/dpkg-query")
        .args(["-W", "-f=${Status}\n${Version}", "clipo"])
        .output()?;
    ensure!(
        output.status.success(),
        "Could not look up the installed Clipo package"
    );
    let status = String::from_utf8(output.stdout)?;
    let (state, version) = status.split_once('\n').unwrap_or_default();
    ensure!(
        state == "install ok installed",
        "Clipo is not fully installed"
    );
    Ok(version.to_owned())
}
