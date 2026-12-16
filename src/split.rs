//! `--by-file` and `--by-feature`: split the staged changes into several
//! commits, each with its own message.
//!
//! The staged changes are split into units: a file, or both sides of a rename.
//! `--by-file` makes one commit per unit; `--by-feature` asks the model which
//! units belong to one change and makes one commit per group. Each commit is
//! made through a temporary index that holds HEAD plus the group's staged
//! entries. The real index keeps the other units staged, only
//! staged content is committed (unstaged edits stay in the working tree), and
//! `git commit` still runs the repository's hooks.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::git::{ask_with_retry, generate_with_retry, stage_all, sync_remotes, Ask};
use crate::providers::select_provider;
use crate::types::{Cli, Config};
use crate::utils::get_safe_slice_length;
use crate::{MAX_DIFF_CHARS, MAX_FILE_DIFF_CHARS};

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

/// A message for a group the model must not see: the unit's own plain
/// message, or "Update a, b" for several.
fn plain_group_message(units: &[&Unit]) -> String {
    match units {
        [unit] => unit.plain_message(),
        _ => format!("Update {}", units.iter().map(|u| u.label()).collect::<Vec<_>>().join(", ")),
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

/// Commits some paths: the index HEAD would have plus their staged entries.
fn commit_paths(top: &str, index: &str, paths: &[&str], message: &str) -> Result<(), String> {
    let _ = std::fs::remove_file(index);
    let has_head = git(top, None, &["rev-parse", "-q", "--verify", "HEAD"], None).is_ok();
    if has_head {
        git(top, Some(index), &["read-tree", "HEAD"], None)?;
    } else {
        git(top, Some(index), &["read-tree", "--empty"], None)?;
    }

    // Drop the paths (a deleted file, the old side of a rename), then
    // copy whatever the real index holds for them.
    let mut remove = vec!["update-index", "--force-remove", "--"];
    remove.extend(paths);
    git(top, Some(index), &remove, None)?;

    let mut list = vec!["--literal-pathspecs", "ls-files", "-s", "-z", "--"];
    list.extend(paths);
    let entries = git(top, None, &list, None)?;
    if !entries.is_empty() {
        git(top, Some(index), &["update-index", "-z", "--index-info"], Some(&entries))?;
    }

    git(top, Some(index), &["commit", "-m", message], None)?;
    Ok(())
}

/// The prompt that asks the model to group the files: each file numbered,
/// with the start of its diff.
fn grouping_prompt(files: &[(String, String)]) -> String {
    let per_file = (MAX_DIFF_CHARS / files.len().max(1)).clamp(200, MAX_FILE_DIFF_CHARS);
    let mut prompt = String::from(
        "Group these staged changes into commits: one commit per feature, fix or other \
         separate change. Files that belong to the same change go into one commit; \
         unrelated changes go into different commits.\n\n\
         Reply with one line per commit. Each line lists the numbers of the files in \
         that commit, separated by spaces, for example:\n1 3\n2\n\
         Use every number exactly once. Write nothing else.\n\nFiles:\n",
    );
    for (i, (label, diff)) in files.iter().enumerate() {
        // Skip the diff --git / index / --- / +++ header: the label names the file.
        let body: String = diff
            .lines()
            .skip_while(|l| !l.starts_with("@@") && !l.starts_with("Binary") && !l.starts_with("similarity"))
            .collect::<Vec<_>>()
            .join("\n");
        let cut = get_safe_slice_length(&body, per_file.min(body.len()));
        prompt.push_str(&format!("\n[{}] {}\n{}", i + 1, label, &body[..cut]));
        if cut < body.len() {
            prompt.push_str("\n[... cut ...]");
        }
        prompt.push('\n');
    }
    prompt
}

/// Reads the groups from the model's reply: one line per commit, with file
/// numbers from 1 to `n`. Returns 0-based indexes. A number used twice stays
/// in its first group; the numbers left out are returned apart.
pub fn parse_groups(reply: &str, n: usize) -> (Vec<Vec<usize>>, Vec<usize>) {
    let mut seen = vec![false; n];
    let mut groups = Vec::new();
    for line in reply.lines() {
        let line = line.trim();
        if line.starts_with("```") {
            continue;
        }
        // "Commit 1: 2 3" -> "2 3"
        let line = line.split_once(':').map_or(line, |(_, rest)| rest);
        let mut group = Vec::new();
        for number in line.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()) {
            if let Ok(k) = number.parse::<usize>() {
                if (1..=n).contains(&k) && !seen[k - 1] {
                    seen[k - 1] = true;
                    group.push(k - 1);
                }
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }
    let missing = (0..n).filter(|&i| !seen[i]).collect();
    (groups, missing)
}

/// The staged diff of some paths, from the repository root.
fn staged_diff(top: &str, paths: &[&str]) -> Result<String, String> {
    let mut args = vec!["--literal-pathspecs", "diff", "--cached", "-M", "--"];
    args.extend(paths);
    git_text(top, &args)
}

/// Commits the staged changes in several commits, each with its own message:
/// one per file (`--by-file`) or one per change the model finds
/// (`--by-feature`). Then pulls and pushes as asked.
pub async fn run_split(config: &Config, cli: &Cli) -> Result<(), String> {
    let flag = if cli.by_feature { "--by-feature" } else { "--by-file" };
    let top = git_text(".", &["rev-parse", "--show-toplevel"])
        .map_err(|_| "Current directory is not a git repository".to_string())?
        .trim()
        .to_string();

    if git(&top, None, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], None).is_ok() {
        return Err(format!("{} cannot split a merge: finish it with a normal commit first.", flag));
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
    let (mut tokens_in, mut tokens_out, mut cost) = (0, 0, 0.0f32);

    // Each unit's diff, and whether the model may see it (.aicommitignore).
    let mut diffs = Vec::with_capacity(units.len());
    for unit in &units {
        let paths: Vec<&str> = unit.paths.iter().map(|s| s.as_str()).collect();
        let diff = staged_diff(&top, &paths)?;
        let visible = !crate::ignore::filter_diff_by_ignore_patterns(&diff, cli.no_aicommitignore)
            .trim()
            .is_empty();
        diffs.push((diff, visible));
    }

    let groups: Vec<Vec<usize>> = if cli.by_feature {
        let shown: Vec<usize> = (0..units.len()).filter(|&i| diffs[i].1).collect();
        let hidden: Vec<usize> = (0..units.len()).filter(|&i| !diffs[i].1).collect();
        let mut groups = if shown.len() < 2 {
            shown.iter().map(|&i| vec![i]).collect()
        } else {
            let files: Vec<(String, String)> =
                shown.iter().map(|&i| (units[i].label(), diffs[i].0.clone())).collect();
            let prompt = grouping_prompt(&files);
            let (reply, usage) = ask_with_retry(config, &mut provider, &Ask::Text(&prompt), cli).await?;
            tokens_in += usage.input_tokens;
            tokens_out += usage.output_tokens;
            cost += usage.total_cost;
            let (groups, missing) = parse_groups(&reply, shown.len());
            if groups.is_empty() {
                return Err(format!(
                    "Could not read the file groups from the model's reply, nothing was committed:\n{}\nTry again, or use --by-file.",
                    reply.trim()
                ));
            }
            let mut groups: Vec<Vec<usize>> =
                groups.into_iter().map(|g| g.into_iter().map(|k| shown[k]).collect()).collect();
            if !missing.is_empty() {
                let rest: Vec<usize> = missing.into_iter().map(|k| shown[k]).collect();
                eprintln!(
                    "The model left out {}: they go into one more commit.",
                    rest.iter().map(|&i| units[i].label()).collect::<Vec<_>>().join(", ")
                );
                groups.push(rest);
            }
            groups
        };
        // Files the model must not see go together, with a plain message.
        if !hidden.is_empty() {
            groups.push(hidden);
        }
        groups
    } else {
        (0..units.len()).map(|i| vec![i]).collect()
    };

    let total = groups.len();
    let noun = if cli.by_feature { "commits" } else { "files" };
    for (done, group) in groups.iter().enumerate() {
        let left = |e: String| {
            if done == 0 {
                e
            } else {
                format!("{}\nCommitted {} of {} {}; the rest stay staged.", e, done, total, noun)
            }
        };

        let members: Vec<&Unit> = group.iter().map(|&i| &units[i]).collect();
        let label = members.iter().map(|u| u.label()).collect::<Vec<_>>().join(", ");
        let paths: Vec<&str> = members.iter().flat_map(|u| u.paths.iter().map(|s| s.as_str())).collect();
        let diff = if let [i] = group.as_slice() {
            diffs[*i].0.clone()
        } else {
            staged_diff(&top, &paths).map_err(left)?
        };
        if cli.verbose {
            println!("\n=== Git Diff: {} ===\n{}", label, diff);
        }

        let message = if group.iter().all(|&i| !diffs[i].1) {
            plain_group_message(&members)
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
            return Err(left(format!("Empty commit message for {}.", label)));
        }

        // Best effort: rerunning the split is the retry, so a failed save only loses --last.
        let _ = crate::last_message::save(&message);
        let result = commit_paths(&top, &index, &paths, &message);
        let _ = std::fs::remove_file(&index);
        if result.is_err() {
            eprintln!("The message for {} was:\n\n{}\n", label, message);
        }
        result.map_err(left)?;
        println!("[{}/{}] {}: {}", done + 1, total, label, message.lines().next().unwrap_or(""));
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

    #[test]
    fn reads_groups_from_the_reply() {
        let (groups, missing) = parse_groups("1 3\n2", 3);
        assert_eq!(groups, vec![vec![0, 2], vec![1]]);
        assert!(missing.is_empty());

        // Labels, fences and commas are tolerated; a repeat stays in its first
        // group, numbers out of range are dropped, and a left-out file is reported.
        let (groups, missing) = parse_groups("```\nCommit 1: 2, 4\nCommit 2: 4 9\n```", 4);
        assert_eq!(groups, vec![vec![1, 3]]);
        assert_eq!(missing, vec![0, 2]);

        let (groups, missing) = parse_groups("no numbers here", 2);
        assert!(groups.is_empty());
        assert_eq!(missing, vec![0, 1]);
    }

    #[test]
    fn grouping_prompt_numbers_the_files() {
        let files = vec![
            ("a.rs".to_string(), "diff --git a/a.rs b/a.rs\nindex 1..2\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-x\n+y".to_string()),
            ("b.rs".to_string(), "diff --git a/b.rs b/b.rs\n@@ -1 +1 @@\n+z".to_string()),
        ];
        let prompt = grouping_prompt(&files);
        assert!(prompt.contains("[1] a.rs\n@@ -1 +1 @@\n-x\n+y"));
        assert!(prompt.contains("[2] b.rs\n@@ -1 +1 @@\n+z"));
        assert!(!prompt.contains("index 1..2"));
    }

    #[test]
    fn plain_group_messages() {
        let a = Unit { status: 'A', paths: vec!["a.lock".into()] };
        let b = Unit { status: 'M', paths: vec!["b.lock".into()] };
        assert_eq!(plain_group_message(&[&a]), "Add a.lock");
        assert_eq!(plain_group_message(&[&a, &b]), "Update a.lock, b.lock");
    }
}
