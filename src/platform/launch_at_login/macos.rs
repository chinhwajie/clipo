use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LABEL: &str = "app.clipo.login";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Agent {
    label: String,
    program_arguments: Vec<PathBuf>,
    run_at_load: bool,
}

fn location() -> Result<PathBuf> {
    Ok(dirs::home_dir()
        .context("No home directory")?
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist")))
}

pub(crate) fn enabled() -> bool {
    location()
        .and_then(|path| matches_current(&path))
        .unwrap_or(false)
}

fn matches_current(path: &Path) -> Result<bool> {
    let agent: Agent = plist::from_file(path)?;
    Ok(agent.label == LABEL
        && agent.run_at_load
        && agent.program_arguments == [env::current_exe()?, PathBuf::from("--background")])
}

pub(crate) fn set_enabled(enable: bool) -> Result<()> {
    configure(&location()?, enable)
}

fn configure(path: &Path, enable: bool) -> Result<()> {
    if !enable {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        };
    }
    let dir = path.parent().context("Missing agent directory")?;
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    plist::to_writer_xml(
        &mut file,
        &Agent {
            label: LABEL.into(),
            program_arguments: vec![env::current_exe()?, "--background".into()],
            run_at_load: true,
        },
    )?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[test]
fn launch_agent_uses_exact_executable_and_background_flag() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("login.plist");
    configure(&file, true).unwrap();
    assert!(matches_current(&file).unwrap());
    configure(&file, false).unwrap();
    assert!(!file.exists());
}
