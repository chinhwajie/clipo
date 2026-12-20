use std::{
    ffi::CString,
    io,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use semver::Version;

use super::CURRENT_VERSION;

pub(crate) fn target() -> Result<PathBuf> {
    let executable = std::env::current_exe()?.canonicalize()?;
    let contents = executable
        .parent()
        .filter(|path| path.ends_with("Contents/MacOS"))
        .and_then(Path::parent)
        .context("Clipo is not running from an application bundle")?;
    let bundle = contents.parent().context("Missing application bundle")?;
    ensure!(
        bundle
            .extension()
            .is_some_and(|extension| extension == "app"),
        "Clipo is not running from an application bundle"
    );
    Ok(bundle.to_owned())
}

pub(super) fn install(bundle: &Path, package: &Path, version: &Version) -> Result<()> {
    let parent = bundle.parent().context("Missing application directory")?;
    let workspace = tempfile::Builder::new()
        .prefix(".clipo-update-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?;
    let replacement = workspace.path().join("Clipo.app");
    let mount_dir = tempfile::tempdir()?;
    let mount = mount_dir.path();

    run(Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(mount)
        .arg(package))?;
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(mount.join("Clipo.app"))
        .arg(&replacement));
    let detached = run(Command::new("/usr/bin/hdiutil").arg("detach").arg(mount));
    copied?;
    detached?;

    check_bundle(&replacement, &version.to_string())?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&replacement))?;
    check_bundle(bundle, CURRENT_VERSION)?;
    swap_bundles(&replacement, bundle)?;
    Ok(())
}

fn check_bundle(bundle: &Path, version: &str) -> Result<()> {
    let plist = plist::Value::from_file(bundle.join("Contents/Info.plist"))?;
    let metadata = plist
        .as_dictionary()
        .context("Invalid application bundle metadata")?;
    for (key, expected) in [
        ("CFBundleIdentifier", "app.clipo"),
        ("CFBundleExecutable", "Clipo"),
        ("CFBundleShortVersionString", version),
    ] {
        ensure!(
            metadata.get(key).and_then(plist::Value::as_string) == Some(expected),
            "Unexpected {key} in {}",
            bundle.display()
        );
    }
    Ok(())
}

fn swap_bundles(replacement: &Path, installed: &Path) -> io::Result<()> {
    let replacement = CString::new(replacement.as_os_str().as_bytes())?;
    let installed = CString::new(installed.as_os_str().as_bytes())?;
    // Both bundles are on the same volume. The installed path is valid throughout the swap.
    if unsafe { libc::renamex_np(replacement.as_ptr(), installed.as_ptr(), libc::RENAME_SWAP) } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<()> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{} failed ({}): {}",
        command.get_program().to_string_lossy(),
        output.status,
        String::from_utf8_lossy(&output.stderr).trim(),
    );
    Ok(())
}
