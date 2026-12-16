# Message Options

Options that change how aicommit writes the commit message, which provider and model it uses for one run, and how it reaches the API. Message options work with every provider: OpenRouter, Simple Free, Ollama, OpenAI-compatible APIs, Claude Code and OpenCode.

## Message format

| Option | Environment / `.env` | Config key (`message`) | Effect |
|---|---|---|---|
| `--gitmoji` | `AICOMMIT_GITMOJI` | `gitmoji` | Start the subject with a gitmoji from the official gitmoji.dev list: `✨ feat: add login`. A `:sparkles:` code is turned into the emoji; when the model gives none, the emoji of the commit type is added. |
| `--why` | `AICOMMIT_WHY` | `why` | Ask the model to state why the change was made, not only what changed. |
| `--prompt "<text>"` | `AICOMMIT_PROMPT` | `prompt` | Extra instructions added to the rules of the prompt. |
| `--locale <lang>` | `AICOMMIT_LOCALE` | `locale` | Language of the description (`ru`, `uk`, `zh`, `zh-TW`, `es`, `de`, `fr`, `pt`, `it`, `ja`, `ko`, `tr`, `pl` and more). The commit type, paths and identifiers are kept as they are. |
| `--per-file` | `AICOMMIT_PER_FILE` | `per_file` | Add a body with one line per changed file or group of files. |
| `--one-line` | `AICOMMIT_ONE_LINE` | `one_line` | Force a single line; it wins over `--per-file`. |
| `--max-length <n>` | `AICOMMIT_MAX_LENGTH` | `max_length` | Maximum subject length. A longer subject is cut at a word boundary. Without it, the prompt asks for 72 characters, but nothing is cut. |
| `--template "<tpl>"` | `AICOMMIT_TEMPLATE` | `template` | Wrap the message. `$msg` is the message, `$branch` the branch name, `$issue_id` the issue id from the branch name. |

The steps run in this order: gitmoji, one line, template, length limit.

### Templates and issue ids

The issue id is a Jira-style key such as `ABC-42`; if the branch has none, it is the first number-only part of the branch name. In GitHub Actions the branch comes from `GITHUB_HEAD_REF`.

| Branch | Template | Result |
|---|---|---|
| `feature/ABC-42-login` | `$issue_id: $msg` | `ABC-42: feat: add login form` |
| `fix/123-empty-config` | `$msg (#$issue_id)` | `fix: handle empty config (#123)` |
| `main` | `$msg (#$issue_id)` | `fix: handle empty config` (no id, template skipped) |
| any | `[WIP] ` | `[WIP] fix: handle empty config` (no `$msg`: put before the message) |

## Reasoning models

With OpenRouter, Simple Free, Ollama and OpenAI-compatible APIs, OpenAI o-series and GPT-5, DeepSeek R1 and other `-r1` models, QwQ and models with "thinking" or "reasoner" in the name are detected by name. For them aicommit:

- sends no temperature, which these models reject or ignore;
- asks for at least 4096 output tokens, since reasoning uses tokens before the answer;
- uses `max_completion_tokens` on OpenAI-compatible APIs;
- removes `<think>` and `<thinking>` blocks from the reply and shows the reasoning with `--verbose`.

Claude Code and OpenCode run their own agent, which sets these parameters itself; aicommit still removes `<think>` blocks from their replies.

If a model returns reasoning but no message, raise `max_tokens` in its provider config.

## Provider, model and key for one run

| Option | Environment | Effect |
|---|---|---|
| `--provider <id or type>` | `AICOMMIT_PROVIDER` | Use a configured provider by id, or the first one of a type: `openrouter`, `ollama`, `openai-compatible`, `simple-free`, `claude-code`, `opencode`. |
| `--model <name>` | `AICOMMIT_MODEL` | Replace the model of OpenRouter, Ollama and OpenAI-compatible providers. Claude Code and OpenCode get it as their `--model` argument. Simple Free picks its own free model and ignores it. |
| `--api-key <key>` | `AICOMMIT_API_KEY` | Replace the key of OpenRouter, OpenAI-compatible and Simple Free providers. |

The config file is not changed by these options.

## Network

| Option | Environment | Config key (`network`) | Effect |
|---|---|---|---|
| `--proxy <url>` | `AICOMMIT_PROXY` | `proxy` | Send API requests through an HTTP, HTTPS or SOCKS5 proxy. Hosts listed in `NO_PROXY` are reached directly. Claude Code and OpenCode get it as `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY`. |
| `--timeout <seconds>` | `AICOMMIT_TIMEOUT` | `timeout_secs` | Request timeout. Defaults: 60 seconds, 120 for Ollama, 15 per model for Simple Free. Claude Code and OpenCode have no default limit; a timeout you set stops them when it runs out. |

Without `--proxy`, the standard `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` variables apply.

## Where settings come from

1. The command line.
2. Environment variables (`AICOMMIT_*`).
3. A `.env` file in the repository root. Only `AICOMMIT_*` keys are read; `export`, quotes and `#` comments are supported. `AICOMMIT_API_KEY` and `AICOMMIT_PROXY` are not read from it: otherwise a repository you clone could swap your account or send your diff through its own proxy.
4. `~/.aicommit.json`, sections `message` and `network`.

For on/off options, `false`, `0`, `no` or `off` in the environment or `.env` turns off a setting that the config file turns on.
```json
{
  "providers": ["..."],
  "active_provider": "provider-id",
  "retry_attempts": 3,
  "message": {
    "locale": "ru",
    "gitmoji": true,
    "why": false,
    "prompt": "Name the affected module.",
    "per_file": false,
    "one_line": false,
    "max_length": 72,
    "template": "$msg (#$issue_id)"
  },
  "network": {
    "proxy": "http://proxy.corp:8080",
    "timeout_secs": 90
  }
}
```
