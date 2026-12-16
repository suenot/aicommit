// Git operations

use std::process::Command;
use tracing::info;
use serde_json::json;
use crate::types::*;
use crate::{MAX_DIFF_CHARS, MAX_FILE_DIFF_CHARS};
use crate::utils::{get_safe_slice_length, parse_duration, save_simple_free_config};
use crate::version::{
    update_cargo_version, update_github_version, update_gradle_version, update_helm_version,
    update_maven_version, update_npm_version, update_python_version, update_version_file,
    VersionSync,
};
use crate::models::{get_available_free_models, fallback_to_preferred_models, find_best_available_model, record_model_failure, record_model_success};
use crate::ignore::filter_diff_by_ignore_patterns;
use crate::prompt::{build_prompt, chat_request_body, finish, is_reasoning_model, split_reasoning, token_budget, PromptOptions};
use crate::providers::select_provider;

/// Get the HTTPS URL of a git remote. Converts SSH URLs to HTTPS format.
/// Returns None if the remote URL cannot be determined.
fn get_remote_https_url(remote_name: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["remote", "get-url", remote_name])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if url.is_empty() {
        return None;
    }

    Some(convert_git_url_to_https(&url))
}

/// Convert a git remote URL (SSH or HTTPS) to an HTTPS URL.
fn convert_git_url_to_https(url: &str) -> String {
    // SSH format: git@github.com:user/repo.git or git@gitlab.com:group/subgroup/repo.git
    if let Some(rest) = url.strip_prefix("git@") {
        if let Some(colon_pos) = rest.find(':') {
            let host = &rest[..colon_pos];
            let path = rest[colon_pos + 1..].trim_end_matches(".git");
            return format!("https://{}/{}", host, path);
        }
    }

    // SSH format: ssh://git@github.com/user/repo.git
    if let Some(rest) = url.strip_prefix("ssh://") {
        if let Some(at_pos) = rest.find('@') {
            let after_at = &rest[at_pos + 1..].trim_end_matches(".git");
            return format!("https://{}", after_at);
        }
    }

    // Already HTTPS or other format — strip .git suffix for cleaner URL
    url.trim_end_matches(".git").to_string()
}

// From: 020_function_process_git_diff_output.rs
pub fn process_git_diff_output(diff: &str, skip_aicommitignore: bool) -> String {
    // First, filter out ignored files based on .aicommitignore patterns
    let diff = filter_diff_by_ignore_patterns(diff, skip_aicommitignore);

    // Early return if diff is small enough
    if diff.len() <= MAX_DIFF_CHARS {
        return diff;
    }

    // Cut each large file first, so one big file does not push the others out.
    let mut processed = String::with_capacity(MAX_DIFF_CHARS);
    for section in split_file_sections(&diff) {
        if section.len() > MAX_FILE_DIFF_CHARS {
            let safe_len = get_safe_slice_length(section, MAX_FILE_DIFF_CHARS);
            processed.push_str(&section[..safe_len]);
            processed.push_str("\n\n[... diff for this file truncated due to length ...]\n");
        } else {
            processed.push_str(section);
        }
    }

    // Final overall truncation check (as a safety measure)
    if processed.len() > MAX_DIFF_CHARS {
        let safe_len = get_safe_slice_length(&processed, MAX_DIFF_CHARS - 100);
        processed = format!("{}...\n\n[... total diff truncated due to length (first {} chars shown) ...]",
            &processed[..safe_len],
            safe_len);
    }

    processed
}

/// Splits a diff before each "diff --git " line; each part starts with its own
/// header line, and text before the first one is a part of its own.
fn split_file_sections(diff: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = diff
        .match_indices("diff --git ")
        .map(|(i, _)| i)
        .filter(|&i| i == 0 || diff.as_bytes()[i - 1] == b'\n')
        .collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    starts
        .iter()
        .enumerate()
        .map(|(n, &start)| &diff[start..starts.get(n + 1).copied().unwrap_or(diff.len())])
        .filter(|s| !s.is_empty())
        .collect()
}

// From: 028_function_watch_and_commit.rs
pub async fn watch_and_commit(config: &Config, cli: &Cli) -> Result<(), String> {
    let wait_for_edit = cli.wait_for_edit.as_ref()
        .map(|w| parse_duration(w))
        .transpose()?;

    info!("Watching for changes...");
    if let Some(delay) = wait_for_edit {
        info!("Waiting {:?} after edits before committing", delay);
    }

    // Initialize waiting list for files with their last modification timestamps
    let mut waiting_files: std::collections::HashMap<String, std::time::Instant> = std::collections::HashMap::new();
    
    // Отслеживание хешей содержимого файлов для определения реальных изменений
    let mut file_hashes: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    
    loop {
        // Sleep for a short period to reduce CPU usage
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        
        // Get list of modified files
        let output = Command::new("git")
            // -z: names come NUL-separated and unquoted, so names with quotes,
            // spaces or non-ASCII characters reach git add unchanged.
            .args(["ls-files", "-z", "-m", "-o", "--exclude-standard"])
            .output()
            .map_err(|e| format!("Failed to check modified files: {}", e))?;

        if !output.status.success() {
            continue;
        }

        let modified_files = String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect::<Vec<String>>();

        // Check if we have any new modified files
        if !modified_files.is_empty() {
            for file in &modified_files {
                // Проверяем, действительно ли содержимое файла изменилось
                // Получаем хеш содержимого файла
                let hash_output = Command::new("git")
                    .args(["hash-object", "--"])
                    .arg(file)
                    .output();
                
                match hash_output {
                    Ok(output) if output.status.success() => {
                        let new_hash = String::from_utf8_lossy(&output.stdout).trim().to_string();
                        let old_hash = file_hashes.get(file).cloned().unwrap_or_default();
                        
                        // Проверяем, изменился ли хеш файла
                        let is_real_change = new_hash != old_hash;
                        
                        // Обновляем сохраненный хеш файла
                        file_hashes.insert(file.clone(), new_hash);
                        
                        // Если файл действительно изменился, обрабатываем изменение
                        if is_real_change {
                            // Log the change
                            println!("File changed: {}", file);
                            
                            if let Some(delay) = wait_for_edit {
                                // Check if file is already in waiting list
                                if waiting_files.contains_key(file) {
                                    // Reset timer for this file
                                    let _ready_time = std::time::Instant::now() + delay;
                                    let ready_time_str = chrono::Local::now().checked_add_signed(chrono::Duration::from_std(delay).unwrap_or_default())
                                        .map(|dt| dt.format("%H:%M:%S").to_string())
                                        .unwrap_or_else(|| "unknown time".to_string());
                                    
                                    println!("Resetting timer for file: {} (will be ready at {})", file, ready_time_str);
                                    waiting_files.insert(file.clone(), std::time::Instant::now());
                                } else {
                                    // Add file to waiting list with current timestamp
                                    let _ready_time = std::time::Instant::now() + delay;
                                    let ready_time_str = chrono::Local::now().checked_add_signed(chrono::Duration::from_std(delay).unwrap_or_default())
                                        .map(|dt| dt.format("%H:%M:%S").to_string())
                                        .unwrap_or_else(|| "unknown time".to_string());
                                    
                                    println!("Adding file to waiting list: {} (will be ready at {})", file, ready_time_str);
                                    waiting_files.insert(file.clone(), std::time::Instant::now());
                                }
                            } else {
                                // If no wait-for-edit delay specified, immediately add the file
                                let git_add = Command::new("git")
                                    .args(["add", "--"])
                                    .arg(file)
                                    .output()
                                    .map_err(|e| format!("Failed to add file: {}", e))?;

                                if !git_add.status.success() {
                                    println!("Failed to add file: {}", String::from_utf8_lossy(&git_add.stderr));
                                }
                                
                                // If there are changes to commit, do it immediately
                                match get_git_diff(cli) {
                                    Ok(diff) if !diff.is_empty() => {
                                        match run_commit(config, cli).await {
                                            Ok(_) => {
                                                println!("\nCommitted changes.");
                                                println!("Continuing to watch for changes...");
                                            }
                                            Err(e) => println!("Failed to commit: {}", e),
                                        }
                                    }
                                    _ => {} // No changes or error, continue watching
                                }
                            }
                        }
                    },
                    _ => {
                        // Если не удалось получить хеш, обрабатываем как изменение
                        // для новых файлов это нормально
                        println!("File changed: {}", file);
                        
                        if let Some(delay) = wait_for_edit {
                            if waiting_files.contains_key(file) {
                                let _ready_time_str = chrono::Local::now().checked_add_signed(chrono::Duration::from_std(delay).unwrap_or_default())
                                    .map(|dt| dt.format("%H:%M:%S").to_string())
                                    .unwrap_or_else(|| "unknown time".to_string());
                                
                                println!("Resetting timer for file: {} (will be ready at {})", file, _ready_time_str);
                                waiting_files.insert(file.clone(), std::time::Instant::now());
                            } else {
                                let _ready_time_str = chrono::Local::now().checked_add_signed(chrono::Duration::from_std(delay).unwrap_or_default())
                                    .map(|dt| dt.format("%H:%M:%S").to_string())
                                    .unwrap_or_else(|| "unknown time".to_string());
                                
                                println!("Adding file to waiting list: {} (will be ready at {})", file, _ready_time_str);
                                waiting_files.insert(file.clone(), std::time::Instant::now());
                            }
                        } else {
                            let git_add = Command::new("git")
                                .args(["add", "--"])
                                .arg(file)
                                .output()
                                .map_err(|e| format!("Failed to add file: {}", e))?;

                            if !git_add.status.success() {
                                println!("Failed to add file: {}", String::from_utf8_lossy(&git_add.stderr));
                            }
                            
                            match get_git_diff(cli) {
                                Ok(diff) if !diff.is_empty() => {
                                    match run_commit(config, cli).await {
                                        Ok(_) => {
                                            println!("\nCommitted changes.");
                                            println!("Continuing to watch for changes...");
                                        }
                                        Err(e) => println!("Failed to commit: {}", e),
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }

        // If wait-for-edit is specified, check the waiting list
        if let Some(delay) = wait_for_edit {
            let now = std::time::Instant::now();
            let mut files_to_commit = Vec::new();
            
            // Check each file in the waiting list
            for (file, timestamp) in &waiting_files {
                if now.duration_since(*timestamp) >= delay {
                    // File has been stable for the specified time, add it to git
                    files_to_commit.push(file.clone());
                }
            }
            
            // Add stable files to git and commit
            if !files_to_commit.is_empty() {
                for file in &files_to_commit {
                    println!("File ready for commit: {} (stable for {:?})", file, delay);
                    
                    let git_add = Command::new("git")
                        .args(["add", "--"])
                        .arg(file)
                        .output()
                        .map_err(|e| format!("Failed to add file: {}", e))?;

                    if !git_add.status.success() {
                        println!("Failed to add file: {}", String::from_utf8_lossy(&git_add.stderr));
                    }
                }
                
                // Commit the changes
                match get_git_diff(cli) {
                    Ok(diff) if !diff.is_empty() => {
                        match run_commit(config, cli).await {
                            Ok(_) => {
                                println!("\nCommitted changes for stable files.");
                                println!("Continuing to watch for changes...");
                                
                                // Remove committed files from waiting list
                                for file in files_to_commit {
                                    waiting_files.remove(&file);
                                    // Также обновляем хеш после коммита
                                    if let Ok(output) = Command::new("git")
                                        .args(["hash-object", "--"])
                                        .arg(&file)
                                        .output() {
                                        if output.status.success() {
                                            let new_hash = String::from_utf8_lossy(&output.stdout).trim().to_string();
                                            file_hashes.insert(file, new_hash);
                                        }
                                    }
                                }
                            }
                            Err(e) => println!("Failed to commit: {}", e),
                        }
                    }
                    _ => {} // No changes or error, continue watching
                }
            }
        }
    }
}

// From: 030_function_get_git_diff.rs
/// --add: stages everything, new, changed and deleted files in the whole
/// repository, also when aicommit runs in a subdirectory.
pub fn stage_all() -> Result<(), String> {
    let add_output = Command::new("git")
        .args(["add", "-A"])
        .output()
        .map_err(|e| format!("Failed to execute git add: {}", e))?;

    if !add_output.status.success() {
        return Err(String::from_utf8_lossy(&add_output.stderr).to_string());
    }
    Ok(())
}

pub fn get_git_diff(cli: &Cli) -> Result<String, String> {
    // First check if current directory is a git repository
    let is_git_repo = Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);

    if !is_git_repo {
        return Err("Current directory is not a git repository".to_string());
    }

    if cli.add {
        stage_all()?;
    }

    if cli.amend {
        return amend_diff();
    }

    // Try to get diff of staged changes. Without a commit to make (--dry-run,
    // --clipboard), fall back to unstaged changes when nothing is staged.
    let diff_args: &[&str] = if cli.dry_run || cli.clipboard {
        // For dry run, try to get changes in a more robust way
        // First try --cached, and if it fails, try without --cached
        match Command::new("git")
            .args(["diff", "--cached"])
            .output() {
                Ok(output) if output.status.success() => {
                    let diff = String::from_utf8_lossy(&output.stdout).to_string();
                    if !diff.trim().is_empty() {
                        return Ok(diff);
                    }
                    // If no staged changes, fall back to unstaged changes
                    &["diff"]
                },
                _ => &["diff"] // Fall back to unstaged changes
            }
    } else {
        &["diff", "--cached"]
    };

    let diff_output = Command::new("git")
        .args(diff_args)
        .output()
        .map_err(|e| format!("Failed to execute git {}: {}", diff_args.join(" "), e))?;

    if !diff_output.status.success() {
        return Err(format!("Git diff command failed: {}", String::from_utf8_lossy(&diff_output.stderr)));
    }

    let diff = String::from_utf8_lossy(&diff_output.stdout).to_string();
    
    if diff.trim().is_empty() {
        return Err("No changes to commit".to_string());
    }

    Ok(diff)
}

/// Runs `git commit -m`, with `--amend` when asked. Git gets the message as
/// one argument, so no shell quoting is involved.
pub fn create_git_commit(message: &str, amend: bool) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.arg("commit");
    if amend {
        cmd.arg("--amend");
    }
    let output = cmd
        .arg("-m")
        .arg(message)
        .output()
        .map_err(|e| format!("Failed to execute git commit: {}", e))?;

    if output.status.success() {
        return Ok(());
    }
    // Hook failures go to stderr, "nothing to commit" goes to stdout.
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Err(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(stderr)
    }
}

fn git_succeeds(args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn git_stdout(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Failed to run git {}: {}", args.join(" "), e))?;
    if !output.status.success() {
        return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// The diff an amended commit would hold: the index against HEAD's parent (the
/// empty tree for a root commit), so changes staged now are included.
fn amend_diff() -> Result<String, String> {
    if !git_succeeds(&["rev-parse", "--verify", "-q", "HEAD"]) {
        return Err("Nothing to amend: the repository has no commits yet".to_string());
    }
    let base = if git_succeeds(&["rev-parse", "--verify", "-q", "HEAD^"]) {
        "HEAD^".to_string()
    } else if has_parent(&git_stdout(&["cat-file", "commit", "HEAD"])?) {
        // A shallow clone: the parent exists but is not here. The empty tree
        // would make every file look new.
        return Err("The parent of the last commit is not in this clone (a shallow clone). Fetch it with 'git fetch --deepen=1' and try again.".to_string());
    } else {
        // The empty tree: its id depends on the repository's hash algorithm.
        git_stdout(&["hash-object", "-t", "tree", "--stdin"])?.trim().to_string()
    };
    let diff = git_stdout(&["diff", "--cached", &base])?;
    if diff.trim().is_empty() {
        return Err("Nothing to describe: the last commit and the staged changes are empty".to_string());
    }
    Ok(diff)
}

/// Whether a raw commit object (`git cat-file commit`) names a parent.
fn has_parent(commit: &str) -> bool {
    commit.lines().take_while(|l| !l.is_empty()).any(|l| l.starts_with("parent "))
}

/// The commit an amend replaces and the staged tree its message describes,
/// checked again right before the amend.
struct AmendTarget {
    head: String,
    tree: String,
}

impl AmendTarget {
    fn capture() -> Result<Self, String> {
        Ok(AmendTarget {
            head: git_stdout(&["rev-parse", "HEAD"])?.trim().to_string(),
            tree: git_stdout(&["write-tree"])?.trim().to_string(),
        })
    }

    fn check(&self) -> Result<(), String> {
        let now = AmendTarget::capture()?;
        if now.head != self.head {
            return Err(format!(
                "The last commit changed ({} is now {}) while the message was being written. Nothing amended.",
                &self.head[..self.head.len().min(12)],
                &now.head[..now.head.len().min(12)]
            ));
        }
        if now.tree != self.tree {
            return Err("The staged changes changed while the message was being written. Nothing amended.".to_string());
        }
        Ok(())
    }
}

/// Printed when the commit does not happen: the message itself (the saved copy
/// can be replaced by a later run) and how to retry this commit or amend.
fn failed_commit_note(message: &str, saved: &Result<(), String>, amend: bool) -> String {
    let retry = if amend {
        "check that HEAD is still the commit to amend, then run: aicommit --last | git commit --amend -F -"
    } else {
        "run: aicommit --last | git commit -F -"
    };
    match saved {
        Ok(()) => format!(
            "The message was:\n\n{}\n\nIt is saved: after fixing the problem, {}\n(--last shows the latest message generated in this repository.)",
            message, retry
        ),
        Err(e) => format!("The message was:\n\n{}\n\nIt could not be saved ({}); copy it from above.", message, e),
    }
}

/// Remote branches that already contain HEAD, e.g. "origin/main".
fn remotes_containing_head() -> Vec<String> {
    git_stdout(&["branch", "-r", "--contains", "HEAD"])
        .map(|out| out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

// From: 034_function_run_commit.rs
pub async fn run_commit(config: &Config, cli: &Cli) -> Result<(), String> {
    if cli.by_file || cli.by_feature {
        return crate::split::run_split(config, cli).await;
    }

    // Before any version bump or staging, so a run that cannot ask leaves nothing behind.
    if cli.generate.is_some() {
        crate::interactive::require_terminal()?;
    }

    // Update versions if specified
    // Bump the version file and copy the version into the chosen manifests.
    // Only the files this step changed are staged.
    let syncs: [(bool, &str, VersionSync); 6] = [
        (cli.version_cargo, "--version-cargo", update_cargo_version),
        (cli.version_npm, "--version-npm", update_npm_version),
        (cli.version_python, "--version-python", update_python_version),
        (cli.version_gradle, "--version-gradle", update_gradle_version),
        (cli.version_maven, "--version-maven", update_maven_version),
        (cli.version_helm, "--version-helm", update_helm_version),
    ];
    let mut version_flags: Vec<&str> = Vec::new();
    if cli.version_iterate {
        version_flags.push("--version-iterate");
    }
    version_flags.extend(syncs.iter().filter(|(on, _, _)| *on).map(|(_, flag, _)| *flag));
    if cli.version_github {
        version_flags.push("--version-github");
    }

    let mut new_version = String::new();
    let mut version_changes: Vec<String> = Vec::new();
    if let Some(version_file) = cli.version_file.as_ref() {
        if cli.version_iterate {
            update_version_file(version_file)?;
            version_changes.push(version_file.clone());
        }
        new_version = std::fs::read_to_string(version_file)
            .map_err(|e| format!("Failed to read version file: {}", e))?
            .trim()
            .to_string();
        if new_version.is_empty() && !version_flags.is_empty() {
            return Err(format!("Error: the version file {} is empty", version_file));
        }
    } else if let Some(flag) = version_flags.first() {
        return Err(format!("Error: --version-file must be specified when using {}", flag));
    }

    for (on, _, update) in syncs {
        if on {
            version_changes.extend(update(&new_version)?);
        }
    }

    if !version_changes.is_empty() {
        let add_output = Command::new("git")
            .arg("add")
            .arg("--")
            .args(&version_changes)
            .output()
            .map_err(|e| format!("Failed to execute git add: {}", e))?;

        if !add_output.status.success() {
            return Err(String::from_utf8_lossy(&add_output.stderr).to_string());
        }
    }

    // Get the diff (will handle git add if needed)
    let diff = get_git_diff(cli)?;
    let amend_target = if cli.amend && !cli.clipboard { Some(AmendTarget::capture()?) } else { None };

    // Show diff in verbose mode
    if cli.verbose {
        println!("\n=== Git Diff ===\n{}", diff);
    }

    let mut active_provider = select_provider(config, cli)?;
    let message = if cli.generate.is_some() {
        let action = if cli.clipboard {
            "Copy to clipboard"
        } else if cli.amend {
            "Amend the last commit"
        } else {
            "Commit"
        };
        match crate::interactive::choose_message(config, &mut active_provider, &diff, cli, action).await? {
            Some(message) => message,
            None => {
                if !version_changes.is_empty() {
                    println!("Cancelled, nothing committed. The version changes stay staged.");
                } else {
                    println!("Cancelled, nothing committed.");
                }
                return Ok(());
            }
        }
    } else {
        let (message, usage_info) = generate_with_retry(config, &mut active_provider, &diff, cli).await?;

        // Final validation before committing
        if message.trim().is_empty() {
            return Err("Aborting commit due to empty commit message.".to_string());
        }

        println!("Generated commit message: \"{}\"\n", message);
        println!("Tokens: {}↑ {}↓", usage_info.input_tokens, usage_info.output_tokens);
        println!("API Cost: ${:.4}", usage_info.total_cost);

        // Display which model was used for Simple Free mode if applicable
        if let Some(model) = &usage_info.model_used {
            println!("Model used: {}", model);
        }
        message
    };

    let saved = crate::last_message::save(&message);

    if cli.clipboard {
        let tool = crate::clipboard::copy(&message)?;
        println!("Copied to the clipboard with {}. Nothing committed.", tool);
        return Ok(());
    }

    if cli.amend {
        let remotes = remotes_containing_head();
        if !remotes.is_empty() {
            println!(
                "Note: the last commit is already on {}. After amending, pushing it needs --force-with-lease.",
                remotes.join(", ")
            );
        }
    }

    let committed = match &amend_target {
        Some(target) => target.check().and_then(|_| create_git_commit(&message, true)),
        None => create_git_commit(&message, cli.amend),
    };
    if let Err(e) = committed {
        eprintln!("{}", failed_commit_note(&message, &saved, cli.amend));
        return Err(e);
    }

    // Tag the commit that carries the new version and push the tag.
    if cli.version_github {
        update_github_version(&new_version)?;
    }
    if cli.amend {
        println!("Last commit amended.");
    } else {
        println!("Commit successfully created.");
    }

    sync_remotes(cli)
}

/// --pull, then --push or --push-all, after a commit.
pub fn sync_remotes(cli: &Cli) -> Result<(), String> {
    if cli.pull {
        pull_changes()?;
    }
    if cli.push || cli.push_all {
        push_changes(cli)?;
    }
    Ok(())
}

/// Pulls the current branch, setting its upstream when the branch exists on
/// origin. A branch that is not on origin yet has nothing to pull: the step is
/// skipped and a push can still follow.
fn pull_changes() -> Result<(), String> {
    // Проверяем, имеет ли текущая ветка upstream
    let check_upstream = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"])
        .output()
        .map_err(|e| format!("Failed to check upstream branch: {}", e))?;

    let has_upstream = check_upstream.status.success()
        && !String::from_utf8_lossy(&check_upstream.stdout).trim().is_empty();

    // Получаем имя текущей ветки
    let branch_output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .map_err(|e| format!("Failed to get current branch name: {}", e))?;

    let branch_name = String::from_utf8_lossy(&branch_output.stdout).trim().to_string();

    if !has_upstream {
        // Проверяем существование удаленной ветки
        let remote_branch_check = Command::new("git")
            .args(["ls-remote", "--heads", "origin"])
            .arg(format!("refs/heads/{}", branch_name))
            .output()
            .map_err(|e| format!("Failed to check remote branch: {}", e))?;

        let remote_branch_exists = remote_branch_check.status.success()
            && !String::from_utf8_lossy(&remote_branch_check.stdout).trim().is_empty();

        if remote_branch_exists {
            // Настраиваем upstream для существующей удаленной ветки
            let remote_url_info = get_remote_https_url("origin")
                .map(|url| format!(" ({})", url))
                .unwrap_or_default();
            println!("Setting upstream for branch '{}' to 'origin/{}'{}", branch_name, branch_name, remote_url_info);
            let set_upstream = Command::new("git")
                .arg("branch")
                .arg(format!("--set-upstream-to=origin/{}", branch_name))
                .arg(&branch_name)
                .output()
                .map_err(|e| format!("Failed to set upstream: {}", e))?;

            if !set_upstream.status.success() {
                return Err(String::from_utf8_lossy(&set_upstream.stderr).to_string());
            }
        } else {
            // Если удаленная ветка не существует, пропускаем pull
            println!("Skipping pull: remote branch 'origin/{}' does not exist yet", branch_name);
            return Ok(());
        }
    }

    let pull_output = Command::new("git")
        .args(["pull", "--no-rebase", "--no-edit"])
        .output()
        .map_err(|e| format!("Failed to execute git pull: {}", e))?;

    if !pull_output.status.success() {
        let error_msg = String::from_utf8_lossy(&pull_output.stderr);
        if error_msg.contains("Automatic merge failed") {
            return Err("Automatic merge failed. Please resolve conflicts manually.".to_string());
        }

        return Err(format!("Failed to pull changes: {}", error_msg));
    }

    println!("Successfully pulled changes.");
    Ok(())
}

/// Pushes the current branch to origin (setting the upstream when it has none),
/// or to every remote with --push-all.
fn push_changes(cli: &Cli) -> Result<(), String> {
    // Получаем имя текущей ветки
    let branch_output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .map_err(|e| format!("Failed to get current branch name: {}", e))?;

    let branch_name = String::from_utf8_lossy(&branch_output.stdout).trim().to_string();

    // Determine which remotes to push to
    let remotes: Vec<String> = if cli.push_all {
        let remotes_output = Command::new("git")
            .arg("remote")
            .output()
            .map_err(|e| format!("Failed to list git remotes: {}", e))?;

        let remotes_str = String::from_utf8_lossy(&remotes_output.stdout).trim().to_string();
        if remotes_str.is_empty() {
            return Err("No remotes configured. Add a remote first with `git remote add`.".to_string());
        }
        remotes_str.lines().map(|s| s.to_string()).collect()
    } else {
        vec!["origin".to_string()]
    };

    for remote in &remotes {
        // Проверяем, имеет ли текущая ветка upstream для данного remote
        let check_upstream = Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"])
            .output()
            .map_err(|e| format!("Failed to check upstream branch: {}", e))?;

        let has_upstream_for_remote = check_upstream.status.success()
            && String::from_utf8_lossy(&check_upstream.stdout).trim() == format!("{}/{}", remote, branch_name);

        let remote_url_info = get_remote_https_url(remote)
            .map(|url| format!(" ({})", url))
            .unwrap_or_default();

        let push_args: Vec<&str> = if has_upstream_for_remote || remotes.len() > 1 {
            // For multi-remote or when upstream exists, push explicitly to the remote
            vec!["push", remote.as_str(), branch_name.as_str()]
        } else {
            // Single remote without upstream — set it up
            println!("Setting upstream for branch '{}' to '{}/{}'{}", branch_name, remote, branch_name, remote_url_info);
            vec!["push", "--set-upstream", remote.as_str(), branch_name.as_str()]
        };

        let push_output = Command::new("git")
            .args(&push_args)
            .output()
            .map_err(|e| format!("Failed to execute git push to {}: {}", remote, e))?;

        if !push_output.status.success() {
            let stderr = String::from_utf8_lossy(&push_output.stderr).to_string();
            eprintln!("Failed to push to {}{}: {}", remote, remote_url_info, stderr.trim());
            if !cli.push_all {
                return Err(stderr);
            }
            // For --push-all, continue to next remote even if one fails
            continue;
        }

        println!("Changes successfully pushed to {}/{}{}.", remote, branch_name, remote_url_info);
    }

    if cli.push_all {
        println!("Push to all remotes completed ({} remote(s)).", remotes.len());
    }
    Ok(())
}

/// Asks the active provider for a message, retrying up to `retry_attempts` times.
/// Retry notes go to stderr, so stdout stays clean for --dry-run. The provider is
/// `&mut` because Simple Free records model results in it: later calls in the
/// same run (retries, more candidates) must see them.
pub async fn generate_with_retry(
    config: &Config,
    provider: &mut ProviderConfig,
    diff: &str,
    cli: &Cli,
) -> Result<(String, UsageInfo), String> {
    ask_with_retry(config, provider, &Ask::Message(diff), cli).await
}

/// What a request asks the model for.
pub enum Ask<'a> {
    /// A commit message for this diff, shaped by the message options of the run.
    Message(&'a str),
    /// A plain answer to a ready prompt, such as the file groups of --by-feature.
    Text(&'a str),
}

impl Ask<'_> {
    /// The prompt to send, and the message options when the answer is a commit message.
    fn prepare(&self, cli: &Cli) -> (String, Option<PromptOptions>) {
        match self {
            Ask::Message(diff) => {
                let (prompt, opts) = prepare_prompt(diff, cli);
                (prompt, Some(opts))
            }
            Ask::Text(prompt) => (prompt.to_string(), None),
        }
    }
}

/// Turns a raw reply into the answer: the finished commit message, or for
/// `Ask::Text` the reply without its reasoning blocks.
fn finish_reply(raw: &str, opts: &Option<PromptOptions>, verbose: bool) -> Result<String, String> {
    if let Some(opts) = opts {
        return finish(raw, opts, verbose);
    }
    let (text, reasoning) = split_reasoning(raw);
    if verbose {
        if let Some(reasoning) = reasoning {
            println!("\n=== Model reasoning ===\n{}", reasoning);
        }
    }
    let text = text.trim();
    if text.is_empty() {
        return Err("The model returned an empty reply".to_string());
    }
    Ok(text.to_string())
}

/// `generate_with_retry` for any request: retries a failed call up to
/// `retry_attempts` times, with notes on stderr.
pub async fn ask_with_retry(
    config: &Config,
    provider: &mut ProviderConfig,
    ask: &Ask<'_>,
    cli: &Cli,
) -> Result<(String, UsageInfo), String> {
    let mut attempt_count = 0;
    loop {
        if attempt_count > 0 {
            eprintln!("Retry attempt {} of {}", attempt_count + 1, config.retry_attempts);
            tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
        }

        let result = match provider {
            ProviderConfig::OpenRouter(c) => generate_openrouter_commit_message(c, ask, cli).await,
            ProviderConfig::Ollama(c) => generate_ollama_commit_message(c, ask, cli).await,
            ProviderConfig::OpenAICompatible(c) => generate_openai_compatible_commit_message(c, ask, cli).await,
            ProviderConfig::SimpleFreeOpenRouter(c) => generate_simple_free_commit_message(c, ask, cli).await,
            ProviderConfig::ClaudeCode(c) => generate_claude_code_commit_message(c, ask, cli).await,
            ProviderConfig::OpenCode(c) => generate_opencode_commit_message(c, ask, cli).await,
        };

        match result {
            Ok(result) => {
                if attempt_count > 0 {
                    eprintln!("Successfully generated commit message after {} attempts", attempt_count + 1);
                }
                return Ok(result);
            }
            Err(e) => {
                eprintln!("Attempt {} failed: {}", attempt_count + 1, e);
                attempt_count += 1;
                if attempt_count >= config.retry_attempts {
                    return Err(format!(
                        "Failed to generate commit message after {} attempts. Last error: {}",
                        config.retry_attempts, e
                    ));
                }
            }
        }
    }
}

// Shared by all generators: the prompt for this run and the reply handling.
fn prepare_prompt(diff: &str, cli: &Cli) -> (String, PromptOptions) {
    let opts = PromptOptions::from_cli(cli);
    let processed_diff = process_git_diff_output(diff, cli.no_aicommitignore);
    let prompt = build_prompt(&processed_diff, &opts);
    (prompt, opts)
}

/// Text of a chat completions reply. Prints the reasoning in verbose mode and
/// explains an empty answer from a model that spent its budget on reasoning.
fn reply_text(message: &OpenRouterMessage, cli: &Cli) -> Result<String, String> {
    if cli.verbose {
        if let Some(reasoning) = message.reasoning_text() {
            println!("\n=== Model reasoning ===\n{}", reasoning.trim());
        }
    }
    if message.content.trim().is_empty() && message.reasoning_text().is_some() {
        return Err("The model returned reasoning but no message; raise max_tokens for this model".to_string());
    }
    Ok(message.content.clone())
}

/// Error text for a failed HTTP response, with the start of its body.
async fn api_error(response: reqwest::Response) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let body = body.trim();
    if body.is_empty() {
        format!("API request failed: {}", status)
    } else {
        let short: String = body.chars().take(300).collect();
        format!("API request failed: {} - {}", status, short)
    }
}

/// Runs an agent CLI (claude, opencode) with the prompt as its last argument.
fn run_agent_cli(program: &str, args: &[&str], prompt: &str, install_hint: &str) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .arg(prompt)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // The agent makes its own API calls: hand it the proxy through the standard variables.
    if let Some(proxy) = crate::http::proxy() {
        for key in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "https_proxy", "http_proxy", "all_proxy"] {
            command.env(key, &proxy);
        }
    }
    let child = command.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("'{}' not found. {}", program, install_hint)
        } else {
            format!("Failed to execute {}: {}", program, e)
        }
    })?;
    // Agents can run long, so only a timeout the user set limits them.
    let output = match crate::http::explicit_timeout() {
        Some(secs) => wait_with_deadline(child, std::time::Duration::from_secs(secs), program)?,
        None => child
            .wait_with_output()
            .map_err(|e| format!("Failed to execute {}: {}", program, e))?,
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{} failed with exit code {}: {}", program, output.status.code().unwrap_or(-1), stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Waits for a child process and kills it once the deadline passes.
fn wait_with_deadline(
    mut child: std::process::Child,
    limit: std::time::Duration,
    program: &str,
) -> Result<std::process::Output, String> {
    use std::io::Read;
    fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        })
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| format!("Failed to wait for {}: {}", program, e))? {
            Some(status) => break status,
            None if started.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} did not finish within {} seconds (--timeout)", program, limit.as_secs()));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    };
    Ok(std::process::Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod diff_tests {
    use super::{process_git_diff_output, split_file_sections};
    use crate::MAX_DIFF_CHARS;

    fn file_diff(name: &str, lines: usize) -> String {
        let mut s = format!("diff --git a/{0} b/{0}\n--- a/{0}\n+++ b/{0}\n@@ -0,0 +1,{1} @@\n", name, lines);
        for i in 0..lines {
            s.push_str(&format!("+line {} of {}\n", i, name));
        }
        s
    }

    #[test]
    fn large_files_are_cut_one_by_one() {
        let big = file_diff("big.txt", 600);
        let small = file_diff("small.txt", 3);
        let other = file_diff("other.txt", 400);
        let diff = format!("{}{}{}", big, small, other);
        assert!(diff.len() > MAX_DIFF_CHARS);
        let out = process_git_diff_output(&diff, true);
        assert!(out.len() <= MAX_DIFF_CHARS, "{} chars", out.len());
        assert!(out.contains(&small), "a small file is kept whole");
        assert!(out.contains("diff --git a/other.txt b/other.txt"));
        assert_eq!(out.matches("[... diff for this file truncated due to length ...]").count(), 2);
        assert!(!out.contains("total diff truncated"));
    }

    #[test]
    fn small_diffs_are_unchanged_and_sections_split_on_headers_only() {
        let diff = file_diff("a.txt", 2) + &file_diff("b.txt", 2);
        assert_eq!(process_git_diff_output(&diff, true), diff);
        let text = "+ mentions diff --git inline\n";
        let sections = split_file_sections(&diff);
        assert_eq!(sections.len(), 2);
        assert_eq!(split_file_sections(text), vec![text]);
        let multibyte = "diff --git a/r.txt b/r.txt\n".to_string() + &"+ж\n".repeat(9000);
        let out = process_git_diff_output(&multibyte, true);
        assert!(out.len() <= MAX_DIFF_CHARS && out.contains("truncated"));
    }
}

#[cfg(all(test, unix))]
mod agent_cli_tests {
    use super::wait_with_deadline;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn deadline_stops_a_slow_child() {
        let child = Command::new("sleep").arg("5").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let started = Instant::now();
        assert!(wait_with_deadline(child, Duration::from_millis(300), "sleep").is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn fast_child_output_is_kept() {
        let child = Command::new("echo").arg("hi").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let out = wait_with_deadline(child, Duration::from_secs(5), "echo").unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hi");
    }
}

// From: 039_function_generate_openrouter_commit_message.rs
pub async fn generate_openrouter_commit_message(config: &OpenRouterConfig, ask: &Ask<'_>, cli: &Cli) -> Result<(String, UsageInfo), String> {
    let client = crate::http::client(60)?;
    let (prompt, opts) = ask.prepare(cli);

    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: OpenRouter");
        println!("Model: {}", config.model);
        println!("Max tokens: {}", token_budget(&config.model, config.max_tokens));
        println!("Temperature: {}", config.temperature);
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Sending request to API ===");
    }

    let request_body = chat_request_body(&config.model, &prompt, config.max_tokens, config.temperature, false);

    let response = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", config.api_key))
        .header("HTTP-Referer", "https://suenot.github.io/aicommit/")
        .header("X-Title", "aicommit")
        .header("X-Description", "A CLI tool that generates concise and descriptive git commit messages")
        .json(&request_body)
        .send()
        .await
        .map_err(|e| format!("Failed to send request: {}", e))?;

    if !response.status().is_success() {
        return Err(api_error(response).await);
    }

    let response_data: OpenRouterResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    let choice = response_data.choices.first().ok_or("No choices in response")?;
    let raw_message = reply_text(&choice.message, cli)?;
    let message = finish_reply(&raw_message, &opts, cli.verbose)?;

    let usage = UsageInfo {
        input_tokens: response_data.usage.prompt_tokens,
        output_tokens: response_data.usage.completion_tokens,
        // Rough estimate: $0.14 per 100K tokens (mistral-tiny)
        total_cost: (response_data.usage.total() as f32) * 0.0000014,
        model_used: Some(config.model.clone()),
    };

    Ok((message, usage))
}

// From: 040_function_generate_ollama_commit_message.rs
pub async fn generate_ollama_commit_message(config: &OllamaConfig, ask: &Ask<'_>, cli: &Cli) -> Result<(String, UsageInfo), String> {
    // Local models can be slow to load, so Ollama gets a longer default timeout.
    let client = crate::http::client(120)?;
    let (prompt, opts) = ask.prepare(cli);
    let num_predict = token_budget(&config.model, config.max_tokens);

    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: Ollama");
        println!("Model: {}", config.model);
        println!("URL: {}", config.url);
        println!("Max tokens: {}", num_predict);
        println!("Temperature: {}", config.temperature);
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Sending request to API ===");
    }

    // Reasoning models get no temperature, as with the chat APIs.
    let mut options = json!({ "num_predict": num_predict });
    if !is_reasoning_model(&config.model) {
        options["temperature"] = json!(config.temperature);
    }
    let request_body = json!({
        "model": config.model,
        "prompt": prompt,
        "stream": false,
        "options": options
    });

    let response = client
        .post(format!("{}/api/generate", config.url.trim_end_matches('/')))
        .json(&request_body)
        .send()
        .await
        .map_err(|e| format!("HTTP request failed: {}", e))?;

    if !response.status().is_success() {
        return Err(api_error(response).await);
    }

    let json: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response JSON: {}", e))?;

    if cli.verbose {
        if let Some(thinking) = json["thinking"].as_str().filter(|t| !t.trim().is_empty()) {
            println!("\n=== Model reasoning ===\n{}", thinking.trim());
        }
    }

    let raw_message = json["response"]
        .as_str()
        .ok_or_else(|| "No text found in API response".to_string())?;
    let commit_message = finish_reply(raw_message, &opts, cli.verbose)?;

    // Ollama reports token counts; estimate from the text when it does not.
    let input_tokens = json["prompt_eval_count"].as_i64().map(|n| n as i32).unwrap_or((prompt.len() / 4) as i32);
    let output_tokens = json["eval_count"].as_i64().map(|n| n as i32).unwrap_or((commit_message.len() / 4) as i32);

    let usage = UsageInfo {
        input_tokens,
        output_tokens,
        total_cost: 0.0,
        model_used: Some(config.model.clone()),
    };

    Ok((commit_message, usage))
}

// From: 041_function_generate_openai_compatible_commit_message.rs
pub async fn generate_openai_compatible_commit_message(config: &OpenAICompatibleConfig, ask: &Ask<'_>, cli: &Cli) -> Result<(String, UsageInfo), String> {
    let client = crate::http::client(60)?;
    let (prompt, opts) = ask.prepare(cli);

    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: OpenAI Compatible");
        println!("Model: {}", config.model);
        println!("API URL: {}", config.api_url);
        println!("Max tokens: {}", token_budget(&config.model, config.max_tokens));
        println!("Temperature: {}", config.temperature);
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Sending request to API ===");
    }

    let request_body = chat_request_body(&config.model, &prompt, config.max_tokens, config.temperature, true);

    let response = client
        .post(&config.api_url)
        .header("Authorization", format!("Bearer {}", config.api_key))
        .json(&request_body)
        .send()
        .await
        .map_err(|e| format!("Failed to send request: {}", e))?;

    if !response.status().is_success() {
        return Err(api_error(response).await);
    }

    let response_data: OpenRouterResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    let choice = response_data.choices.first().ok_or("No choices in response")?;
    let raw_message = reply_text(&choice.message, cli)?;
    let message = finish_reply(&raw_message, &opts, cli.verbose)?;

    let usage = UsageInfo {
        input_tokens: response_data.usage.prompt_tokens,
        output_tokens: response_data.usage.completion_tokens,
        total_cost: 0.0, // The price of an OpenAI-compatible API is not known
        model_used: Some(config.model.clone()),
    };

    Ok((message, usage))
}

// From: 042_function_generate_simple_free_commit_message.rs
pub async fn generate_simple_free_commit_message(
    config: &mut SimpleFreeOpenRouterConfig,
    ask: &Ask<'_>,
    cli: &Cli
) -> Result<(String, UsageInfo), String> {
    let client = crate::http::client(15)?;
    let request_timeout = crate::http::timeout_secs(15) + 15;
    
    // Get available free models
    if cli.verbose {
        println!("\n=== Getting available free models from OpenRouter ===");
        println!("API Key: {}", config.api_key.chars().take(8).collect::<String>() + "..." + &config.api_key.chars().rev().take(4).collect::<String>());
    }
    
    let available_models = match get_available_free_models(&config.api_key, cli.simulate_offline).await {
        Ok(models) => models,
        Err(e) => {
            // stderr, so `msg=$(aicommit --dry-run)` captures only the message.
            eprintln!("Error fetching models from OpenRouter: {}", e);
            eprintln!("This could be due to network connectivity issues or API changes.");
            eprintln!("Using fallback predefined free models list...");
            
            // As a last resort, try to use our predefined list directly
            match fallback_to_preferred_models() {
                Ok(models) => models,
                Err(e) => return Err(format!("Failed to get models and fallback also failed: {}", e)),
            }
        }
    };
    
    if cli.verbose {
        println!("Found {} free models:", available_models.len());
        for (i, model) in available_models.iter().enumerate().take(10) {
            println!("  {}. {}", i+1, model);
        }
        if available_models.len() > 10 {
            println!("  ... and {} more", available_models.len() - 10);
        }
    }
    
    if available_models.is_empty() {
        return Err("No free models available on OpenRouter".to_string());
    }
    
    // Find the best available model using our advanced management system
    let model = find_best_available_model(&available_models, config)
        .ok_or_else(|| "Failed to find a suitable model, please try again later".to_string())?;
    
    let (prompt, opts) = ask.prepare(cli);

    // Show context in verbose mode
    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: Simple Free OpenRouter");
        println!("Model: {}", model);
        let model_status = if let Some(stats) = config.model_stats.get(&model) {
            if stats.blacklisted {
                "BLACKLISTED (being retried)"
            } else if stats.jail_until.is_some() && stats.jail_until.unwrap() > chrono::Utc::now() {
                "JAILED (being retried)"
            } else {
                "ACTIVE"
            }
        } else {
            "NEW (no history)"
        };
        println!("Model status: {}", model_status);
        println!("Max tokens: {}", token_budget(&model, config.max_tokens));
        println!("Temperature: {}", config.temperature);
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Sending request to API ===");
    }

    let request_body = chat_request_body(&model, &prompt, config.max_tokens, config.temperature, false);

    // Function to make an API request
    let make_request = async {
        client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", config.api_key))
            .header("HTTP-Referer", "https://suenot.github.io/aicommit/")
            .header("X-Title", "aicommit")
            .header("X-Description", "A CLI tool that generates concise and descriptive git commit messages")
            .json(&request_body)
            .send()
            .await
    };

    // Make the request with a timeout
    let response = match tokio::time::timeout(std::time::Duration::from_secs(request_timeout), make_request).await {
        Ok(result) => match result {
            Ok(response) => response,
            Err(e) => {
                // Record failure with the model
                let stats = config.model_stats.entry(model.clone()).or_default();
                record_model_failure(stats);
                
                // Save the updated config
                save_simple_free_config(config)?;
                
                return Err(format!("Request error: {}", e));
            },
        },
        Err(_) => {
            // Record failure with the model - but be careful not to penalize for network timeouts
            // Only record as a model failure if this is repeated
            let stats = config.model_stats.entry(model.clone()).or_default();
            
            // Check if this is likely a network issue rather than model issue
            let is_likely_network_issue = stats.failure_count == 0 || 
                (stats.last_success.is_some() && 
                 chrono::Utc::now() - stats.last_success.unwrap() < chrono::Duration::hours(1));
            
            if !is_likely_network_issue {
                record_model_failure(stats);
                save_simple_free_config(config)?;
            }
            
            return Err(format!("Request timed out after {} seconds", request_timeout));
        },
    };

    if !response.status().is_success() {
        // Get the status code before consuming the response
        let status_code = response.status();
        
        // Try to get the error message from the response
        let error_text = match response.text().await {
            Ok(text) => format!("API error response: {}", text),
            Err(_) => format!("API returned status code: {}", status_code),
        };
        
        if cli.verbose {
            println!("Request failed for model {}: {}", model, error_text);
        }
        
        // Record failure with the model
        let stats = config.model_stats.entry(model.clone()).or_default();
        record_model_failure(stats);
        
        // Save the updated config
        save_simple_free_config(config)?;
        
        return Err(format!("API request failed with model {}: {}", model, error_text));
    }

    // Try to parse the response body
    let response_text = response.text().await
        .map_err(|e| format!("Failed to read response body: {}", e))?;

    let response_data: Result<OpenRouterResponse, _> = serde_json::from_str(&response_text);

    if let Err(e) = &response_data {
        if cli.verbose {
            println!("Failed to parse response: {}", e);
            println!("Response body: {}", response_text);
        }
        
        // Record failure with the model
        let stats = config.model_stats.entry(model.clone()).or_default();
        record_model_failure(stats);
        
        // Save the updated config
        save_simple_free_config(config)?;
        
        return Err(format!("Failed to parse response JSON: {} (Response: {})", e, 
                         if response_text.len() > 100 { 
                             format!("{}...", &response_text[..100]) 
                         } else { 
                             response_text.clone() 
                         }));
    }
    
    let response_data = response_data.unwrap();
    
    let raw_message = response_data.choices
        .first()
        .ok_or_else(|| {
            // Record failure with the model
            let stats = config.model_stats.entry(model.clone()).or_default();
            record_model_failure(stats);

            // Save the updated config
            let _ = save_simple_free_config(config);

            "No choices in response"
        })?
        .message
        .clone();

    // Clean and validate the message; a bad reply counts against the model.
    let message = match reply_text(&raw_message, cli).and_then(|text| finish_reply(&text, &opts, cli.verbose)) {
        Ok(message) => message,
        Err(e) => {
            let stats = config.model_stats.entry(model.clone()).or_default();
            record_model_failure(stats);
            let _ = save_simple_free_config(config);
            return Err(e);
        }
    };

    // Calculate usage info
    let usage = UsageInfo {
        input_tokens: response_data.usage.prompt_tokens,
        output_tokens: response_data.usage.completion_tokens,
        total_cost: 0.0, // It's free!
        model_used: Some(model.clone()),
    };

    // Record success with the model
    let stats = config.model_stats.entry(model.clone()).or_default();
    record_model_success(stats);
    
    // Update last used model
    config.last_used_model = Some(model.clone());
    
    // Save the updated config
    save_simple_free_config(config)?;

    if cli.verbose {
        println!("Successfully generated commit message using model: {}", model);
    }

    Ok((message, usage))
}

// From: 043_function_generate_claude_code_commit_message.rs
pub async fn generate_claude_code_commit_message(_config: &ClaudeCodeConfig, ask: &Ask<'_>, cli: &Cli) -> Result<(String, UsageInfo), String> {
    let (prompt, opts) = ask.prepare(cli);
    let model = cli.model.as_deref().map(str::trim).filter(|m| !m.is_empty());

    let mut args = vec!["-p"];
    if let Some(model) = model {
        args.push("--model");
        args.push(model);
    }

    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: Claude Code");
        if let Some(model) = model {
            println!("Model: {}", model);
        }
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Executing: claude {} \"<prompt>\" ===", args.join(" "));
    }

    let stdout = run_agent_cli(
        "claude",
        &args,
        &prompt,
        "Install Claude Code and make sure 'claude' is in your PATH: https://docs.anthropic.com/en/docs/claude-code",
    )?;
    let commit_message = finish_reply(&stdout, &opts, cli.verbose)?;

    // Claude Code does not report tokens, so estimate them from the text.
    let usage = UsageInfo {
        input_tokens: (prompt.len() / 4) as i32,
        output_tokens: (commit_message.len() / 4) as i32,
        total_cost: 0.0, // Billed by Claude Code itself
        model_used: Some(model.unwrap_or("claude-code").to_string()),
    };

    Ok((commit_message, usage))
}

// From: 044_function_generate_opencode_commit_message.rs
pub async fn generate_opencode_commit_message(_config: &OpenCodeConfig, ask: &Ask<'_>, cli: &Cli) -> Result<(String, UsageInfo), String> {
    let (prompt, opts) = ask.prepare(cli);
    let model = cli.model.as_deref().map(str::trim).filter(|m| !m.is_empty());

    let mut args = vec!["run"];
    if let Some(model) = model {
        args.push("--model");
        args.push(model);
    }

    if cli.verbose {
        println!("\n=== Context for LLM ===");
        println!("Provider: OpenCode");
        if let Some(model) = model {
            println!("Model: {}", model);
        }
        println!("\n=== Prompt ===\n{}", prompt);
        println!("\n=== Executing: opencode {} \"<prompt>\" ===", args.join(" "));
    }

    let stdout = run_agent_cli(
        "opencode",
        &args,
        &prompt,
        "Install OpenCode and make sure 'opencode' is in your PATH: https://opencode.ai",
    )?;
    let commit_message = finish_reply(&stdout, &opts, cli.verbose)?;

    // OpenCode does not report tokens, so estimate them from the text.
    let usage = UsageInfo {
        input_tokens: (prompt.len() / 4) as i32,
        output_tokens: (commit_message.len() / 4) as i32,
        total_cost: 0.0, // Billed by OpenCode or its provider
        model_used: Some(model.unwrap_or("opencode").to_string()),
    };

    Ok((commit_message, usage))
}

#[cfg(test)]
mod amend_tests {
    use super::{failed_commit_note, has_parent};

    #[test]
    fn parent_headers_mark_a_non_root_commit() {
        let child = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nparent 1111111111111111111111111111111111111111\nauthor A <a@b> 1 +0000\n\nparent in the message\n";
        let root = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nauthor A <a@b> 1 +0000\n\nparent in the message\n";
        assert!(has_parent(child));
        assert!(!has_parent(root));
    }

    #[test]
    fn failed_commit_note_shows_the_message_and_the_right_retry() {
        let note = failed_commit_note("feat: x", &Ok(()), false);
        assert!(note.contains("feat: x") && note.contains("git commit -F -") && !note.contains("--amend"));
        let note = failed_commit_note("feat: x", &Ok(()), true);
        assert!(note.contains("still the commit to amend") && note.contains("git commit --amend -F -"));
        let note = failed_commit_note("feat: x", &Err("disk full".into()), false);
        assert!(note.contains("feat: x") && note.contains("could not be saved (disk full)") && !note.contains("aicommit --last"));
    }
}
