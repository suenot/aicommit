//! `aicommit --init`: a short setup for the repository aicommit runs in.
//! Each step is skipped when it is already done, so running it again is safe.

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

use dialoguer::{theme::ColorfulTheme, Confirm, Input};

use crate::types::{Config, ProviderConfig};

pub async fn run() -> Result<(), String> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err("--init asks questions, so it needs an interactive terminal.".to_string());
    }
    let root = repo_root()?;
    let theme = ColorfulTheme::default();
    eprintln!("Setting up aicommit for {}\n", root.display());

    // 1. A provider in ~/.aicommit.json. A config that does not parse stops
    // here instead of being replaced.
    let config = Config::load()?;
    if config.providers.is_empty() {
        eprintln!("No provider is set up yet.");
        let config = Config::setup_interactive().await?;
        eprintln!("✓ Provider: {}", active_provider(&config));
    } else {
        eprintln!("✓ Provider: {}", active_provider(&config));
    }

    // 2. .gitignore in the repository root.
    let gitignore = root.join(".gitignore");
    if gitignore.exists() {
        eprintln!("✓ .gitignore exists");
    } else if confirm(&theme, "There is no .gitignore. Create one from the default template (~/.default_gitignore)?", true)? {
        fs::write(&gitignore, Config::get_default_gitignore()?)
            .map_err(|e| format!("Failed to create .gitignore: {}", e))?;
        eprintln!("✓ Created .gitignore");
    }

    // 3. The prepare-commit-msg hook.
    if crate::hooks::installed()? {
        eprintln!("✓ The prepare-commit-msg hook is installed");
    } else if confirm(&theme, "Install the prepare-commit-msg hook, so a plain `git commit` gets a generated message?", false)? {
        crate::hooks::install_hook()?;
    }

    // 4. Message options for this repository, kept as AICOMMIT_* keys in .env.
    let env_path = root.join(".env");
    if confirm(&theme, "Set message options for this repository (language, gitmoji, subject length)?", false)? {
        let current = fs::read_to_string(&env_path).unwrap_or_default();
        let existing = crate::settings::parse_dotenv(&current);
        let get = |key: &str| existing.get(key).cloned().unwrap_or_default();
        let locale: String = Input::with_theme(&theme)
            .with_prompt("Message language (en, ru, de, ...)")
            .default(Some(get("AICOMMIT_LOCALE")).filter(|l| !l.is_empty()).unwrap_or_else(|| "en".to_string()))
            .interact_text()
            .map_err(|e| e.to_string())?;
        let gitmoji = confirm(&theme, "Start messages with a gitmoji?", get("AICOMMIT_GITMOJI") == "true")?;
        let max_length: String = Input::with_theme(&theme)
            .with_prompt("Maximum subject length (empty: no limit)")
            .default(get("AICOMMIT_MAX_LENGTH"))
            .allow_empty(true)
            .validate_with(|v: &String| -> Result<(), &str> {
                if v.trim().is_empty() || v.trim().parse::<usize>().is_ok_and(|n| n > 0) {
                    Ok(())
                } else {
                    Err("enter a positive number or leave it empty")
                }
            })
            .interact_text()
            .map_err(|e| e.to_string())?;
        let locale = locale.trim();
        let updated = set_env_keys(
            &current,
            &[
                ("AICOMMIT_LOCALE", (!locale.is_empty() && !locale.eq_ignore_ascii_case("en")).then(|| locale.to_string())),
                ("AICOMMIT_GITMOJI", gitmoji.then(|| "true".to_string())),
                ("AICOMMIT_MAX_LENGTH", Some(max_length.trim().to_string()).filter(|v| !v.is_empty())),
            ],
        );
        if updated != current {
            fs::write(&env_path, &updated).map_err(|e| format!("Failed to write .env: {}", e))?;
            eprintln!("✓ Saved to .env");
        } else {
            eprintln!("✓ .env already has these options");
        }
        if env_path.exists() && !is_ignored(&root, ".env")
            && confirm(&theme, ".env is not ignored by git, and such files often hold secrets. Add it to .gitignore?", true)?
        {
            append_line(&gitignore, ".env")?;
            eprintln!("✓ Added .env to .gitignore");
        }
    }

    // 5. commitlint needs no setup; say when its rules will be used.
    if let Some(rules) = crate::commitlint::load(&root) {
        eprintln!("✓ commitlint config found ({}): messages will follow its rules", rules.source);
    }

    eprintln!("\nDone. Stage your changes and run aicommit.");
    Ok(())
}

fn confirm(theme: &ColorfulTheme, prompt: &str, default: bool) -> Result<bool, String> {
    Confirm::with_theme(theme)
        .with_prompt(prompt)
        .default(default)
        .interact()
        .map_err(|e| e.to_string())
}

fn repo_root() -> Result<PathBuf, String> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| format!("Failed to run git: {}", e))?;
    let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || root.is_empty() {
        return Err("Run aicommit --init inside a git repository.".to_string());
    }
    Ok(PathBuf::from(root))
}

fn active_provider(config: &Config) -> String {
    let found = config.providers.iter().find_map(|p| {
        let (kind, id, model) = match p {
            ProviderConfig::OpenRouter(c) => ("OpenRouter", &c.id, Some(&c.model)),
            ProviderConfig::Ollama(c) => ("Ollama", &c.id, Some(&c.model)),
            ProviderConfig::OpenAICompatible(c) => ("OpenAI-compatible", &c.id, Some(&c.model)),
            ProviderConfig::SimpleFreeOpenRouter(c) => ("Simple Free OpenRouter", &c.id, None),
            ProviderConfig::ClaudeCode(c) => ("Claude Code", &c.id, None),
            ProviderConfig::OpenCode(c) => ("OpenCode", &c.id, None),
        };
        (*id == config.active_provider).then(|| match model {
            Some(model) if !model.is_empty() => format!("{} ({})", kind, model),
            _ => kind.to_string(),
        })
    });
    found.unwrap_or_else(|| "none is active; set one with --set <id>".to_string())
}

fn is_ignored(root: &Path, path: &str) -> bool {
    Command::new("git")
        .current_dir(root)
        .args(["check-ignore", "-q", "--", path])
        .status()
        .is_ok_and(|s| s.success())
}

fn append_line(path: &Path, line: &str) -> Result<(), String> {
    let mut text = fs::read_to_string(path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(line);
    text.push('\n');
    fs::write(path, text).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

/// Sets or removes KEY=value lines in .env text and keeps every other line.
/// A key given None is removed; a new key is added at the end.
pub fn set_env_keys(content: &str, updates: &[(&str, Option<String>)]) -> String {
    let key_of = |line: &str| -> Option<String> {
        let line = line.trim_start();
        let line = line.strip_prefix("export ").unwrap_or(line);
        line.split_once('=').map(|(k, _)| k.trim().to_string())
    };
    let render = |key: &str, value: &str| {
        if value.chars().any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\'')) {
            format!("{}=\"{}\"", key, value.replace('"', "\\\""))
        } else {
            format!("{}={}", key, value)
        }
    };
    let mut done = vec![false; updates.len()];
    let mut out: Vec<String> = Vec::new();
    for line in content.lines() {
        let slot = key_of(line).and_then(|k| updates.iter().position(|(u, _)| *u == k));
        match slot {
            None => out.push(line.to_string()),
            Some(i) if done[i] => {}
            Some(i) => {
                done[i] = true;
                if let Some(value) = &updates[i].1 {
                    out.push(render(updates[i].0, value));
                }
            }
        }
    }
    for (i, (key, value)) in updates.iter().enumerate() {
        if let (false, Some(value)) = (done[i], value) {
            out.push(render(key, value));
        }
    }
    let mut text = out.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_keys_are_set_replaced_and_removed() {
        let before = "# project\nOPENAI_KEY=x\nexport AICOMMIT_LOCALE=ru\nAICOMMIT_GITMOJI=true\nAICOMMIT_LOCALE=de\n";
        let after = set_env_keys(
            before,
            &[
                ("AICOMMIT_LOCALE", Some("fr".into())),
                ("AICOMMIT_GITMOJI", None),
                ("AICOMMIT_MAX_LENGTH", Some("50".into())),
            ],
        );
        assert_eq!(after, "# project\nOPENAI_KEY=x\nAICOMMIT_LOCALE=fr\nAICOMMIT_MAX_LENGTH=50\n");
        assert_eq!(set_env_keys("", &[("AICOMMIT_LOCALE", None)]), "");
        assert_eq!(set_env_keys("A=1", &[("AICOMMIT_PROMPT", Some("say why".into()))]), "A=1\nAICOMMIT_PROMPT=\"say why\"\n");
        let parsed = crate::settings::parse_dotenv(&after);
        assert_eq!(parsed.get("AICOMMIT_LOCALE").map(String::as_str), Some("fr"));
    }
}
