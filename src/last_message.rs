//! The last message aicommit generated, kept per repository in the git
//! directory, so `aicommit --last` can show it after a failed commit (a
//! rejecting hook, say) without paying for a new one.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const FILE_NAME: &str = "AICOMMIT_LAST_MSG";

fn path() -> Result<PathBuf, String> {
    let output = Command::new("git")
        .args(["rev-parse", "--git-path", FILE_NAME])
        .output()
        .map_err(|e| format!("Failed to run git: {}", e))?;
    if !output.status.success() {
        return Err("Current directory is not a git repository".to_string());
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
}

/// Saves the message. Best effort: a failure only shows up in the log.
pub fn save(message: &str) {
    let result = path().and_then(|p| fs::write(&p, format!("{}\n", message.trim_end())).map_err(|e| e.to_string()));
    if let Err(e) = result {
        tracing::debug!("Could not save the last message: {}", e);
    }
}

pub fn load() -> Result<String, String> {
    let p = path()?;
    let text = fs::read_to_string(&p)
        .map_err(|_| "No saved message in this repository yet. Run aicommit (or aicommit --dry-run) first.".to_string())?;
    let text = text.trim_end().to_string();
    if text.is_empty() {
        return Err("The saved message is empty.".to_string());
    }
    Ok(text)
}
