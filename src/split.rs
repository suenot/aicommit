//! `--by-file`: one commit per changed file, each with its own message.
//!
//! The staged changes are split into units: a file, or both sides of a rename.
//! Each unit is committed through a temporary index that holds HEAD plus that
//! unit's staged entries. The real index keeps the other units staged, only
//! staged content is committed (unstaged edits stay in the working tree), and
//! `git commit` still runs the repository's hooks.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::git::{generate_with_retry, stage_all, sync_remotes};
use crate::providers::select_provider;
use crate::types::{Cli, Config};

/// A staged change that becomes one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// Status letter from `git diff --name-status`: A, M, D, R, T or U.
    pub status: char,
    /// Paths whose index entries go into the commit: one, or the old and the
    /// new path of a rename.
    pub paths: Vec<String>,
}

impl Unit {
    /// The name shown to the user: the path, or "old -> new" for a rename.
    pub fn label(&self) -> String {
        self.paths.join(" -> ")
    }

    /// A message for a change the model must not see (.aicommitignore).
    pub fn plain_message(&self) -> String {
        match (self.status, self.paths.as_slice()) {
            ('A', [path]) => format!("Add {}", path),
            ('D', [path]) => format!("Delete {}", path),
            ('R', [old, new]) => format!("Rename {} to {}", old, new),
            (_, paths) => format!("Update {}", paths.join(", ")),
        }
    }
}

/// Parses `git diff --cached --name-status -z -M`: `STATUS\0path\0`, or
/// `R<score>\0old\0new\0` for a rename and `C<score>\0source\0copy\0` for a
/// copy (when diff.renames=copies).
pub fn parse_name_status(raw: &str) -> Vec<Unit> {
    let mut fields = raw.split('\0').filter(|s| !s.is_empty());
    let mut units = Vec::new();
    while let Some(status) = fields.next() {
        let letter = status.chars().next().unwrap_or('M');
        match letter {
            'R' => {
                if let (Some(old), Some(new)) = (fields.next(), fields.next()) {
                    units.push(Unit { status: 'R', paths: vec![old.to_string(), new.to_string()] });
                }
            }
            'C' => {
                // A copy leaves its source as it was: only the copy is new.
                if let (Some(_source), Some(copy)) = (fields.next(), fields.next()) {
                    units.push(Unit { status: 'A', paths: vec![copy.to_string()] });
                }
            }
            _ => {
                if let Some(path) = fields.next() {
                    units.push(Unit { status: letter, paths: vec![path.to_string()] });
                }
            }
        }
    }
    units
}

/// Runs git in the repository root; `index` sets GIT_INDEX_FILE.
fn git(top: &str, index: Option<&str>, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(top).args(args);
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    let output = if let Some(input) = input {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to run git {}: {}", args[0], e))?;
        child
            .stdin
            .take()
            .ok_or("Failed to open git stdin")?
            .write_all(input)
            .map_err(|e| format!("Failed to write to git {}: {}", args[0], e))?;
        child.wait_with_output()
    } else {
        cmd.output()
    }
    .map_err(|e| format!("Failed to run git {}: {}", args[0], e))?;

    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Err(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(stderr)
    }
}

fn git_text(top: &str, args: &[&str]) -> Result<String, String> {
    git(top, None, args, None).map(|out| String::from_utf8_lossy(&out).to_string())
}

/// Commits one unit: the index HEAD would have plus this unit's staged entries.
fn commit_unit(top: &str, index: &str, unit: &Unit, message: &str) -> Result<(), String> {
    let _ = std::fs::remove_file(index);
    let has_head = git(top, None, &["rev-parse", "-q", "--verify", "HEAD"], None).is_ok();
    if has_head {
        git(top, Some(index), &["read-tree", "HEAD"], None)?;
    } else {
        git(top, Some(index), &["read-tree", "--empty"], None)?;
    }

    let paths: Vec<&str> = unit.paths.iter().map(|s| s.as_str()).collect();

    // Drop the unit's paths (a deleted file, the old side of a rename), then
    // copy whatever the real index holds for them.
    let mut remove = vec!["update-index", "--force-remove", "--"];
    remove.extend(&paths);
    git(top, Some(index), &remove, None)?;

    let mut list = vec!["--literal-pathspecs", "ls-files", "-s", "-z", "--"];
    list.extend(&paths);
    let entries = git(top, None, &list, None)?;
    if !entries.is_empty() {
        git(top, Some(index), &["update-index", "-z", "--index-info"], Some(&entries))?;
    }

    git(top, Some(index), &["commit", "-m", message], None)?;
    Ok(())
}

/// Commits the staged changes file by file, each with its own message, then
/// pulls and pushes as asked.
pub async fn run_by_file(config: &Config, cli: &Cli) -> Result<(), String> {
    let top = git_text(".", &["rev-parse", "--show-toplevel"])
        .map_err(|_| "Current directory is not a git repository".to_string())?
        .trim()
        .to_string();

    if git(&top, None, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], None).is_ok() {
        return Err("--by-file cannot split a merge: finish it with a normal commit first.".to_string());
    }

    if cli.add {
        stage_all()?;
    }

    let units = parse_name_status(&git_text(&top, &["diff", "--cached", "--name-status", "-z", "-M"])?);
    if units.is_empty() {
        return Err("No staged changes to commit. Stage files with git add, or use --add.".to_string());
    }
    if let Some(unit) = units.iter().find(|u| u.status == 'U') {
        return Err(format!("{} has unresolved conflicts: resolve them first.", unit.label()));
    }

    let index = git_text(&top, &["rev-parse", "--git-path", "aicommit-split.index"])?
        .trim()
        .to_string();
    let index = if std::path::Path::new(&index).is_absolute() {
        index
    } else {
        format!("{}/{}", top, index)
    };

    let mut provider = select_provider(config, cli)?;
    let total = units.len();
    let (mut tokens_in, mut tokens_out, mut cost) = (0, 0, 0.0f32);

    for (done, unit) in units.iter().enumerate() {
        let left = |e: String| {
            if done == 0 {
                e
            } else {
                format!("{}\nCommitted {} of {} files; the rest stay staged.", e, done, total)
            }
        };

        let mut args = vec!["--literal-pathspecs", "diff", "--cached", "-M", "--"];
        args.extend(unit.paths.iter().map(|s| s.as_str()));
        let diff = git_text(&top, &args).map_err(left)?;
        if cli.verbose {
            println!("\n=== Git Diff: {} ===\n{}", unit.label(), diff);
        }

        let visible = crate::ignore::filter_diff_by_ignore_patterns(&diff, cli.no_aicommitignore);
        let message = if visible.trim().is_empty() {
            unit.plain_message()
        } else {
            let (message, usage) = generate_with_retry(config, &mut provider, &diff, cli)
                .await
                .map_err(left)?;
            tokens_in += usage.input_tokens;
            tokens_out += usage.output_tokens;
            cost += usage.total_cost;
            message.trim().to_string()
        };
        if message.is_empty() {
            return Err(left(format!("Empty commit message for {}.", unit.label())));
        }

        crate::last_message::save(&message);
        let result = commit_unit(&top, &index, unit, &message);
        let _ = std::fs::remove_file(&index);
        result.map_err(left)?;
        println!("[{}/{}] {}: {}", done + 1, total, unit.label(), message.lines().next().unwrap_or(""));
    }

    println!("\n{} commits created.", total);
    println!("Tokens: {}↑ {}↓", tokens_in, tokens_out);
    println!("API Cost: ${:.4}", cost);

    sync_remotes(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_files_renames_and_copies() {
        let raw = "M\0src/a.rs\0A\0two  spaces.txt\0D\0gone.txt\0R087\0old.rs\0new.rs\0C100\0src.txt\0copy.txt\0";
        let units = parse_name_status(raw);
        assert_eq!(
            units,
            vec![
                Unit { status: 'M', paths: vec!["src/a.rs".into()] },
                Unit { status: 'A', paths: vec!["two  spaces.txt".into()] },
                Unit { status: 'D', paths: vec!["gone.txt".into()] },
                Unit { status: 'R', paths: vec!["old.rs".into(), "new.rs".into()] },
                Unit { status: 'A', paths: vec!["copy.txt".into()] },
            ]
        );
        assert_eq!(units[3].label(), "old.rs -> new.rs");
    }

    #[test]
    fn parses_empty_output() {
        assert!(parse_name_status("").is_empty());
    }

    #[test]
    fn plain_messages_name_the_change() {
        let unit = |status, paths: &[&str]| Unit { status, paths: paths.iter().map(|s| s.to_string()).collect() };
        assert_eq!(unit('A', &["a.txt"]).plain_message(), "Add a.txt");
        assert_eq!(unit('D', &["a.txt"]).plain_message(), "Delete a.txt");
        assert_eq!(unit('M', &["a.txt"]).plain_message(), "Update a.txt");
        assert_eq!(unit('R', &["a.txt", "b.txt"]).plain_message(), "Rename a.txt to b.txt");
    }
}
