//! Interactive message choice for `--generate`: show one or more candidate
//! messages, then commit, edit in `$EDITOR`, regenerate, or regenerate with
//! extra context from the user.

use std::io::IsTerminal;

use dialoguer::{theme::ColorfulTheme, Editor, Input, Select};

use crate::git::generate_with_retry;
use crate::types::{Cli, Config, ProviderConfig};

/// Everything from this line down is dropped from an edited message (git's
/// "scissors" line). A plain `#` prefix is not used, because a template such
/// as `#$issue_id: $msg` makes subjects that start with `#`.
const SCISSORS: &str = "# ------------------------ >8 ------------------------";

const EDITOR_HELP: &str = "# Edit the message above. Everything from the line above down is ignored.\n\
# Save and close the editor to go back to the menu; an empty message keeps the previous one.\n";

/// What the user chose for the shown message.
enum Next {
    Use(String),
    Regenerate { context: Option<String> },
    Cancel,
}

/// Runs the interactive loop. Returns the chosen message, or `None` when the
/// user cancels. `action` names the final step in the menu ("Commit", ...).
/// `--generate` asks questions, so it needs a terminal on stdin and stderr.
pub fn require_terminal() -> Result<(), String> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err("--generate needs an interactive terminal. Use --dry-run to print a message instead.".to_string());
    }
    Ok(())
}

pub async fn choose_message(
    config: &Config,
    provider: &mut ProviderConfig,
    diff: &str,
    cli: &Cli,
    action: &str,
) -> Result<Option<String>, String> {
    require_terminal()?;

    let count = cli.generate.unwrap_or(1).max(1);
    let theme = ColorfulTheme::default();
    let mut context: Vec<String> = Vec::new();
    let mut avoid: Vec<String> = Vec::new();

    loop {
        let candidates = generate_candidates(config, provider, diff, cli, count, &context, &avoid).await?;

        let next = if candidates.len() == 1 {
            review(&theme, candidates[0].clone(), action)?
        } else {
            match pick(&theme, &candidates)? {
                Next::Use(message) => review(&theme, message, action)?,
                other => other,
            }
        };

        match next {
            Next::Use(message) => return Ok(Some(message)),
            Next::Cancel => return Ok(None),
            Next::Regenerate { context: Some(extra) } => {
                // New context changes what the model should write, so earlier
                // suggestions are not excluded.
                context.push(extra);
                avoid.clear();
            }
            Next::Regenerate { context: None } => avoid = candidates,
        }
    }
}

/// Asks for `count` messages, one request each. From the second request on, the
/// prompt lists the earlier subjects, so the model writes a different variant.
/// A failed request after at least one success keeps what is there.
async fn generate_candidates(
    config: &Config,
    provider: &mut ProviderConfig,
    diff: &str,
    cli: &Cli,
    count: u8,
    context: &[String],
    avoid: &[String],
) -> Result<Vec<String>, String> {
    let mut messages: Vec<String> = Vec::new();
    let (mut tokens_in, mut tokens_out, mut cost) = (0i64, 0i64, 0f64);
    let mut models: Vec<String> = Vec::new();

    for i in 0..count {
        if count > 1 {
            eprintln!("Generating message {} of {}...", i + 1, count);
        } else {
            eprintln!("Generating message...");
        }

        let mut seen = avoid.to_vec();
        seen.extend(messages.iter().cloned());
        let mut run_cli = cli.clone();
        run_cli.prompt = prompt_with(&cli.prompt, context, &seen);

        match generate_with_retry(config, provider, diff, &run_cli).await {
            Ok((message, usage)) => {
                tokens_in += i64::from(usage.input_tokens);
                tokens_out += i64::from(usage.output_tokens);
                cost += f64::from(usage.total_cost);
                if let Some(model) = usage.model_used {
                    if !models.contains(&model) {
                        models.push(model);
                    }
                }
                let message = message.trim().to_string();
                if !message.is_empty() && !messages.contains(&message) {
                    messages.push(message);
                }
            }
            Err(e) if !messages.is_empty() => {
                eprintln!("Stopped after {} message(s): {}", messages.len(), e);
                break;
            }
            Err(e) => return Err(e),
        }
    }

    if messages.is_empty() {
        return Err("The model returned an empty commit message.".to_string());
    }

    let mut summary = format!("Tokens: {}↑ {}↓, API cost: ${:.4}", tokens_in, tokens_out, cost);
    if !models.is_empty() {
        summary.push_str(&format!(", model: {}", models.join(", ")));
    }
    eprintln!("{}", summary);
    Ok(messages)
}

/// The `--prompt` text for one request: the user's own instructions, the
/// context added in the menu, and the subjects the model should not repeat.
fn prompt_with(base: &Option<String>, context: &[String], avoid: &[String]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(base) = base.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        parts.push(base.to_string());
    }
    for extra in context.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        parts.push(format!("Context from the author: {}", extra));
    }
    let subjects: Vec<String> = avoid.iter().map(|m| format!("\"{}\"", subject(m))).collect();
    if !subjects.is_empty() {
        parts.push(format!(
            "Write a different message from these earlier suggestions: {}.",
            subjects.join("; ")
        ));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// First non-empty line of a message.
fn subject(message: &str) -> &str {
    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

/// One menu line per candidate: the subject, marked when a body follows.
fn menu_label(message: &str) -> String {
    let lines = message.lines().filter(|l| !l.trim().is_empty()).count();
    if lines > 1 {
        format!("{}  (+{} more line{})", subject(message), lines - 1, if lines == 2 { "" } else { "s" })
    } else {
        subject(message).to_string()
    }
}

fn pick(theme: &ColorfulTheme, candidates: &[String]) -> Result<Next, String> {
    let mut items: Vec<String> = candidates.iter().map(|m| menu_label(m)).collect();
    items.push("Regenerate".to_string());
    items.push("Add context and regenerate".to_string());
    items.push("Cancel".to_string());

    let choice = Select::with_theme(theme)
        .with_prompt("Pick a message")
        .items(&items)
        .default(0)
        .interact_opt()
        .map_err(|e| format!("Menu failed: {}", e))?;

    let n = candidates.len();
    Ok(match choice {
        Some(i) if i < n => Next::Use(candidates[i].clone()),
        Some(i) if i == n => Next::Regenerate { context: None },
        Some(i) if i == n + 1 => Next::Regenerate { context: ask_context(theme)? },
        _ => Next::Cancel,
    })
}

fn review(theme: &ColorfulTheme, mut message: String, action: &str) -> Result<Next, String> {
    let items = [action, "Edit in $EDITOR", "Regenerate", "Add context and regenerate", "Cancel"];
    loop {
        eprintln!("\n{}\n", message);
        let choice = Select::with_theme(theme)
            .with_prompt("What next?")
            .items(&items)
            .default(0)
            .interact_opt()
            .map_err(|e| format!("Menu failed: {}", e))?;

        match choice {
            Some(0) => return Ok(Next::Use(message)),
            Some(1) => match edit_in_editor(&message)? {
                Some(edited) => message = edited,
                None => eprintln!("Message unchanged."),
            },
            Some(2) => return Ok(Next::Regenerate { context: None }),
            Some(3) => return Ok(Next::Regenerate { context: ask_context(theme)? }),
            _ => return Ok(Next::Cancel),
        }
    }
}

fn ask_context(theme: &ColorfulTheme) -> Result<Option<String>, String> {
    let text: String = Input::with_theme(theme)
        .with_prompt("Context for the model (what changed and why)")
        .allow_empty(true)
        .interact_text()
        .map_err(|e| format!("Input failed: {}", e))?;
    let text = text.trim().to_string();
    Ok(if text.is_empty() { None } else { Some(text) })
}

/// Opens the message in `$VISUAL` or `$EDITOR`. `None` when the file was not
/// saved or the result is empty.
fn edit_in_editor(message: &str) -> Result<Option<String>, String> {
    let text = format!("{}\n\n{}\n{}", message, SCISSORS, EDITOR_HELP);
    let edited = Editor::new()
        .extension(".txt")
        .edit(&text)
        .map_err(|e| format!("Could not open the editor ({}). Set $EDITOR to your editor.", e))?;
    Ok(edited.and_then(|t| clean_edited(&t)))
}

/// Drops everything from the scissors line down, trailing spaces and blank
/// edges. `None` when nothing is left.
fn clean_edited(text: &str) -> Option<String> {
    let kept: Vec<&str> = text
        .lines()
        .take_while(|line| line.trim_end() != SCISSORS)
        .map(str::trim_end)
        .collect();
    let cleaned = kept.join("\n").trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn prompt_with_joins_base_context_and_avoid_list() {
        assert_eq!(prompt_with(&None, &[], &[]), None);
        assert_eq!(prompt_with(&Some("  ".into()), &[" ".into()], &[]), None);
        assert_eq!(
            prompt_with(&Some("mention the ticket".into()), &["fixes the login race".into()], &[]),
            Some("mention the ticket Context from the author: fixes the login race".into())
        );
        assert_eq!(
            prompt_with(&None, &[], &["feat: add login\n\nbody line".into(), "fix: login form".into()]),
            Some("Write a different message from these earlier suggestions: \"feat: add login\"; \"fix: login form\".".into())
        );
    }

    #[test]
    fn menu_label_shows_subject_and_body_size() {
        assert_eq!(menu_label("fix: typo"), "fix: typo");
        assert_eq!(menu_label("feat: add x\n\n- one"), "feat: add x  (+1 more line)");
        assert_eq!(menu_label("\nfeat: add x\n- one\n- two"), "feat: add x  (+2 more lines)");
    }

    #[test]
    fn clean_edited_cuts_at_scissors_and_keeps_hash_subjects() {
        let text = format!("#42: fix: crash\n\nbody   \n\n{}\n{}", SCISSORS, EDITOR_HELP);
        assert_eq!(clean_edited(&text), Some("#42: fix: crash\n\nbody".into()));
        assert_eq!(clean_edited(&format!("  \n\n{}\nanything", SCISSORS)), None);
        assert_eq!(clean_edited("feat: no scissors\n"), Some("feat: no scissors".into()));
    }

    #[test]
    fn generate_flag_parses_count_and_rejects_conflicts() {
        let parse = |args: &[&str]| Cli::try_parse_from(std::iter::once("aicommit").chain(args.iter().copied()));
        assert_eq!(parse(&[]).unwrap().generate, None);
        assert_eq!(parse(&["--generate"]).unwrap().generate, Some(1));
        assert_eq!(parse(&["-g", "3"]).unwrap().generate, Some(3));
        assert_eq!(parse(&["--generate=5", "--add"]).unwrap().generate, Some(5));
        assert_eq!(parse(&["-g", "--add"]).unwrap().generate, Some(1));
        assert!(parse(&["--generate", "0"]).is_err());
        assert!(parse(&["--generate", "6"]).is_err());
        assert!(parse(&["--generate", "--dry-run"]).is_err());
        assert!(parse(&["-g", "--watch"]).is_err());
    }
}
