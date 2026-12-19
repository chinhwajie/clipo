use anyhow::{Context, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use super::Settings;

pub(crate) fn data_directory() -> Result<PathBuf> {
    let root = dirs::data_local_dir()
        .context("No application data directory")?
        .join("Clipo");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&root)?;
    Ok(root)
}

pub(crate) fn load(root: &Path) -> Result<Settings> {
    match fs::read(root.join("settings.json")) {
        Ok(data) => Ok(serde_json::from_slice::<Settings>(&data)?.validated()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn save(root: &Path, settings: &Settings) -> Result<()> {
    let mut file = NamedTempFile::new_in(root)?;
    file.write_all(&serde_json::to_vec_pretty(settings)?)?;
    file.as_file().sync_all()?;
    file.persist(root.join("settings.json"))?;
    Ok(())
}
