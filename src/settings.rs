//! Settings that come from several places.
//!
//! Precedence: CLI flag > environment variable > project .env > ~/.aicommit.json.
//! Only AICOMMIT_* keys are read from the project's .env file, and they are not
//! exported to child processes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::http::NetSettings;
use crate::types::{Cli, Config};

/// "message" section of ~/.aicommit.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gitmoji: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub why: bool,
    /// Extra instructions added to every prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub per_file: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub one_line: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

impl MessageSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// "network" section of ~/.aicommit.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
}

impl NetworkSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Parses a .env file and keeps only AICOMMIT_* keys.
pub fn parse_dotenv(content: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if !key.starts_with("AICOMMIT_") {
            continue;
        }
        let value = value.trim();
        let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'');
        let value = match quote.and_then(|q| value[1..].find(q)) {
            // Quoted: the value ends at the closing quote; a comment may follow it.
            Some(end) => value[1..1 + end].to_string(),
            // Unquoted: drop an inline comment.
            None => match value.find(" #") {
                Some(pos) => value[..pos].trim_end().to_string(),
                None => value.to_string(),
            },
        };
        out.insert(key.to_string(), value);
    }
    out
}

pub(crate) fn project_root() -> Option<PathBuf> {
    let out = Command::new("git").args(["rev-parse", "--show-toplevel"]).output().ok()?;
    if out.status.success() {
        let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !root.is_empty() {
            return Some(PathBuf::from(root));
        }
    }
    std::env::current_dir().ok()
}

fn load_dotenv(root: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(root.join(".env"))
        .map(|c| parse_dotenv(&c))
        .unwrap_or_default()
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" | "" => Some(false),
        _ => None,
    }
}

fn fill<T>(slot: &mut Option<T>, value: Option<T>) {
    if slot.is_none() {
        *slot = value;
    }
}

/// Fills the CLI options the user did not pass from the environment, the
/// project .env and the config file, then stores the network settings.
pub fn resolve(cli: &mut Cli) -> Result<(), String> {
    let dotenv = project_root().map(|r| load_dotenv(&r)).unwrap_or_default();
    let config = match Config::load() {
        Ok(config) => Some(config),
        // GitHub Action mode does not load the config again, so a broken file stops it here
        // instead of silently dropping its network settings.
        Err(e) if cli.github_action => return Err(e),
        // Other modes load the config again later and report the error there.
        Err(_) => None,
    };
    apply(cli, &|key: &str| std::env::var(key).ok(), &dotenv, config.as_ref());
    crate::http::init(NetSettings { proxy: cli.proxy.clone(), timeout_secs: cli.timeout });
    Ok(())
}

/// The merge itself, separate from the process environment for tests.
pub fn apply(
    cli: &mut Cli,
    env: &dyn Fn(&str) -> Option<String>,
    dotenv: &HashMap<String, String>,
    config: Option<&Config>,
) {
    let get = |key: &str| -> Option<String> {
        env(key)
            .filter(|v| !v.trim().is_empty())
            .or_else(|| dotenv.get(key).cloned().filter(|v| !v.trim().is_empty()))
    };
    let msg = config.map(|c| c.message.clone()).unwrap_or_default();
    let net = config.map(|c| c.network.clone()).unwrap_or_default();

    fill(&mut cli.model, get("AICOMMIT_MODEL"));
    // A key or a proxy from a checked-out repository could swap the account or reroute the diff,
    // so these two come only from the command line, the environment and the config file.
    let env_only = |key: &str| env(key).filter(|v| !v.trim().is_empty());
    fill(&mut cli.api_key, env_only("AICOMMIT_API_KEY"));
    fill(&mut cli.provider, get("AICOMMIT_PROVIDER"));
    fill(&mut cli.proxy, env_only("AICOMMIT_PROXY").or(net.proxy));
    fill(&mut cli.timeout, get("AICOMMIT_TIMEOUT").and_then(|v| v.trim().parse().ok()).or(net.timeout_secs));
    fill(&mut cli.locale, get("AICOMMIT_LOCALE").or(msg.locale));
    fill(&mut cli.prompt, get("AICOMMIT_PROMPT").or(msg.prompt));
    fill(&mut cli.template, get("AICOMMIT_TEMPLATE").or(msg.template));
    fill(&mut cli.max_length, get("AICOMMIT_MAX_LENGTH").and_then(|v| v.trim().parse().ok()).or(msg.max_length));

    let flag = |key: &str, from_config: bool| get(key).and_then(|v| parse_bool(&v)).unwrap_or(from_config);
    cli.gitmoji = cli.gitmoji || flag("AICOMMIT_GITMOJI", msg.gitmoji);
    cli.why = cli.why || flag("AICOMMIT_WHY", msg.why);
    cli.per_file = cli.per_file || flag("AICOMMIT_PER_FILE", msg.per_file);
    cli.one_line = cli.one_line || flag("AICOMMIT_ONE_LINE", msg.one_line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn dotenv_quoted_value_with_comment() {
        let env = parse_dotenv("AICOMMIT_MODEL=\"gpt-4o\" # main model\nAICOMMIT_PROMPT='a # b'\n");
        assert_eq!(env.get("AICOMMIT_MODEL").map(String::as_str), Some("gpt-4o"));
        assert_eq!(env.get("AICOMMIT_PROMPT").map(String::as_str), Some("a # b"));
    }

    #[test]
    fn dotenv_cannot_set_key_or_proxy() {
        let mut c = cli(&[]);
        let dotenv: HashMap<String, String> = [
            ("AICOMMIT_API_KEY", "repo-key"),
            ("AICOMMIT_PROXY", "http://127.0.0.1:8080"),
            ("AICOMMIT_MODEL", "m"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        apply(&mut c, &|_| None, &dotenv, None);
        assert_eq!(c.api_key, None);
        assert_eq!(c.proxy, None);
        assert_eq!(c.model.as_deref(), Some("m"));
        let mut from_env = cli(&[]);
        apply(&mut from_env, &|k| (k == "AICOMMIT_PROXY").then(|| "http://proxy:1".to_string()), &dotenv, None);
        assert_eq!(from_env.proxy.as_deref(), Some("http://proxy:1"));
    }

    fn cli(args: &[&str]) -> Cli {
        let mut all = vec!["aicommit"];
        all.extend_from_slice(args);
        Cli::parse_from(all)
    }

    fn config_with(message: MessageSettings, network: NetworkSettings) -> Config {
        let mut c = Config::new();
        c.message = message;
        c.network = network;
        c
    }

    #[test]
    fn dotenv_keeps_only_aicommit_keys() {
        let env = parse_dotenv(
            "# comment\nexport AICOMMIT_MODEL=\"gpt-4o\"\nAICOMMIT_LOCALE=ru # inline\nOPENAI_API_KEY=secret\nAICOMMIT_PROMPT='keep it short'\nbroken line\n",
        );
        assert_eq!(env.get("AICOMMIT_MODEL").map(String::as_str), Some("gpt-4o"));
        assert_eq!(env.get("AICOMMIT_LOCALE").map(String::as_str), Some("ru"));
        assert_eq!(env.get("AICOMMIT_PROMPT").map(String::as_str), Some("keep it short"));
        assert!(!env.contains_key("OPENAI_API_KEY"));
        assert_eq!(env.len(), 3);
    }

    #[test]
    fn cli_beats_env_beats_dotenv_beats_config() {
        let config = config_with(
            MessageSettings { locale: Some("de".into()), gitmoji: true, max_length: Some(60), ..Default::default() },
            NetworkSettings { proxy: Some("http://config:1".into()), timeout_secs: Some(9) },
        );
        let mut dotenv = HashMap::new();
        dotenv.insert("AICOMMIT_LOCALE".to_string(), "fr".to_string());
        dotenv.insert("AICOMMIT_MODEL".to_string(), "from-dotenv".to_string());
        let env = |k: &str| match k {
            "AICOMMIT_MODEL" => Some("from-env".to_string()),
            "AICOMMIT_GITMOJI" => Some("false".to_string()),
            _ => None,
        };

        let mut c = cli(&["--model", "from-cli"]);
        apply(&mut c, &env, &dotenv, Some(&config));
        assert_eq!(c.model.as_deref(), Some("from-cli"));
        assert_eq!(c.locale.as_deref(), Some("fr"));
        assert_eq!(c.max_length, Some(60));
        assert_eq!(c.proxy.as_deref(), Some("http://config:1"));
        assert_eq!(c.timeout, Some(9));
        // AICOMMIT_GITMOJI=false turns off the config's gitmoji.
        assert!(!c.gitmoji);

        let mut c = cli(&["--gitmoji"]);
        apply(&mut c, &env, &dotenv, Some(&config));
        assert_eq!(c.model.as_deref(), Some("from-env"));
        assert!(c.gitmoji);

        let mut c = cli(&[]);
        apply(&mut c, &|_| None, &HashMap::new(), Some(&config));
        assert!(c.gitmoji);
        assert_eq!(c.locale.as_deref(), Some("de"));
        assert_eq!(c.model, None);
    }

    #[test]
    fn empty_config_sections_are_not_written() {
        let json = serde_json::to_string(&Config::new()).unwrap();
        assert!(!json.contains("message"));
        assert!(!json.contains("network"));
        let parsed: Config = serde_json::from_str(r#"{"providers":[],"active_provider":"","message":{"locale":"ru"}}"#).unwrap();
        assert_eq!(parsed.message.locale.as_deref(), Some("ru"));
        assert!(parsed.network.is_default());
    }
}
