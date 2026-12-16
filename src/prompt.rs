//! Prompt building and response post-processing shared by every provider.
//!
//! All providers send the same prompt and clean the reply the same way, so a
//! message option (gitmoji, locale, template, ...) works the same everywhere.

use std::process::Command;

use crate::gitmoji::{emoji_for_code, emoji_for_type, starts_with_gitmoji, GITMOJIS};
use crate::types::Cli;

/// Subject length asked for when no --max-length is given.
pub const DEFAULT_SUBJECT_LENGTH: usize = 72;

/// Smallest token budget for reasoning models: they spend tokens on thinking
/// before they write the answer.
pub const REASONING_MIN_TOKENS: i32 = 4096;

const TYPES: &str = "feat, fix, docs, style, refactor, perf, test, build, ci, chore, revert";

/// Message options resolved from CLI flags, environment and config.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromptOptions {
    pub gitmoji: bool,
    pub why: bool,
    pub extra: Option<String>,
    pub locale: Option<String>,
    pub per_file: bool,
    pub one_line: bool,
    pub max_length: Option<usize>,
    pub template: Option<String>,
    /// Rules from the project's commitlint config.
    pub commitlint: Option<crate::commitlint::Rules>,
}

fn non_empty(value: &Option<String>) -> Option<String> {
    value.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl PromptOptions {
    pub fn from_cli(cli: &Cli) -> Self {
        Self {
            gitmoji: cli.gitmoji,
            why: cli.why,
            extra: non_empty(&cli.prompt),
            locale: non_empty(&cli.locale),
            per_file: cli.per_file,
            one_line: cli.one_line,
            max_length: cli.max_length.filter(|n| *n > 0),
            template: cli.template.clone().filter(|t| !t.trim().is_empty()),
            commitlint: crate::commitlint::rules().cloned(),
        }
    }

    /// The longest first line: --max-length, capped by commitlint's header-max-length.
    pub fn header_limit(&self) -> Option<usize> {
        let lint = self.commitlint.as_ref().and_then(|r| r.header_max);
        match (self.max_length, lint) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

/// English name of a locale code ("ru" -> "Russian"); unknown codes are used as given.
pub fn language_name(locale: &str) -> String {
    let code = locale.trim().to_ascii_lowercase().replace('_', "-");
    let name = match code.as_str() {
        _ if is_traditional_chinese(&code) => "Traditional Chinese",
        _ => match code.split('-').next().unwrap_or("") {
            "en" => "English",
            "ru" => "Russian",
            "uk" => "Ukrainian",
            "zh" => "Simplified Chinese",
            "es" => "Spanish",
            "de" => "German",
            "fr" => "French",
            "pt" => "Portuguese",
            "it" => "Italian",
            "ja" => "Japanese",
            "ko" => "Korean",
            "tr" => "Turkish",
            "pl" => "Polish",
            "nl" => "Dutch",
            "cs" => "Czech",
            "sv" => "Swedish",
            "ar" => "Arabic",
            "he" => "Hebrew",
            "hi" => "Hindi",
            "id" => "Indonesian",
            "vi" => "Vietnamese",
            "th" => "Thai",
            _ => return locale.trim().to_string(),
        },
    };
    name.to_string()
}

/// zh-TW, zh-HK, zh-MO and any zh-Hant tag mean Traditional Chinese; zh-Hans stays Simplified.
fn is_traditional_chinese(code: &str) -> bool {
    let parts: Vec<&str> = code.split('-').collect();
    if parts.first() != Some(&"zh") || parts.contains(&"hans") {
        return false;
    }
    parts.contains(&"hant") || parts.iter().any(|p| matches!(*p, "tw" | "hk" | "mo"))
}

fn is_english(locale: &str) -> bool {
    language_name(locale) == "English"
}

/// The prompt every provider sends.
pub fn build_prompt(diff: &str, opts: &PromptOptions) -> String {
    let limit = opts.header_limit().unwrap_or(DEFAULT_SUBJECT_LENGTH);
    let lint = opts.commitlint.as_ref();
    let lint_types = lint.and_then(|r| r.types.as_ref()).map(|t| t.join(", "));
    let types = lint_types.as_deref().unwrap_or(TYPES);
    let mut p = String::new();
    p.push_str("Write a git commit message for the diff below.\n");
    p.push_str("Reply with the commit message ONLY: no introduction, no explanation, no quotes, no markdown or ``` fences.\n\n");
    p.push_str("Rules:\n");
    if opts.gitmoji {
        p.push_str(&format!(
            "- Format: <gitmoji> <type>: <description>, where type is one of {}.\n",
            types
        ));
        p.push_str("- Start with exactly one gitmoji (the emoji itself, not its :code:) that best fits the change, chosen from this list:\n");
        for (emoji, _, description) in GITMOJIS {
            p.push_str(&format!("  {} {}\n", emoji, description));
        }
    } else {
        p.push_str(&format!(
            "- Follow Conventional Commits: <type>: <description>, where type is one of {}.\n",
            types
        ));
    }
    p.push_str(&format!(
        "- Subject line: imperative mood, at most {} characters, no trailing period.\n",
        limit
    ));
    if let Some(rules) = lint {
        push_commitlint_rules(&mut p, rules, opts.per_file && !opts.one_line);
    }
    if opts.why {
        p.push_str("- Say WHY the change was made (the problem it solves or its motivation), not a list of what changed.\n");
    }
    if opts.one_line {
        p.push_str("- Write a single line. No body, no line breaks.\n");
    } else if opts.per_file {
        p.push_str("- After the subject line add one blank line and a body with one bullet per changed file or group of related files: \"- <path>: <what changed>\". Merge small related changes into one bullet.\n");
    } else {
        p.push_str("- Write only the subject line.\n");
    }
    if let Some(locale) = &opts.locale {
        if !is_english(locale) {
            p.push_str(&format!(
                "- Write the description in {}. Keep the type, file paths and code identifiers as they are.\n",
                language_name(locale)
            ));
        }
    }
    if let Some(extra) = &opts.extra {
        p.push_str(&format!("- Additional instructions from the user: {}\n", extra));
    }
    p.push_str("\nExamples:\n");
    if opts.gitmoji {
        p.push_str("✨ feat: add user authentication\n🐛 fix: correct rounding in payment totals\n📝 docs: update installation instructions\n");
    } else {
        p.push_str("feat: add user authentication\nfix: correct rounding in payment totals\ndocs: update installation instructions\nrefactor: simplify database query logic\n");
    }
    p.push_str("\nGit diff:\n```diff\n");
    p.push_str(diff);
    if !diff.ends_with('\n') {
        p.push('\n');
    }
    p.push_str("```\n\nCommit message:");
    p
}

/// The commitlint rules that the generic rules above do not already cover.
fn push_commitlint_rules(p: &mut String, rules: &crate::commitlint::Rules, has_body: bool) {
    p.push_str(&format!(
        "- The project checks commit messages with commitlint ({}); the message must pass these rules:\n",
        rules.source
    ));
    match (&rules.scopes, rules.scope_required) {
        (_, Some(false)) => p.push_str("  - Do not use a scope: write <type>: <description>.\n"),
        (Some(scopes), required) => p.push_str(&format!(
            "  - Scope{}: <type>(<scope>): <description>, where scope is one of {}.\n",
            if required == Some(true) { " (required)" } else { " (optional)" },
            scopes.join(", ")
        )),
        (None, Some(true)) => p.push_str("  - A scope is required: <type>(<scope>): <description>.\n"),
        (None, None) => {}
    }
    if let Some(max) = rules.subject_max {
        p.push_str(&format!("  - The description after \"<type>: \" is at most {} characters.\n", max));
    }
    if let Some(case) = &rules.subject_case {
        p.push_str(&format!("  - The description {}.\n", case));
    }
    if let Some(case) = &rules.header_case {
        p.push_str(&format!("  - The whole subject line {}.\n", case));
    }
    if let Some(stop) = rules.subject_full_stop.as_deref().filter(|s| *s != ".") {
        p.push_str(&format!("  - Do not end the subject line with \"{}\".\n", stop));
    }
    if has_body {
        if let Some(max) = rules.body_max_line {
            p.push_str(&format!("  - Body lines are at most {} characters.\n", max));
        }
    }
}

/// True for models that reason before answering (OpenAI o-series and GPT-5,
/// DeepSeek R1, QwQ, "thinking" models). They reject or ignore temperature and
/// need a larger token budget.
pub fn is_reasoning_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let name = name.split(':').next().unwrap_or(name);
    let mut chars = name.chars();
    let o_series = chars.next() == Some('o')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
        && matches!(chars.next(), None | Some('-') | Some('.'));
    let gpt5 = name.starts_with("gpt-5") && !name.contains("chat");
    o_series
        || gpt5
        || name.contains("-r1")
        || name.starts_with("r1")
        || name.contains("reasoner")
        || name.starts_with("qwq")
        || name.contains("thinking")
}

/// Token budget for a model: reasoning models get at least REASONING_MIN_TOKENS.
pub fn token_budget(model: &str, max_tokens: i32) -> i32 {
    if is_reasoning_model(model) {
        max_tokens.max(REASONING_MIN_TOKENS)
    } else {
        max_tokens
    }
}

/// Body of a chat completions request. Reasoning models get no temperature;
/// on OpenAI-compatible APIs they get max_completion_tokens instead of max_tokens.
pub fn chat_request_body(
    model: &str,
    prompt: &str,
    max_tokens: i32,
    temperature: f32,
    openai_style: bool,
) -> serde_json::Value {
    let messages = serde_json::json!([{ "role": "user", "content": prompt }]);
    if is_reasoning_model(model) {
        let budget = token_budget(model, max_tokens);
        if openai_style {
            serde_json::json!({ "model": model, "messages": messages, "max_completion_tokens": budget })
        } else {
            serde_json::json!({ "model": model, "messages": messages, "max_tokens": budget })
        }
    } else {
        serde_json::json!({
            "model": model,
            "messages": messages,
            "max_tokens": max_tokens,
            "temperature": temperature,
        })
    }
}

/// Splits <think>...</think> (or <thinking>) blocks from a reply.
/// Returns the text without them and the reasoning, if any.
pub fn split_reasoning(raw: &str) -> (String, Option<String>) {
    let mut text = raw.to_string();
    let mut reasoning = Vec::new();
    for tag in ["think", "thinking"] {
        let open = format!("<{}>", tag);
        let close = format!("</{}>", tag);
        loop {
            match (text.find(&open), text.find(&close)) {
                (Some(start), Some(end)) if end > start => {
                    reasoning.push(text[start + open.len()..end].trim().to_string());
                    text.replace_range(start..end + close.len(), "");
                }
                // A reply that starts inside the block: only the closing tag is there.
                (None, Some(end)) => {
                    reasoning.push(text[..end].trim().to_string());
                    text.replace_range(..end + close.len(), "");
                }
                // An unclosed block: the model never reached the answer.
                (Some(start), None) => {
                    reasoning.push(text[start + open.len()..].trim().to_string());
                    text.truncate(start);
                    break;
                }
                _ => break,
            }
        }
    }
    let reasoning = reasoning.into_iter().filter(|r| !r.is_empty()).collect::<Vec<_>>();
    let reasoning = if reasoning.is_empty() { None } else { Some(reasoning.join("\n\n")) };
    (text, reasoning)
}

fn strip_label(line: &str) -> &str {
    let lower = line.to_ascii_lowercase();
    for label in ["commit message:", "commit msg:", "message:", "commit:"] {
        if lower.starts_with(label) {
            return line[label.len()..].trim_start();
        }
    }
    line
}

fn strip_quotes(text: &str) -> &str {
    for (open, close) in [('"', '"'), ('\'', '\''), ('`', '`'), ('“', '”')] {
        if text.len() >= 2 && text.starts_with(open) && text.ends_with(close) {
            let inner = &text[open.len_utf8()..text.len() - close.len_utf8()];
            if !inner.contains(open) && !inner.contains(close) {
                return inner.trim();
            }
        }
    }
    text
}

/// Removes reasoning, code fences, labels and quotes; trims the subject line.
pub fn clean_message(raw: &str) -> String {
    let (text, _) = split_reasoning(raw);
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .collect();
    let joined = lines.join("\n");
    let mut body_lines: Vec<String> = Vec::new();
    let mut subject: Option<String> = None;
    for line in joined.trim().lines() {
        if subject.is_none() {
            let s = strip_quotes(strip_label(line.trim()));
            let s = s
                .trim_start_matches(['\\', '/', '-', ' ', '*'])
                .trim_end_matches(['\\', '/', '-', ' ', '.'])
                .trim();
            if !s.is_empty() {
                subject = Some(s.to_string());
            }
        } else {
            body_lines.push(line.trim_end().to_string());
        }
    }
    let subject = match subject {
        Some(s) => s,
        None => return String::new(),
    };
    while body_lines.first().is_some_and(|l| l.trim().is_empty()) {
        body_lines.remove(0);
    }
    while body_lines.last().is_some_and(|l| l.trim().is_empty()) {
        body_lines.pop();
    }
    if body_lines.is_empty() {
        subject
    } else {
        format!("{}\n\n{}", subject, body_lines.join("\n"))
    }
}

/// Issue id from a branch name: a Jira-style key ("ABC-123") or the first
/// number-only part ("feature/123-login" -> "123").
pub fn issue_id_from_branch(branch: &str) -> Option<String> {
    let parts: Vec<&str> = branch.split(['/', '_', '-']).collect();
    for pair in parts.windows(2) {
        let (key, num) = (pair[0], pair[1]);
        if key.len() >= 2
            && key.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
        {
            return Some(format!("{}-{}", key, num));
        }
    }
    parts
        .iter()
        .map(|p| p.trim_start_matches('#'))
        .find(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        .map(|p| p.to_string())
}

/// Current branch: GITHUB_HEAD_REF in pull request workflows, else git.
pub fn current_branch() -> Option<String> {
    if let Ok(head) = std::env::var("GITHUB_HEAD_REF") {
        if !head.trim().is_empty() {
            return Some(head.trim().to_string());
        }
    }
    let out = Command::new("git").args(["rev-parse", "--abbrev-ref", "HEAD"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if branch.is_empty() || branch == "HEAD" { None } else { Some(branch) }
}

fn split_subject(message: &str) -> (String, Option<String>) {
    match message.split_once('\n') {
        Some((subject, rest)) => (subject.to_string(), Some(rest.to_string())),
        None => (message.to_string(), None),
    }
}

fn join_subject(subject: &str, rest: Option<String>) -> String {
    match rest {
        Some(rest) => format!("{}\n{}", subject, rest),
        None => subject.to_string(),
    }
}

/// Adds or normalizes the gitmoji on the subject line.
fn apply_gitmoji(subject: &str) -> String {
    let trimmed = subject.trim_start();
    // ":sparkles: feat: x" -> "✨ feat: x"
    if let Some(after) = trimmed.strip_prefix(':') {
        if let Some(end) = after.find(':') {
            let code = &trimmed[..end + 2];
            if let Some(emoji) = emoji_for_code(code) {
                return format!("{} {}", emoji, after[end + 1..].trim_start());
            }
        }
    }
    if starts_with_gitmoji(trimmed) {
        return trimmed.to_string();
    }
    // "feat(scope)!: x" -> "✨ feat(scope)!: x"
    let commit_type: String = trimmed.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let after_type = &trimmed[commit_type.len()..];
    let has_colon = after_type.starts_with(':') || after_type.starts_with('(') || after_type.starts_with("!:");
    match emoji_for_type(&commit_type.to_ascii_lowercase()) {
        Some(emoji) if has_colon && after_type.contains(':') => format!("{} {}", emoji, trimmed),
        _ => trimmed.to_string(),
    }
}

/// Cuts the subject to max characters at a word boundary.
pub fn truncate_subject(subject: &str, max: usize) -> String {
    if subject.chars().count() <= max {
        return subject.to_string();
    }
    let cut: String = subject.chars().take(max).collect();
    let next_is_space = !subject.chars().nth(max).is_some_and(|c| !c.is_whitespace());
    let base = if next_is_space {
        cut.as_str()
    } else {
        match cut.rfind(' ') {
            Some(pos) if pos > max / 2 => &cut[..pos],
            _ => cut.as_str(),
        }
    };
    base.trim_end_matches([' ', ',', ';', ':', '.', '-']).to_string()
}

/// Applies gitmoji, --one-line, --template and --max-length to a cleaned message.
pub fn finalize(message: &str, opts: &PromptOptions, branch: Option<&str>) -> String {
    let (mut subject, mut rest) = split_subject(message);
    if opts.gitmoji {
        subject = apply_gitmoji(&subject);
    }
    if opts.one_line {
        rest = None;
    }
    let mut message = join_subject(&subject, rest);
    if let Some(template) = &opts.template {
        let needs_issue = template.contains("$issue_id");
        let needs_branch = template.contains("$branch");
        let issue = branch.and_then(issue_id_from_branch);
        if (!needs_issue || issue.is_some()) && (!needs_branch || branch.is_some()) {
            let mut out = template
                .replace("$issue_id", issue.as_deref().unwrap_or(""))
                .replace("$branch", branch.unwrap_or(""));
            out = if out.contains("$msg") {
                out.replace("$msg", &message)
            } else {
                format!("{}{}", out, message)
            };
            message = out;
        }
    }
    if opts.one_line {
        // A template can add lines of its own; --one-line holds for the final text.
        message = message.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    }
    if let Some(max) = opts.header_limit() {
        let (subject, rest) = split_subject(&message);
        message = join_subject(&truncate_subject(&subject, max), rest);
    }
    message
}

/// Turns a raw model reply into the final commit message.
pub fn finish(raw: &str, opts: &PromptOptions, verbose: bool) -> Result<String, String> {
    let (text, reasoning) = split_reasoning(raw);
    if verbose {
        if let Some(reasoning) = reasoning {
            println!("\n=== Model reasoning ===\n{}", reasoning);
        }
    }
    let message = clean_message(&text);
    if message.chars().count() < 3 {
        return Err("Generated commit message is too short or empty".to_string());
    }
    let wants_branch = opts
        .template
        .as_deref()
        .is_some_and(|t| t.contains("$issue_id") || t.contains("$branch"));
    let branch = if wants_branch { current_branch() } else { None };
    if verbose && wants_branch && branch.is_none() {
        println!("Template needs the branch name, but it was not found; the template is skipped.");
    }
    let message = finalize(&message, opts, branch.as_deref());
    if message.trim().chars().count() < 3 {
        return Err("The commit message is empty after --template and --max-length were applied".to_string());
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> PromptOptions {
        PromptOptions::default()
    }

    #[test]
    fn chinese_script_subtags() {
        assert_eq!(language_name("zh-Hant-TW"), "Traditional Chinese");
        assert_eq!(language_name("zh_HK"), "Traditional Chinese");
        assert_eq!(language_name("zh-Hans-CN"), "Simplified Chinese");
        assert_eq!(language_name("zh"), "Simplified Chinese");
    }

    #[test]
    fn branch_template_skipped_without_branch() {
        let o = PromptOptions { template: Some("[$branch] $msg".into()), ..opts() };
        assert_eq!(finalize("feat: add x", &o, None), "feat: add x");
        assert_eq!(finalize("feat: add x", &o, Some("dev")), "[dev] feat: add x");
        let plain = PromptOptions { template: Some("[WIP] ".into()), ..opts() };
        assert_eq!(finalize("feat: add x", &plain, None), "[WIP] feat: add x");
    }

    #[test]
    fn one_line_holds_after_template() {
        let o = PromptOptions { one_line: true, template: Some("$msg\n\nRefs: docs".into()), ..opts() };
        assert_eq!(finalize("feat: add x\n\nbody", &o, None), "feat: add x Refs: docs");
    }

    #[test]
    fn empty_final_message_is_an_error() {
        let o = PromptOptions { template: Some(": $msg".into()), max_length: Some(1), ..opts() };
        assert!(finish("feat: add x", &o, false).is_err());
    }

    #[test]
    fn blank_reasoning_falls_back_to_reasoning_content() {
        let m: crate::types::OpenRouterMessage = serde_json::from_str(
            r#"{"role":"assistant","content":null,"reasoning":"  ","reasoning_content":"step 1"}"#,
        )
        .unwrap();
        assert_eq!(m.reasoning_text(), Some("step 1"));
    }

    #[test]
    fn prompt_defaults_to_conventional_one_subject() {
        let p = build_prompt("diff --git a/x b/x", &opts());
        assert!(p.contains("Conventional Commits"));
        assert!(p.contains("at most 72 characters"));
        assert!(p.contains("Write only the subject line."));
        assert!(p.contains("diff --git a/x b/x\n```"));
        assert!(!p.contains("gitmoji"));
    }

    #[test]
    fn prompt_options_change_the_rules() {
        let o = PromptOptions {
            gitmoji: true,
            why: true,
            extra: Some("mention the ticket".into()),
            locale: Some("ru".into()),
            per_file: true,
            max_length: Some(50),
            ..opts()
        };
        let p = build_prompt("d", &o);
        assert!(p.contains("✨ Introduce new features."));
        assert!(p.contains("WHY"));
        assert!(p.contains("mention the ticket"));
        assert!(p.contains("in Russian"));
        assert!(p.contains("one bullet per changed file"));
        assert!(p.contains("at most 50 characters"));
        let english = build_prompt("d", &PromptOptions { locale: Some("en-US".into()), ..opts() });
        assert!(!english.contains("Write the description in"));
    }

    #[test]
    fn one_line_wins_over_per_file() {
        let p = build_prompt("d", &PromptOptions { one_line: true, per_file: true, ..opts() });
        assert!(p.contains("single line"));
        assert!(!p.contains("one bullet per changed file"));
    }

    #[test]
    fn detects_reasoning_models() {
        for m in ["o1", "o1-mini", "openai/o3-mini", "o4-mini", "gpt-5", "openai/gpt-5-mini",
                  "deepseek/deepseek-r1:free", "deepseek-r1:7b", "deepseek-reasoner", "qwen/qwq-32b",
                  "moonshotai/kimi-vl-a3b-thinking:free"] {
            assert!(is_reasoning_model(m), "{} should be a reasoning model", m);
        }
        for m in ["gpt-4o", "gpt-4o-mini", "openai/gpt-5-chat", "mistralai/mistral-tiny", "llama3", "omni-x"] {
            assert!(!is_reasoning_model(m), "{} should not be a reasoning model", m);
        }
    }

    #[test]
    fn reasoning_request_has_no_temperature() {
        let b = chat_request_body("o3-mini", "p", 200, 0.2, true);
        assert!(b.get("temperature").is_none());
        assert_eq!(b["max_completion_tokens"], REASONING_MIN_TOKENS);
        let b = chat_request_body("deepseek/deepseek-r1", "p", 200, 0.2, false);
        assert_eq!(b["max_tokens"], REASONING_MIN_TOKENS);
        let b = chat_request_body("gpt-4o", "p", 200, 0.2, true);
        assert_eq!(b["max_tokens"], 200);
        assert!(b.get("temperature").is_some());
    }

    #[test]
    fn strips_think_blocks() {
        let (text, r) = split_reasoning("<think>plan it</think>\nfeat: add x");
        assert_eq!(text.trim(), "feat: add x");
        assert_eq!(r.as_deref(), Some("plan it"));
        let (text, r) = split_reasoning("reasoning only</think>fix: y");
        assert_eq!(text, "fix: y");
        assert!(r.is_some());
        assert_eq!(clean_message("<think>\nhmm\n</think>\n\nfix: correct totals."), "fix: correct totals");
    }

    #[test]
    fn cleans_fences_labels_and_quotes() {
        assert_eq!(clean_message("```\nfeat: add login\n```"), "feat: add login");
        assert_eq!(clean_message("Commit message: \"fix: handle nulls\""), "fix: handle nulls");
        assert_eq!(clean_message("- docs: update readme."), "docs: update readme");
        assert_eq!(
            clean_message("feat: add x\n\n\n- a.rs: new\n- b.rs: tests\n\n"),
            "feat: add x\n\n- a.rs: new\n- b.rs: tests"
        );
        assert_eq!(clean_message("  \n``` \n"), "");
    }

    #[test]
    fn issue_id_from_branch_names() {
        assert_eq!(issue_id_from_branch("feature/123-login").as_deref(), Some("123"));
        assert_eq!(issue_id_from_branch("fix-45").as_deref(), Some("45"));
        assert_eq!(issue_id_from_branch("ABC-77-new-ui").as_deref(), Some("ABC-77"));
        assert_eq!(issue_id_from_branch("feat/PROJ-9_thing").as_deref(), Some("PROJ-9"));
        assert_eq!(issue_id_from_branch("master"), None);
    }

    #[test]
    fn template_and_max_length() {
        let o = PromptOptions { template: Some("#$issue_id: $msg".into()), ..opts() };
        assert_eq!(finalize("fix: a bug", &o, Some("feature/42-x")), "#42: fix: a bug");
        // No issue id in the branch: the template is skipped.
        assert_eq!(finalize("fix: a bug", &o, Some("master")), "fix: a bug");
        let o = PromptOptions { template: Some("[$branch] ".into()), ..opts() };
        assert_eq!(finalize("fix: a", &o, Some("dev")), "[dev] fix: a");
        let o = PromptOptions { max_length: Some(20), ..opts() };
        assert_eq!(finalize("feat: add a very long subject line here", &o, None), "feat: add a very");
        assert_eq!(finalize("feat: short\n\nbody", &o, None), "feat: short\n\nbody");
    }

    #[test]
    fn one_line_drops_the_body() {
        let o = PromptOptions { one_line: true, ..opts() };
        assert_eq!(finalize("feat: x\n\n- a: b", &o, None), "feat: x");
    }

    #[test]
    fn gitmoji_is_added_or_normalized() {
        let o = PromptOptions { gitmoji: true, ..opts() };
        assert_eq!(finalize("feat: add login", &o, None), "✨ feat: add login");
        assert_eq!(finalize("fix(api)!: drop v1", &o, None), "🐛 fix(api)!: drop v1");
        assert_eq!(finalize(":memo: docs: readme", &o, None), "📝 docs: readme");
        assert_eq!(finalize("🔥 chore: remove dead code", &o, None), "🔥 chore: remove dead code");
        assert_eq!(finalize("update things", &o, None), "update things");
    }

    #[test]
    fn locale_names() {
        assert_eq!(language_name("ru"), "Russian");
        assert_eq!(language_name("zh_TW"), "Traditional Chinese");
        assert_eq!(language_name("pt-BR"), "Portuguese");
        assert_eq!(language_name("Esperanto"), "Esperanto");
    }

    #[test]
    fn finish_rejects_empty_replies() {
        assert!(finish("<think>only thinking</think>", &opts(), false).is_err());
        assert_eq!(finish("feat: ok", &opts(), false).unwrap(), "feat: ok");
    }

    #[test]
    fn commitlint_rules_shape_the_prompt_and_cap_the_subject() {
        let rules = crate::commitlint::parse(
            "rules:\n  type-enum: [2, always, [feat, deps]]\n  scope-enum: [2, always, [api, ui]]\n  scope-empty: [2, never]\n  subject-case: [2, always, lower-case]\n  header-max-length: [2, always, 30]\n",
            ".commitlintrc.yml",
        );
        let o = PromptOptions { commitlint: Some(rules), max_length: Some(50), ..opts() };
        let p = build_prompt("d", &o);
        assert!(p.contains("where type is one of feat, deps."));
        assert!(p.contains("at most 30 characters"));
        assert!(p.contains("commitlint (.commitlintrc.yml)"));
        assert!(p.contains("Scope (required): <type>(<scope>): <description>, where scope is one of api, ui."));
        assert!(p.contains("The description must be lower-case."));
        let message = finalize("feat(api): add a much longer subject than allowed", &o, None);
        assert_eq!(message, "feat(api): add a much longer");
    }
}
