# aicommit
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/brand/lockup-dark.png">
  <img src="docs/public/brand/lockup-light.png" alt="aicommit" width="320">
</picture>

[![Crates.io](https://img.shields.io/crates/v/aicommit.svg)](https://crates.io/crates/aicommit)
[![Documentation](https://docs.rs/aicommit/badge.svg)](https://docs.rs/aicommit)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![VS Code Marketplace](https://img.shields.io/visual-studio-marketplace/v/suenot.suenot-aicommit-vscode?label=VS%20Code%20extension&color=23a2f0)](https://marketplace.visualstudio.com/items?itemName=suenot.suenot-aicommit-vscode)
[![Wiki](https://img.shields.io/badge/wiki-documentation-blue)](docs/wiki/)

📚 [Website & Documentation](https://aicommit.suenot.com/)

A CLI tool that generates concise and descriptive git commit messages using LLMs (Large Language Models).

## Features

### Implemented Features
- ✅ Uses LLMs to generate meaningful commit messages from your changes
- ✅ Supports multiple LLM providers:
  - [OpenRouter](https://openrouter.ai/) (cloud)
  - [Simple Free OpenRouter](#simple-free-mode) (automatically uses best available free models)
  - [Ollama](https://ollama.ai/) (local)
  - OpenAI-compatible endpoints (LM Studio, local OpenAI proxy, etc.)
- ✅ Automatically stages changes with `--add` option
- ✅ Pushes commits automatically with `--push`
- ✅ Push to all remotes at once with `--push-all` (github, gitlab, etc.)
- ✅ Interactive mode with `--generate`: pick one of several messages, edit it in `$EDITOR` or regenerate it with extra context ([details](#interactive-mode))
- ✅ Preview a message with `--dry-run`
- ✅ One commit per file with `--by-file`, or per feature with `--by-feature` ([details](#one-commit-per-file-or-per-feature))
- ✅ Watch mode with `--watch`
- ✅ Verbose mode with `--verbose`
- ✅ Version control helpers:
  - Automatic version bumping (`--version-iterate`)
  - Version sync for Cargo, npm, Python, Gradle, Maven and Helm (`--version-cargo`, `--version-npm`, `--version-python`, `--version-gradle`, `--version-maven`, `--version-helm`)
  - GitHub version update (`--version-github`)
- ✅ Message options: gitmoji, "why" mode, custom prompt, 20+ languages, per-file body, one-line mode, length limit and templates with the issue id from the branch ([details](#commit-message-options))
- ✅ Follows the project's commitlint rules: types, scopes, lengths and case ([details](#commitlint-rules))
- ✅ Reasoning models (OpenAI o-series, GPT-5, DeepSeek R1, QwQ)
- ✅ Proxy and timeout settings, environment variables and a per-project `.env`
- ✅ Smart retry mechanism for API failures
- ✅ Easy configuration management, and `aicommit --init` to set up a repository in one step
- ✅ VS Code extension available

## Simple Free Mode

The Simple Free mode allows you to use OpenRouter's free models without having to manually select a model. You only need to provide an OpenRouter API key, and the system will:

1. Automatically query OpenRouter for currently available free models
2. Select the best available free model based on an internally ranked list
3. Automatically switch to alternative models using an advanced failover mechanism
4. Track model performance with a sophisticated jail/blacklist system
5. Fall back to predefined free models if network connectivity is unavailable

To set up Simple Free mode:

```bash
# Interactive setup
aicommit --add-provider
# Select "Simple Free OpenRouter" from the menu

# Or non-interactive setup
aicommit --add-simple-free --openrouter-api-key=<YOUR_API_KEY>
```

### Advanced Failover Mechanism

The Simple Free mode uses a sophisticated failover mechanism to ensure optimal model selection:

- **Three-Tier Model Status**: Models are categorized as `Active`, `Jailed` (temporary restriction), or `Blacklisted` (long-term ban).
- **Counter-Based System**: Tracks success/failure ratio for each model; 3 consecutive failures move a model to `Jailed` status.
- **Time-Based Jail**: Models are temporarily jailed for 24 hours after repeated failures, with increasing jail time for recidivism.
- **Blacklist Management**: Models with persistent failures over multiple days are blacklisted but retried weekly.
- **Success Rate Tracking**: Records performance history to prioritize more reliable models.
- **Smart Reset**: Models get fresh chances daily, and users can manually reset with `--unjail` and `--unjail-all` commands.
- **Network Error Handling**: Distinguishes between model errors and connection issues to avoid unfair penalties.

Model management commands:
```bash
# Show status of all model jails/blacklists
aicommit --jail-status

# Release specific model from restrictions
aicommit --unjail <model-id>

# Release all models from restrictions
aicommit --unjail-all
```

### Benefits of Simple Free Mode

- **Zero Cost**: Uses only free models from OpenRouter
- **Automatic Selection**: No need to manually choose the best free model
- **Resilient Operation**: If one model fails, it automatically switches to the next best model
- **Advanced Failover**: Uses a sophisticated system to track model performance over time
- **Learning Algorithm**: Adapts to changing model reliability by tracking success rates
- **Self-Healing**: Automatically retries previously failed models after a cooling-off period
- **Network Resilience**: Works even when network connectivity to OpenRouter is unavailable by using predefined models
- **Always Up-to-Date**: Checks for currently available free models each time
- **Best Quality First**: Uses a predefined ranking of models, prioritizing the most powerful ones
- **Future-Proof**: Intelligently handles new models by analyzing model names for parameter counts

The ranked list includes powerful models like:
- Meta's Llama 4 Maverick and Scout
- NVIDIA's Nemotron Ultra models (253B parameters)
- Qwen's massive 235B parameter models 
- Many large models from the 70B+ parameter family
- And dozens of other high-quality free options of various sizes

Even if the preferred models list becomes outdated over time, the system will intelligently identify the best available models based on their parameter size by analyzing model names (e.g., models with "70b" or "32b" in their names).

For developers who want to see all available free models, a utility script is included:

```bash
python bin/get_free_models.py
```

This script will:
- Fetch all available models from OpenRouter
- Identify which ones are free
- Save the results to JSON and text files for reference
- Display a summary of available options

## Installation

To install aicommit, use the following npm command:

```
npm install -g @suenot/aicommit
```

For Rust users, you can install using cargo:

```
cargo install aicommit
```

With Homebrew on macOS or Linux:

```
brew install suenot/tap/aicommit
```

Each [GitHub release](https://github.com/suenot/aicommit/releases) also has prebuilt binaries for Linux, macOS and Windows (x86_64 and ARM64), `.deb` and `.rpm` packages, and a `SHA256SUMS` file.

## Quick Start

1. **Set up aicommit for your repository:**
```bash
aicommit --init
```
It asks only about what is missing: a provider (if none is set up), a `.gitignore`, the `prepare-commit-msg` hook, and message options for this repository (language, gitmoji, subject length, saved as `AICOMMIT_*` keys in `.env`). Running it again is safe. To add only a provider, use `aicommit --add-provider`.

2. **Generate a commit message:**
```bash
git add .
aicommit
```

3. **Or stage and commit in one step:**
```bash
aicommit --add
```

## Provider Management

Add a provider in interactive mode:
```bash
aicommit --add-provider
```

Add providers in non-interactive mode:
```bash
# Add OpenRouter provider
aicommit --add-provider --add-openrouter --openrouter-api-key "your-api-key" --openrouter-model "mistralai/mistral-tiny"

# Add Ollama provider
aicommit --add-provider --add-ollama --ollama-url "http://localhost:11434" --ollama-model "llama2"

# Add OpenAI compatible provider
aicommit --add-provider --add-openai-compatible \
  --openai-compatible-api-key "your-api-key" \
  --openai-compatible-api-url "https://api.deep-foundation.tech/v1/chat/completions" \
  --openai-compatible-model "gpt-4o-mini"
```

Optional parameters for non-interactive mode:
- `--max-tokens` - Maximum number of tokens (default: 50)
- `--temperature` - Controls randomness (default: 0.3)

List all configured providers:
```bash
aicommit --list
```

Set active provider:
```bash
aicommit --set <provider-id>
```

## Version Management

aicommit supports automatic version management with the following features:

1. Automatic version incrementation using a version file:
```bash
aicommit --version-file version --version-iterate
```

2. Copy the version into your project's manifests:
```bash
aicommit --version-file version --version-iterate --version-python
```

| Flag | Files it updates |
|------|------------------|
| `--version-cargo` | `Cargo.toml` (`[package]` or `[workspace.package]`) and, through `cargo update --workspace`, `Cargo.lock` |
| `--version-npm` | `package.json`, plus `package-lock.json` or `npm-shrinkwrap.json` when present |
| `--version-python` | every file with a literal version: `pyproject.toml` (`[project]` or `[tool.poetry]`), `setup.cfg` (`[metadata]`), `setup.py` |
| `--version-gradle` | `version=` in `gradle.properties`, else the first `version` in `build.gradle.kts` or `build.gradle` |
| `--version-maven` | the project's own `<version>` in `pom.xml`, or the property it names, as `<revision>` for `${revision}` |
| `--version-helm` | `version` and `appVersion` in `Chart.yaml`, or in each `charts/*/Chart.yaml` when the root has no chart |

Only the version is replaced: formatting, key order and comments stay as they were. aicommit stages just the files it changed, so other edits in the working tree stay out of the commit unless you add `--add`.

3. Update version on GitHub (creates a new tag):
```bash
aicommit --version-file version --version-iterate --version-github
```

You can combine these flags to update multiple files at once:
```bash
aicommit --version-file version --version-iterate --version-cargo --version-npm --version-github
```

## VS Code Extension

aicommit now includes a VS Code extension for seamless integration with the editor:

1. Navigate to the vscode-extension directory
```bash
cd vscode-extension
```

2. Install the extension locally for development
```bash
code --install-extension aicommit-vscode-0.1.0.vsix
```

Or build the extension package manually:
```bash
# Install vsce if not already installed
npm install -g @vscode/vsce

# Package the extension
vsce package
```

Once installed, you can generate commit messages directly from the Source Control view in VS Code by clicking the "AICommit: Generate Commit Message" button.

See the [VS Code Extension README](./vscode-extension/README.md) for more details.

## Interactive mode

```bash
aicommit -g      # one message, then: Commit, Edit in $EDITOR, Regenerate, Add context and regenerate, Cancel
aicommit -g 3    # three different messages to pick from (one request each)
```

`--generate` (`-g`) takes 1 to 5 messages. **Regenerate** asks for messages that differ from the ones shown; **Add context and regenerate** asks what changed and why and adds it to the prompt. It needs a terminal; in scripts use `--dry-run`, which only prints a message. Details: [Interactive and Dry-run Modes](https://aicommit.suenot.com/wiki/command-reference/interactive_dry-run-mode/).

### Clipboard, amend and the last message

```bash
aicommit -c                 # copy the message instead of committing
aicommit --amend            # new message for the last commit, staged changes included
aicommit --last             # print the last generated message, e.g. after a hook rejected the commit
```

`--amend` never pushes; if the commit is already on a remote, aicommit reminds you that pushing needs `--force-with-lease`. Details: [Interactive and Dry-run Modes](https://aicommit.suenot.com/wiki/command-reference/interactive_dry-run-mode/).

### One commit per file or per feature

```bash
aicommit --by-file          # each staged file gets its own commit and message
aicommit --add --by-file    # stage everything first
aicommit --by-feature       # the model groups the files by change, one commit per group
```

With `--by-feature`, aicommit first sends the model the list of files with the start of each diff and asks which files belong to the same change, then writes a message for each group. A file the model leaves out goes into one more commit at the end.

A rename is one commit with both paths. Only staged content is committed: unstaged edits stay in the working tree. Files matched by `.aicommitignore` get a plain message such as "Update path" instead of one from the model; with `--by-feature` they are not shown to the model and go together into the last commit. With `--pull` and `--push`, aicommit pulls and pushes once, after the last commit. If a message cannot be generated, the commits made so far stay and the remaining files stay staged.

## Commit Message Options

These options change how the message is written. They work with every provider.

| Option | Environment / `.env` | Config key (`message`) | Effect |
|---|---|---|---|
| `--gitmoji` | `AICOMMIT_GITMOJI` | `gitmoji` | Start the subject with a [gitmoji](https://gitmoji.dev): `✨ feat: add login`. A `:sparkles:` code from the model is turned into the emoji. |
| `--why` | `AICOMMIT_WHY` | `why` | Ask the model to say why the change was made, not only what changed. |
| `--prompt "<text>"` | `AICOMMIT_PROMPT` | `prompt` | Extra instructions for the model, e.g. `--prompt "name the affected module"`. |
| `--locale <lang>` | `AICOMMIT_LOCALE` | `locale` | Language of the description: `ru`, `zh`, `es`, `de`, `fr`, `ja` and others. The type (`feat`, `fix`), paths and identifiers stay as they are. |
| `--per-file` | `AICOMMIT_PER_FILE` | `per_file` | Add a body with one line per changed file or group of files. |
| `--one-line` | `AICOMMIT_ONE_LINE` | `one_line` | Force a single line. Any body is dropped. |
| `--max-length <n>` | `AICOMMIT_MAX_LENGTH` | `max_length` | Maximum subject length. A longer subject is cut at a word boundary. Without it, the prompt asks for 72 characters, but nothing is cut, unless commitlint sets `header-max-length` ([commitlint rules](#commitlint-rules)). |
| `--template "<tpl>"` | `AICOMMIT_TEMPLATE` | `template` | Wrap the message: `$msg` is the message, `$branch` the branch name, `$issue_id` the issue id taken from the branch name. |

```bash
aicommit --gitmoji --why
aicommit --locale ru --one-line
aicommit --prompt "mention the migration number"

# On branch feature/ABC-42-login: "ABC-42: feat: add login form"
aicommit --template '$issue_id: $msg'
# On branch fix/123-empty-config: "fix: handle empty config (#123)"
aicommit --template '$msg (#$issue_id)'
```

The issue id is a Jira-style key (`ABC-42`) or, failing that, the first number in the branch name. When the template needs `$issue_id` and the branch has none, the template is skipped. A template without `$msg` is put before the message as it is.

With OpenRouter, Simple Free, Ollama and OpenAI-compatible APIs, reasoning models (OpenAI o-series and GPT-5, DeepSeek R1, QwQ and other "thinking" models) are sent no temperature and at least 4096 output tokens, since they spend tokens on reasoning first. Claude Code and OpenCode run their own agent, which sets these parameters itself. `<think>` blocks are removed from every reply; `--verbose` shows the reasoning.

### commitlint rules

If the repository has a [commitlint](https://commitlint.js.org) config, aicommit puts its rules into the prompt, so the message passes the project's `commit-msg` check. It reads the first config that commitlint itself would use: the `commitlint` key of package.json, `.commitlintrc` (JSON or YAML), `.commitlintrc.json`, `.yaml`, `.yml`, `.js`, `.cjs`, `.mjs`, `.ts`, `.cts` or `commitlint.config.js`, `.cjs`, `.mjs`, `.ts`, `.cts`, in the repository root.

| Rule | Effect |
|---|---|
| `type-enum` | The model picks the type from this list instead of the default one. |
| `scope-enum`, `scope-empty` | The model uses one of these scopes, a required scope, or no scope. |
| `header-max-length` | The prompt asks for this length, and a longer subject is cut at a word boundary, as with `--max-length` (the smaller of the two wins). |
| `subject-max-length` | The prompt limits the description after `type: `. |
| `subject-case`, `header-case` | The prompt names the required or forbidden case. |
| `subject-full-stop` | The prompt says which character must not end the subject. |
| `body-max-line-length` | With `--per-file`, the prompt limits the body lines. |

`extends: ['@commitlint/config-conventional']` adds that preset's defaults (its types, 100-character header and body lines, no sentence case or upper case). Rules with level 0 are off. aicommit reads the config as text and does not run JavaScript, so a rule whose value is a variable or a function is skipped. Prompt rules make a passing message likely; only the length is enforced.

### Provider, model and key for one run

`--provider` picks a configured provider by its id or by type: `openrouter`, `ollama`, `openai-compatible`, `simple-free`, `claude-code`, `opencode`. `--model` and `--api-key` replace the configured model and key for this run; the config file is not changed.

```bash
aicommit --provider ollama --model qwen3
aicommit --model openai/gpt-4o-mini
```

Simple Free picks its own free model, so `--model` does not apply to it. Claude Code and OpenCode receive the model as their own `--model` argument. The environment variables are `AICOMMIT_PROVIDER`, `AICOMMIT_MODEL` and `AICOMMIT_API_KEY`.

### Proxy and timeout

`--proxy <url>` (`AICOMMIT_PROXY`, config `network.proxy`) sends API requests through a proxy, for example `http://proxy.corp:8080` or `socks5://127.0.0.1:1080`. Hosts in `NO_PROXY` are still reached directly. Claude Code and OpenCode get the proxy as `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY`. Without this option the standard `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` variables apply.

`--timeout <seconds>` (`AICOMMIT_TIMEOUT`, config `network.timeout_secs`) sets the request timeout. Defaults: 60 seconds, 120 for Ollama, 15 per model for Simple Free. Claude Code and OpenCode have no default limit; a timeout you set stops them when it runs out.

### Where settings come from

Each setting is taken from the first place that has it:

1. the command line;
2. environment variables (`AICOMMIT_*`);
3. a `.env` file in the repository root (only `AICOMMIT_*` keys are read, except `AICOMMIT_API_KEY` and `AICOMMIT_PROXY`);
4. `~/.aicommit.json`.

For on/off options, `false`, `0`, `no` or `off` in the environment turns off a setting that the config file turns on. The API key and the proxy are never read from `.env`: otherwise a repository you clone could swap your account or send your diff through its own proxy.

## Configuration

The configuration file is stored at `~/.aicommit.json`. You can edit it directly with:

```bash
aicommit --config
```

### Global Configuration

The configuration file supports the following global settings:

```json
{
  "providers": [...],
  "active_provider": "provider-id",
  "retry_attempts": 3,  // Number of attempts to generate commit message if provider fails
  "message": {          // Optional, see Commit Message Options
    "locale": "ru",
    "gitmoji": true,
    "max_length": 72,
    "template": "$msg (#$issue_id)"
  },
  "network": {          // Optional, see Proxy and timeout
    "proxy": "http://proxy.corp:8080",
    "timeout_secs": 90
  }
}
```

- `retry_attempts`: Number of retry attempts if provider fails (default: 3)
  - Waits 5 seconds between attempts
  - Shows informative messages about retry progress
  - Can be adjusted based on your needs (e.g., set to 5 for less stable providers)

### Provider Configuration

Each provider can be configured with the following settings:

- `max_tokens`: Maximum number of tokens in the response (default: 200)
- `temperature`: Controls randomness in the response (0.0-1.0, default: 0.3)

Example configuration with all options:
```json
{
  "providers": [{
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "provider": "openrouter",
    "api_key": "sk-or-v1-...",
    "model": "mistralai/mistral-tiny",
    "max_tokens": 200,
    "temperature": 0.3
  }],
  "active_provider": "550e8400-e29b-41d4-a716-446655440000",
  "retry_attempts": 3
}
```

For OpenRouter, token costs are automatically fetched from their API. For Ollama, you can specify your own costs if you want to track usage.

## Supported LLM Providers

### Simple Free OpenRouter
```json
{
  "providers": [{
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "provider": "simple_free_openrouter",
    "api_key": "sk-or-v1-...",
    "max_tokens": 50,
    "temperature": 0.3,
    "failed_models": [],
    "model_stats": {},
    "last_used_model": null,
    "last_config_update": "2023-10-15T12:00:00Z"
  }],
  "active_provider": "550e8400-e29b-41d4-a716-446655440000"
}
```

The Simple Free mode offers a hassle-free way to use OpenRouter's free models:

- **Automatic Model Selection**: No need to specify a model - the system queries OpenRouter's API for all available models and filters for free ones
- **Intelligent Ranking**: Uses an internal ranked list of preferred models (maintained in the codebase) to select the best available free model
- **Advanced Model Management**: Tracks success and failure rates for each model, with a sophisticated jail/blacklist system
- **Smart Jail System**: Models with repeated failures go to "jail" temporarily, with increasing penalties for repeat offenders
- **Fallback System**: Automatically falls back to the next best available model if the preferred one fails
- **Network Resilience**: Can operate even when your network connection to OpenRouter is unavailable by using predefined models
- **Free Usage**: Takes advantage of OpenRouter's free models that have free quotas or free access
- **Future-Proof Design**: Even when new models appear that aren't in the preferred list, the system can intelligently identify high-quality models by analyzing model names for parameter counts (e.g., models with "70b" in their name are prioritized over those with "7b")
- **Smart Model Analysis**: Uses a sophisticated algorithm to extract parameter counts from model names and prioritize larger models when none of the preferred models are available

This approach ensures that your `aicommit` installation will continue to work effectively even years later, as it can adapt to the changing landscape of available free models on OpenRouter.

This is the recommended option for most users who want to use aicommit without worrying about model selection or costs.

### OpenRouter
```json
{
  "providers": [{
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "provider": "openrouter",
    "api_key": "sk-or-v1-...",
    "model": "mistralai/mistral-tiny",
    "max_tokens": 50,
    "temperature": 0.3,
    "input_cost_per_1k_tokens": 0.25,
    "output_cost_per_1k_tokens": 0.25
  }],
  "active_provider": "550e8400-e29b-41d4-a716-446655440000"
}
```

#### Recommended Providers through OpenRouter

- 🌟 **Google AI Studio** - 1000000 tokens for free
  - "google/gemini-2.0-flash-exp:free"
- 🌟 **DeepSeek**
  - "deepseek/deepseek-chat"


### Ollama
```json
{
  "providers": [{
    "id": "67e55044-10b1-426f-9247-bb680e5fe0c8",
    "provider": "ollama",
    "url": "http://localhost:11434",
    "model": "llama2",
    "max_tokens": 50,
    "temperature": 0.3,
    "input_cost_per_1k_tokens": 0.0,
    "output_cost_per_1k_tokens": 0.0
  }],
  "active_provider": "67e55044-10b1-426f-9247-bb680e5fe0c8"
}
```

### OpenAI-compatible API

You can use any service that provides an OpenAI-compatible API endpoint.

#### Example: DeepGPTBot

For example, you can use DeepGPTBot's OpenAI-compatible API for generating commit messages. Here's how to set it up:

1. Get your API key from Telegram:
   - Open [@DeepGPTBot](https://t.me/DeepGPTBot) in Telegram
   - Use the `/api` command to get your API key

2. Configure aicommit (choose one method):

   Interactive mode:
   ```bash
   aicommit --add-provider
   ```
   Select "OpenAI Compatible" and enter:
   - API Key: Your key from @DeepGPTBot
   - API URL: https://api.deep-foundation.tech/v1/chat/completions
   - Model: gpt-4o-mini
   - Max tokens: 50 (default)
   - Temperature: 0.3 (default)

   Non-interactive mode:
   ```bash
   aicommit --add-provider --add-openai-compatible \
     --openai-compatible-api-key "your-api-key" \
     --openai-compatible-api-url "https://api.deep-foundation.tech/v1/chat/completions" \
     --openai-compatible-model "gpt-4o-mini"
   ```

3. Start using it:
   ```bash
   aicommit
   ```

#### Example: LM Studio

LM Studio runs a local server that is OpenAI-compatible. Here's how to configure `aicommit` to use it:

1.  **Start LM Studio**: Launch the LM Studio application.
2.  **Load a Model**: Select and load the model you want to use (e.g., Llama 3, Mistral).
3.  **Start the Server**: Navigate to the "Local Server" tab (usually represented by `<->`) and click "Start Server".
![How turn on server](./docs/telegram-cloud-photo-size-2-5202061790916241349-y.jpg)
4.  **Note the URL**: LM Studio will display the server URL, typically `http://localhost:1234/v1/chat/completions`.
5.  **Configure aicommit** (choose one method):

    **Interactive mode:**
    ```bash
    aicommit --add-provider
    ```
    Select "OpenAI Compatible" and enter:
    - API Key: `lm-studio` (or any non-empty string, as it's often ignored by the local server)
    - API URL: `http://localhost:1234/v1/chat/completions` (or the URL shown in LM Studio)
    - Model: `lm-studio-model` (or any descriptive name; the actual model used is determined by what's loaded in LM Studio)
    - Max tokens: 50 (or adjust as needed)
    - Temperature: 0.3 (or adjust as needed)

    **Important**: The `Model` field here is just a label for `aicommit`. The actual LLM used (e.g., `llama-3.2-1b-instruct`) is determined by the model you have loaded and selected within the LM Studio application's server tab.

    **Non-interactive mode:**
    ```bash
    aicommit --add-provider --add-openai-compatible \
      --openai-compatible-api-key "lm-studio" \
      --openai-compatible-api-url "http://localhost:1234/v1/chat/completions" \
      --openai-compatible-model "mlx-community/Llama-3.2-1B-Instruct-4bit"
    ```

6.  **Select the Provider**: If this isn't your only provider, make sure it's active using `aicommit --set <provider-id>`. You can find the ID using `aicommit --list`.
7.  **Start using it**:
    ```bash
    aicommit
    ```

    Keep the LM Studio server running while using `aicommit`.

## Upcoming Features
- ⏳ Hooks for Git systems (pre-commit, post-commit)
- ⏳ Support for more LLM providers
- ⏳ Integration with IDEs and editors
- ⏳ EasyCode: VS Code integration for commit message generation directly from editor
- ⏳ Command history and reuse of previous messages

## Usage Information

When generating a commit message, the tool will display:
- Number of tokens used (input and output)
- Total API cost (calculated separately for input and output tokens)

Example output:
```
Generated commit message: Add support for multiple LLM providers
Tokens: 8↑ 32↓
API Cost: $0.0100
```

You can have multiple providers configured and switch between them by changing the `active_provider` field to match the desired provider's `id`.

### Staging Changes

By default, aicommit will only commit changes that have been staged using `git add`. To automatically stage all changes before committing, use the `--add` flag:

```bash
# Only commit previously staged changes
aicommit

# Automatically stage and commit all changes
aicommit --add

# Stage all changes, commit, and push (automatically sets up upstream if needed)
aicommit --add --push

# Stage all changes, commit, pull, then push (automatically sets up upstream if needed)
aicommit --add --pull --push

# Stage all changes, commit, and push to ALL configured remotes (github, gitlab, etc.)
aicommit --add --push-all
```

### Automatic Upstream Branch Setup

When using `--pull` or `--push` flags, aicommit automatically handles upstream branch configuration:

- If the current branch has no upstream set:
  ```bash
  # Automatically runs git push --set-upstream origin <branch> when needed
  aicommit --push

  # Automatically sets up tracking and pulls changes
  aicommit --pull
  ```

- For new branches:
  - With `--push`: Creates the remote branch and sets up tracking
  - With `--pull`: Skips pull if remote branch doesn't exist yet
  - No manual `git push --set-upstream origin <branch>` needed

This makes working with new branches much easier, as you don't need to manually configure upstream tracking.

### Push to All Remotes

If your repository has multiple remotes (e.g. `origin` for GitHub and `gitlab` for GitLab), you can push to all of them at once using the `--push-all` flag:

```bash
# Push to all configured remotes after commit
aicommit --push-all

# Stage all changes, commit, and push to all remotes
aicommit --add --push-all

# List your configured remotes
git remote -v
```

This is useful for mirroring your repository across multiple hosting platforms. If a push to one remote fails, aicommit will continue pushing to the remaining remotes and report the error.

## Watch Mode

The watch mode allows you to automatically commit changes when files are modified. This is useful for:
- Automatic backups of your work
- Maintaining a detailed history of changes
- Not forgetting to commit your changes

### Basic Watch Mode

```bash
aicommit --watch      # Monitor files continuously and commit on changes
```

### Watch with Edit Delay

You can add a delay after the last edit before committing. This helps avoid creating commits while you're still actively editing files:

```bash
aicommit --watch --wait-for-edit 30s   # Monitor files continuously, but wait 30s after last edit before committing
```

### Time Units for wait-for-edit
- `s`: seconds
- `m`: minutes
- `h`: hours

### Additional Options
You can combine watch mode with other flags:
```bash
# Watch with auto-push
aicommit --watch --push

# Watch with version increment
aicommit --watch --add --version-file version --version-iterate

# Interactive mode with watch
aicommit --watch --dry-run
```

### Tips
- Use `--wait-for-edit` when you want to avoid partial commits
- For active editing, set longer wait times (e.g., `--wait-for-edit 1m`)
- For quick commits after small changes, don't use `--wait-for-edit`
- Use `Ctrl+C` to stop watching

## Algorithm of Operation

Below is a flowchart diagram of the aicommit program workflow:

```mermaid
flowchart TD
    A[Start aicommit] --> B{Check parameters}
    
    %% Main flags processing
    B -->|--help| C[Show help]
    B -->|--version| D[Show version]
    B -->|--add-provider| E[Add new provider]
    B -->|--list| F[List providers]
    B -->|--set| G[Set active provider]
    B -->|--config| H[Edit configuration]
    B -->|--dry-run| I[Message generation mode without commit]
    B -->|standard mode| J[Standard commit mode]
    B -->|--watch| K[File change monitoring mode]
    B -->|--simulate-offline| Offline[Simulate offline mode]
    B -->|--jail-status| JailStatus[Display model jail status]
    B -->|--unjail| Unjail[Release specific model]
    B -->|--unjail-all| UnjailAll[Release all models]
    
    %% Provider addition
    E -->|interactive| E1[Interactive setup]
    E -->|--add-openrouter| E2[Add OpenRouter]
    E -->|--add-ollama| E3[Add Ollama]
    E -->|--add-openai-compatible| E4[Add OpenAI compatible API]
    E -->|--add-simple-free| E_Free[Add Simple Free OpenRouter]
    E1 --> E5[Save configuration]
    E2 --> E5
    E3 --> E5
    E4 --> E5
    E_Free --> E5
    
    %% Main commit process
    J --> L[Load configuration]
    L --> M{Versioning}
    M -->|--version-iterate| M1[Update version]
    M -->|--version-cargo| M2[Update in Cargo.toml]
    M -->|--version-npm| M3[Update in package.json]
    M -->|--version-github| M4[Create GitHub tag]
    M1 --> N
    M2 --> N
    M3 --> N
    M4 --> N
    M -->|no versioning options| N[Get git diff]
    
    %% Git operations
    N -->|--add| N1[git add .]
    N1 --> N_Truncate["Smart diff processing (truncate large files only)"]
    N -->|only staged changes| N_Truncate["Smart diff processing (truncate large files only)"]
    N_Truncate --> O["Generate commit message (using refined prompt)"]
    
    %% Simple Free OpenRouter branch
    O -->|Simple Free OpenRouter| SF1["Query OpenRouter API for available free models"]
    SF1 --> SF_Network{Network available?}
    SF_Network -->|Yes| SF2["Filter for free models"]
    SF_Network -->|No| SF3["Use fallback predefined free models list"]
    SF2 --> SF4["Advanced Model Selection"]
    SF3 --> SF4
    
    %% Advanced Model Selection subgraph
    SF4 --> SF_Last{Last successful model available?}
    SF_Last -->|Yes| SF_LastJailed{Is model jailed or blacklisted?}
    SF_Last -->|No| SF_Sort["Sort by model capabilities"]
    SF_LastJailed -->|Yes| SF_Sort
    SF_LastJailed -->|No| SF_UseLastModel["Use last successful model"]
    
    SF_Sort --> SF_Active{Any active models available?}
    SF_Active -->|Yes| SF_SelectBest["Select best active model"]
    SF_Active -->|No| SF_Jailed{Any jailed models not blacklisted?}
    
    SF_Jailed -->|Yes| SF_SelectJailed["Select least recently jailed model"]
    SF_Jailed -->|No| SF_Desperate["Use any model as last resort"]
    
    SF_UseLastModel --> SF_Use["Use selected model"]
    SF_SelectBest --> SF_Use
    SF_SelectJailed --> SF_Use
    SF_Desperate --> SF_Use
    
    SF_Use --> SF6["Generate commit using selected model"]
    SF6 --> SF_Success{Model worked?}
    SF_Success -->|Yes| SF_RecordSuccess["Record success & update model stats"]
    SF_Success -->|No| SF_RecordFailure["Record failure & potentially jail model"]
    
    SF_RecordSuccess --> SF7["Display which model was used"]
    SF_RecordFailure --> SF_Retry{Retry attempt limit reached?}
    SF_Retry -->|No| SF4
    SF_Retry -->|Yes| SF_Fail["Display error and exit"]
    
    %% Normal provider branch
    O -->|Other providers| P{Success?}
    
    P -->|Yes| Q[Create commit]
    P -->|No| P1{Retry limit reached?}
    P1 -->|Yes| P2[Generation error]
    P1 -->|No| P3[Retry after 5 sec]
    P3 --> O
    
    Q --> R{Additional operations}
    R -->|--pull| R1[Sync with remote repository]
    R -->|--push| R2[Push changes to origin]
    R -->|--push-all| R3[Get list of all remotes]
    R3 --> R4[Push to each remote]
    R1 --> S[Done]
    R2 --> S
    R4 --> S
    R -->|no additional options| S
    
    %% Improved watch mode with timer reset logic
    K --> K1[Initialize file monitoring system]
    K1 --> K2[Start monitoring for changes]
    K2 --> K3{File change detected?}
    K3 -->|Yes| K4[Log change to terminal]
    K3 -->|No| K2
    
    K4 --> K5{--wait-for-edit specified?}
    K5 -->|No| K7[git add changed file]
    K5 -->|Yes| K6[Check if file is already in waiting list]
    
    K6 --> K6A{File in waiting list?}
    K6A -->|Yes| K6B[Reset timer for this file]
    K6A -->|No| K6C[Add file to waiting list with current timestamp]
    
    K6B --> K2
    K6C --> K2
    
    %% Parallel process for waiting list with timer reset logic
    K1 --> K8[Check waiting list every second]
    K8 --> K9{Any files in waiting list?}
    K9 -->|No| K8
    K9 -->|Yes| K10[For each file in waiting list]
    
    K10 --> K11{Time since last modification >= wait-for-edit time?}
    K11 -->|No| K8
    K11 -->|Yes| K12[git add stable files]
    
    K12 --> K13["Start commit process (includes smart diff processing & message generation)"]
    K13 --> K14[Remove committed files from waiting list]
    K14 --> K8
    
    K7 --> K13
    
    %% Dry run
    I --> I1[Load configuration]
    I1 --> I2[Get git diff]
    I2 --> I3_Truncate["Smart diff processing (truncate large files only)"]
    I3_Truncate --> I3["Generate commit message (using refined prompt)"]
    I3 --> I4[Display result without creating commit]
    
    %% Offline mode simulation
    Offline --> Offline1[Skip network API calls]
    Offline1 --> Offline2[Use predefined model list]
    Offline2 --> J
    
    %% Jail management commands
    JailStatus --> JailStatus1[Display all model statuses]
    Unjail --> Unjail1[Release specific model from jail/blacklist]
    UnjailAll --> UnjailAll1[Reset all models to active status]
```

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

### Advanced Model Management

To help you manage and optimize the model selection process, aicommit provides several commands for working with model jails and blacklists:

```bash
# Show current status of all models in the system
aicommit --jail-status

# Release a specific model from jail or blacklist
aicommit --unjail="meta-llama/llama-4-maverick:free"

# Release all models from jail and blacklist
aicommit --unjail-all
```

These commands can be especially useful when:
1. You want to understand why certain models aren't being selected
2. You need to manually reset a model after a temporary issue
3. You want to give blacklisted models another chance

The jail system distinguishes between network errors and model errors, and only penalizes models for their own failures, not for connectivity issues. This ensures that good models don't end up blacklisted due to temporary network problems.
