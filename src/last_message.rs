//! The last message aicommit generated, kept per repository in the git
//! directory, so `aicommit --last` can show it after a failed commit (a
//! rejecting hook, say) without paying for a new one.

use std::fs;
use std::path::{Path, PathBuf};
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
    path_from_git(output.stdout)
}

/// Git prints the path as raw bytes plus a newline; on Unix those bytes are the
/// path, so they are kept as they are (a lossy UTF-8 decode would change them).
fn path_from_git(mut bytes: Vec<u8>) -> Result<PathBuf, String> {
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(bytes)
            .map(PathBuf::from)
            .map_err(|_| "git printed a path that is not UTF-8".to_string())
    }
}

/// Writes a temporary file next to `dest` and renames it over `dest`, so a
/// reader sees the old message or the new one, never a mix or an empty file.
fn write_atomic(dest: &Path, text: &str) -> Result<(), String> {
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or(FILE_NAME);
    let tmp = dest.with_file_name(format!("{}.{}.tmp", name, std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("Could not write {}: {}", tmp.display(), e))?;
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Could not replace {}: {}", dest.display(), e)
    })
}

/// Saves the message. Callers treat a failure as a warning, not as an error.
pub fn save(message: &str) -> Result<(), String> {
    let result = path().and_then(|p| write_atomic(&p, &format!("{}\n", message.trim_end())));
    if let Err(e) = &result {
        tracing::debug!("Could not save the last message: {}", e);
    }
    result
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_replace_the_whole_message() {
        let dir = std::env::temp_dir().join(format!("aicommit-last-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join(FILE_NAME);
        write_atomic(&dest, "feat: a long first message\n").unwrap();
        write_atomic(&dest, "fix: short\n").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "fix: short\n");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn git_path_output_keeps_its_bytes() {
        assert_eq!(path_from_git(b".git/AICOMMIT_LAST_MSG\n".to_vec()).unwrap(), PathBuf::from(".git/AICOMMIT_LAST_MSG"));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let raw = b"/tmp/\xff/AICOMMIT_LAST_MSG\n".to_vec();
            let path = path_from_git(raw).unwrap();
            assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xff/AICOMMIT_LAST_MSG");
        }
    }
}
