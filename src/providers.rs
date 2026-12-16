// AI provider functions

use crate::types::*;
use dialoguer::{Input, Select};
use uuid::Uuid;

// From: 018_function_setup_openrouter_provider.rs
pub async fn setup_openrouter_provider() -> Result<OpenRouterConfig, String> {
    let api_key: String = Input::new()
        .with_prompt("Enter OpenRouter API key")
        .interact_text()
        .map_err(|e| format!("Failed to get API key: {}", e))?;

    let model: String = Input::new()
        .with_prompt("Enter model name")
        .default("mistralai/mistral-tiny".into())
        .interact_text()
        .map_err(|e| format!("Failed to get model: {}", e))?;

    let max_tokens: String = Input::new()
        .with_prompt("Enter max tokens")
        .default("200".into())
        .interact_text()
        .map_err(|e| format!("Failed to get max tokens: {}", e))?;
    let max_tokens: i32 = max_tokens.parse()
        .map_err(|e| format!("Failed to parse max tokens: {}", e))?;

    let temperature: String = Input::new()
        .with_prompt("Enter temperature")
        .default("0.3".into())
        .interact_text()
        .map_err(|e| format!("Failed to get temperature: {}", e))?;
    let temperature: f32 = temperature.parse()
        .map_err(|e| format!("Failed to parse temperature: {}", e))?;

    Ok(OpenRouterConfig {
        id: Uuid::new_v4().to_string(),
        provider: "openrouter".to_string(),
        api_key,
        model,
        max_tokens,
        temperature,
    })
}

// From: 019_function_setup_openai_compatible_provider.rs
pub async fn setup_openai_compatible_provider() -> Result<OpenAICompatibleConfig, String> {
    let api_key: String = Input::new()
        .with_prompt("Enter API key (can be any non-empty string for local models like LM Studio)")
        .interact_text()
        .map_err(|e| format!("Failed to get API key: {}", e))?;

    let api_url: String = Input::new()
        .with_prompt("Enter complete API URL (e.g., https://api.example.com/v1/chat/completions)")
        .interact_text()
        .map_err(|e| format!("Failed to get API URL: {}", e))?;

    let model_options = &[
        "gpt-3.5-turbo",
        "gpt-4",
        "gpt-4-turbo",
        "gpt-4o-mini",
        "claude-3-sonnet",
        "claude-2",
        "custom (enter manually)",
    ];
    
    let model_selection = Select::new()
        .with_prompt("Select a model")
        .items(model_options)
        .default(0)
        .interact()
        .map_err(|e| format!("Failed to get model selection: {}", e))?;

    let model = if model_selection == model_options.len() - 1 {
        // Custom model input
        Input::new()
            .with_prompt("Enter model name")
            .interact_text()
            .map_err(|e| format!("Failed to get model name: {}", e))?
    } else {
        model_options[model_selection].to_string()
    };

    let max_tokens: String = Input::new()
        .with_prompt("Enter max tokens")
        .default("200".into())
        .interact_text()
        .map_err(|e| format!("Failed to get max tokens: {}", e))?;
    let max_tokens: i32 = max_tokens.parse()
        .map_err(|e| format!("Failed to parse max tokens: {}", e))?;

    let temperature: String = Input::new()
        .with_prompt("Enter temperature")
        .default("0.2".into())
        .interact_text()
        .map_err(|e| format!("Failed to get temperature: {}", e))?;
    let temperature: f32 = temperature.parse()
        .map_err(|e| format!("Failed to parse temperature: {}", e))?;

    Ok(OpenAICompatibleConfig {
        id: Uuid::new_v4().to_string(),
        provider: "openai_compatible".to_string(),
        api_key,
        api_url,
        model,
        max_tokens,
        temperature,
    })
}

/// Short type name of a provider, as accepted by --provider.
pub fn provider_kind(provider: &ProviderConfig) -> &'static str {
    match provider {
        ProviderConfig::OpenRouter(_) => "openrouter",
        ProviderConfig::Ollama(_) => "ollama",
        ProviderConfig::OpenAICompatible(_) => "openai-compatible",
        ProviderConfig::SimpleFreeOpenRouter(_) => "simple-free",
        ProviderConfig::ClaudeCode(_) => "claude-code",
        ProviderConfig::OpenCode(_) => "opencode",
    }
}

/// Id of a configured provider.
pub fn provider_id(provider: &ProviderConfig) -> &str {
    match provider {
        ProviderConfig::OpenRouter(c) => &c.id,
        ProviderConfig::Ollama(c) => &c.id,
        ProviderConfig::OpenAICompatible(c) => &c.id,
        ProviderConfig::SimpleFreeOpenRouter(c) => &c.id,
        ProviderConfig::ClaudeCode(c) => &c.id,
        ProviderConfig::OpenCode(c) => &c.id,
    }
}

fn normalize_kind(name: &str) -> String {
    let kind = name.trim().to_ascii_lowercase().replace('_', "-");
    match kind.as_str() {
        "simple-free-openrouter" | "simplefree" => "simple-free".to_string(),
        "openai" | "openaicompatible" => "openai-compatible".to_string(),
        "claude" | "claudecode" => "claude-code".to_string(),
        _ => kind,
    }
}

/// The provider for this run: --provider (an id or a type) or the active one,
/// with --model and --api-key applied. The config file is not changed.
pub fn select_provider(config: &Config, cli: &Cli) -> Result<ProviderConfig, String> {
    let wanted = cli.provider.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let chosen = match wanted {
        Some(name) => {
            let kind = normalize_kind(name);
            config.providers.iter().find(|p| provider_id(p) == name)
                .or_else(|| config.providers.iter().find(|p| provider_id(p) == config.active_provider && provider_kind(p) == kind))
                .or_else(|| config.providers.iter().find(|p| provider_kind(p) == kind))
                .ok_or_else(|| format!("Provider '{}' is not configured. Run 'aicommit --list' to see the configured providers.", name))?
        }
        None => config.providers.iter().find(|p| provider_id(p) == config.active_provider)
            .ok_or_else(|| "No active provider found".to_string())?,
    };
    let mut provider = chosen.clone();
    apply_overrides(&mut provider, cli);
    Ok(provider)
}

/// Applies --model and --api-key (or AICOMMIT_MODEL and AICOMMIT_API_KEY) to a provider.
/// Simple Free picks its own free model, so only the key applies to it; Claude Code and
/// OpenCode get the model as a CLI argument from their generators.
pub fn apply_overrides(provider: &mut ProviderConfig, cli: &Cli) {
    let model = cli.model.as_deref().map(str::trim).filter(|m| !m.is_empty());
    let key = cli.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    match provider {
        ProviderConfig::OpenRouter(c) => {
            if let Some(m) = model { c.model = m.to_string(); }
            if let Some(k) = key { c.api_key = k.to_string(); }
        }
        ProviderConfig::OpenAICompatible(c) => {
            if let Some(m) = model { c.model = m.to_string(); }
            if let Some(k) = key { c.api_key = k.to_string(); }
        }
        ProviderConfig::Ollama(c) => {
            if let Some(m) = model { c.model = m.to_string(); }
        }
        ProviderConfig::SimpleFreeOpenRouter(c) => {
            if let Some(k) = key { c.api_key = k.to_string(); }
        }
        ProviderConfig::ClaudeCode(_) | ProviderConfig::OpenCode(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn config() -> Config {
        let mut c = Config::new();
        c.providers.push(ProviderConfig::OpenRouter(OpenRouterConfig {
            id: "or-1".into(), provider: "openrouter".into(), api_key: "key-config".into(),
            model: "mistralai/mistral-tiny".into(), max_tokens: 200, temperature: 0.2,
        }));
        c.providers.push(ProviderConfig::Ollama(OllamaConfig {
            id: "ol-1".into(), provider: "ollama".into(), model: "llama3".into(),
            url: "http://localhost:11434".into(), max_tokens: 200, temperature: 0.2,
        }));
        c.active_provider = "or-1".into();
        c
    }

    fn cli(args: &[&str]) -> Cli {
        let mut all = vec!["aicommit"];
        all.extend_from_slice(args);
        Cli::parse_from(all)
    }

    #[test]
    fn active_provider_with_overrides() {
        let p = select_provider(&config(), &cli(&["--model", "openai/gpt-4o", "--api-key", "key-cli"])).unwrap();
        match p {
            ProviderConfig::OpenRouter(c) => {
                assert_eq!(c.model, "openai/gpt-4o");
                assert_eq!(c.api_key, "key-cli");
            }
            other => panic!("unexpected provider {:?}", other),
        }
    }

    #[test]
    fn provider_by_id_or_type() {
        let by_type = select_provider(&config(), &cli(&["--provider", "ollama"])).unwrap();
        assert_eq!(provider_id(&by_type), "ol-1");
        let by_id = select_provider(&config(), &cli(&["--provider", "ol-1", "--model", "qwen3"])).unwrap();
        match by_id {
            ProviderConfig::Ollama(c) => assert_eq!(c.model, "qwen3"),
            other => panic!("unexpected provider {:?}", other),
        }
        assert!(select_provider(&config(), &cli(&["--provider", "opencode"])).is_err());
    }
}
