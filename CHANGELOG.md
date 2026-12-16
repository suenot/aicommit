# Changelog

All notable changes to aicommit are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `--by-file` makes one commit per staged file, each with its own message. A rename is one commit with both paths; only staged content is committed, so unstaged edits stay in the working tree; the repository's hooks run for every commit. It works with `--add`, `--pull` and `--push`.
- `--by-feature` asks the model which staged files belong to the same change and makes one commit per group, each with its own message. Files matched by `.aicommitignore` are not shown to the model; they go together into the last commit with a plain message.
- Version sync for more ecosystems: `--version-python` (pyproject.toml, setup.cfg, setup.py), `--version-gradle` (gradle.properties or build.gradle), `--version-maven` (the project's own version in pom.xml, or its `${revision}` property) and `--version-helm` (version and appVersion in Chart.yaml). `--version-npm` also updates package-lock.json.
- commitlint support: when the repository has a commitlint config (package.json, `.commitlintrc*` or `commitlint.config.*`), its types, scopes, length, case and full-stop rules go into the prompt, so the message passes the project's `commit-msg` check. `header-max-length` also cuts a longer subject, like `--max-length`.
- `aicommit --init` sets up a repository in one step and asks only about what is missing: a provider, a `.gitignore`, the `prepare-commit-msg` hook, and message options (language, gitmoji, subject length) saved as `AICOMMIT_*` keys in `.env`. It offers to add `.env` to `.gitignore` when git does not ignore it.

### Fixed

- Every git call runs git directly instead of through `sh -c`, so aicommit no longer needs a POSIX shell on PATH. On Windows it works without Git Bash's tools on PATH; CI now checks this on every platform with an end-to-end run against a mock API.
- Watch mode commits files whose names hold quotes, spaces or non-ASCII characters. Before, `git ls-files` printed such names quoted and `git add` could not find them.
- `--add` stages every change with `git add -A`. Before, it skipped a run with only deleted files ("No changes to commit"), and from a subdirectory it staged only that directory.
- `--pull --push` on a branch that is not on origin yet pushes it. Before, skipping the pull also skipped the push, without saying so. The help and docs now say that `--pull` runs after the commit, as it always did, not before.
- Log lines go to stderr. Before, they went to stdout, so `--dry-run`, `--last`, the VS Code extension and the prepare-commit-msg hook got them along with the message: with the hook installed, a commit message started with four log lines and color codes. The three "logging initialized" lines are now debug level; colors are used only when stderr is a terminal.
- `--version-cargo` works in any Rust project. Before, it looked for a package named `aicommit` in Cargo.lock and ran `cargo update --package aicommit`, which failed everywhere else; now it runs `cargo update --workspace`, offline first, and also handles `[workspace.package]`.
- `--version-npm` changes only the version in package.json. Before, it rewrote the file with its keys sorted alphabetically.
- The version flags stage only the files they changed. Before, they ran `git add .` and committed every change in the working tree, even without `--add`. A version flag without `--version-file` now stops with an error instead of committing, and the version file keeps its trailing newline.

- Simple Free mode jails a model after three failures in a row, as documented. Before, one success in the last 24 hours kept a failing model out of jail however often it failed, and a model with old failures was jailed on its first new one after a quiet day. A success now also lifts the blacklist.
- Large diffs are cut file by file (3000 characters per file) before the 15000-character total limit, as intended. Before, the split looked for a regex as plain text and never matched, so one big file could push every other file out of the prompt.

### Security

- Watch mode no longer passes file names through a shell. In earlier versions a file named like `x$(command).txt` in the working tree made `--watch` run that command. Update if you use `--watch`.

## [0.3.0] - 2026-12-17

### Added

- Interactive mode: `--generate [N]` (`-g`) shows 1 to 5 messages, then lets you commit one, edit it in `$EDITOR`, regenerate (the model is told which messages to avoid), or add context and regenerate. It needs a terminal; `--dry-run` stays the way to print a message in scripts.
- `--clipboard` (`-c`) copies the message instead of committing, with pbcopy, PowerShell, wl-copy, xclip or xsel; non-ASCII text survives on every platform. It also works with `--dry-run` and `--generate`.
- `--amend` writes a new message for the last commit from what the amended commit will hold (the last commit plus staged changes) and runs `git commit --amend`. It warns when the commit is already on a remote and never pushes.
- `--last` prints the last generated message of the repository (`--last -c` copies it). A failed commit, such as one a pre-commit hook rejects, prints the message and the command that retries it (`aicommit --last | git commit -F -`, or `--amend -F -` after an amend). The saved file is replaced atomically, so it never holds half of a message.

### Changed

- `--dry-run` and normal mode share one retry routine, and retry notes go to stderr in both.
- The Simple Free fallback notes (model list unavailable) go to stderr too, so `msg=$(aicommit --dry-run)` gets only the message.
- Simple Free keeps its model statistics across retries and across the candidates of one run; before, each attempt started from the saved state and the last save won.
- `--help` describes `--dry-run` as what it is: it prints a message and commits nothing.
- The commit runs `git commit` directly with the message as one argument, instead of building a `sh -c` command line with quoting.

### Fixed

- Wiki pages no longer name flags that do not exist (`--configure`, `--list-providers`, `--reset-config`, `--jail-model`, `--unjail-model`, `--blacklist-model`, `--list-models`, `--version-bump`, `--sync-cargo`, `--version-patch`, `--version-minor`, `--version-major`, `--edit-delay`); each now names the real flag or says there is none. The Quick Start table of contents, the footer's Features, Installation and Usage links on wiki pages, and the footer's license link work again.
- Replies from OpenAI-compatible servers that leave out `usage`, send `"usage": null` or skip `total_tokens` no longer fail with "missing field `total_tokens`". Missing counts are 0, and the cost uses prompt + completion tokens.

## [0.2.0] - 2026-12-16

### Added

- Message options for every provider: `--gitmoji` (the full gitmoji.dev list), `--why`, `--prompt`, `--locale` (20+ languages), `--per-file`, `--one-line`, `--max-length` and `--template` with `$msg`, `$branch` and `$issue_id` taken from the branch name.
- `--provider`, `--model` and `--api-key` work in normal mode, not only in GitHub Action mode: pick a configured provider by id or type and replace its model or key for one run without editing the config. A run with such a key leaves the stored Simple Free model stats unchanged.
- Reasoning models (OpenAI o-series and GPT-5, DeepSeek R1, QwQ, "thinking" models) on OpenRouter, Simple Free, Ollama and OpenAI-compatible APIs: no temperature, at least 4096 output tokens, `max_completion_tokens` on OpenAI-compatible APIs. `<think>` blocks are removed from every reply, and `--verbose` shows the reasoning.
- `--proxy` (HTTP, HTTPS and SOCKS5) and `--timeout` for all API requests, the free-model list of Simple Free mode included. Claude Code and OpenCode get the proxy through `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY`, and a `--timeout` you set stops them when it runs out.
- Settings from `AICOMMIT_*` environment variables, a `.env` file in the repository root, and new `message` and `network` sections in `~/.aicommit.json`. Precedence: command line, environment, `.env`, config file. The API key and the proxy are not read from `.env`, so a cloned repository cannot swap your account or send your diff through its own proxy.
- A "Message Options" page in the docs.

### Changed

- All providers share one prompt and one cleanup step, so they produce the same format. Code fences, "Commit message:" labels and quotes around the reply are removed.
- Claude Code and OpenCode replies are no longer cut to their first line: a body is kept unless `--one-line` is set.
- The prompt asks for an imperative subject of at most 72 characters; `--max-length` makes the limit hard.
- API errors show the start of the response body, not only the status code.
- Ollama usage shows the token counts the server reports.
- In GitHub Action mode `AICOMMIT_API_KEY` now takes precedence over `OPENROUTER_API_KEY`, and a config file that cannot be read stops the run instead of being skipped.

### Fixed

- An Ollama URL with a trailing slash works.

### Removed

- The unused `dotenv` dependency.

## [0.1.144] - 2026-12-16

### Added

- Prebuilt Linux ARM64 binary, also used by the npm package and the Homebrew formula.
- The Homebrew formula installs on Linux too: `brew install suenot/tap/aicommit`.
- `.deb` and `.rpm` packages for x86_64 and ARM64, and a `SHA256SUMS` file, attached to each release.
- CI: every push to `master` and every pull request builds the code and runs the tests on Linux, macOS and Windows.
- MIT `LICENSE` file.

### Changed

- The release workflow is rewritten: one build matrix, maintained actions, release notes taken from this changelog, and a check that the tag matches the version in `Cargo.toml`, `package.json` and `version`. Pull requests that touch packaging run it as a dry run.
- npm releases use trusted publishing with provenance.
- crates.io and npm publish only after the GitHub release is created, so all channels ship the same version.
- HTTPS uses rustls with the system certificate store instead of OpenSSL. Linux binaries and packages no longer need a specific `libssl` version.
- The docs site reads its changelog page and version badge from `CHANGELOG.md` and `Cargo.toml`, so they no longer drift.
- The example workflow that writes commit messages in CI moved to `examples/github-workflow.yml`. It ran on every push to this repo and failed for lack of an API key.
- The crates.io package contains only the sources.

### Fixed

- Windows builds, missing from releases since 0.1.140. Their failure also blocked npm publishing, so npm stayed at 0.1.138.
- Docs deploy: GitHub Pages builds from the Astro workflow instead of the legacy Jekyll builder, which failed on every push.
- The docs changelog page showed invented dates and only three releases.
- Docs footer links (logo, Wiki) pointed to broken paths such as `/aicommitwiki/`.
- `--version-github` created and pushed the tag before the version bump was committed, so the tag pointed at the previous commit. The tag now marks the commit that holds the new version. An existing tag is reported, not silently kept.

### Security

- The docs site moved from Astro 5 to Astro 7. `npm audit` for the docs goes from 19 advisories, one of them critical, to none.

### Removed

- Alpine, Arch, Snap and Nix package jobs. None of them ever attached a package to a release.
- A committed 7 MB macOS binary from 0.1.70, one-off refactoring scripts and an unused `CNAME` file.

## [0.1.143] - 2026-03-05

Covers 0.1.140 to 0.1.143.

### Added

- `--push-all` pushes to every configured remote.
- Push output shows the HTTPS URL of the remote, including nested GitLab groups.
- Git hook: `--hook=install`, `--hook=uninstall` and `--hook=status` manage a `prepare-commit-msg` hook that writes the message when you run `git commit`.
- `.aicommitignore` keeps files out of the diff sent to the model. `--no-aicommitignore` turns it off.
- GitHub Action (`action.yml`) and `--github-action` mode, with `--input-diff`, `--stdin`, `--output-format` and `--analyze-commits`.
- Claude Code and OpenCode providers: the local `claude` or `opencode` CLI writes the message.
- Logging system built on `tracing`.
- Docs site rebuilt with Astro, with a wiki.

### Changed

- Reworked provider selection menu.
- `main.rs` split into modules.

### Fixed

- Empty or invalid model replies no longer produce empty commits.
- The npm package name is `@suenot/aicommit`.
- All compiler warnings.

## [0.1.139] - 2025-07-16

### Changed

- Version bump only, no user-facing changes.

## [0.1.138] - 2025-05-12

Covers 0.1.135 to 0.1.138.

### Added

- Simple Free mode (`--add-simple-free`): picks the best available free OpenRouter model and switches on failure. Failing models go to a jail or a blacklist (`--jail-status`, `--unjail`, `--unjail-all`).
- `bin/get_free_models.py` lists the free OpenRouter models.

## [0.1.134] - 2025-05-06

Covers 0.1.128 to 0.1.134.

### Changed

- Large diffs are trimmed per file before they go to the model, so big changes still fit.

### Added

- `npm run install-globally` installs the CLI with Cargo.

## [0.1.127] - 2025-04-08

Covers 0.1.123 to 0.1.127.

### Added

- Watch mode: `--watch` commits as files change, and `--wait-for-edit` waits for edits to settle first.
- VS Code extension.
- Workflow diagram, logo and crates.io badge in the README.

### Changed

- Dependencies upgraded.

## [0.1.122] - 2025-02-26

Covers 0.1.105 to 0.1.122.

### Added

- `--verbose` shows the prompt sent to the model.
- Automatic retry when a provider returns an error.
- The upstream branch is set on the first push.
- `--version` and `--help`.

### Changed

- Higher default max tokens.

## [0.1.104] - 2025-02-01

Covers the first releases up to 0.1.104.

### Added

- Commit messages from OpenRouter, Ollama and any OpenAI-compatible API, with interactive provider setup.
- Version management: `--version-file`, `--version-iterate`, `--version-cargo`, `--version-npm` and `--version-github`.
- Prebuilt binaries for Linux, macOS and Windows, the npm package and a Homebrew formula.

[Unreleased]: https://github.com/suenot/aicommit/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/suenot/aicommit/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/suenot/aicommit/compare/v0.1.144...v0.2.0
[0.1.144]: https://github.com/suenot/aicommit/compare/v0.1.143...v0.1.144
[0.1.143]: https://github.com/suenot/aicommit/compare/v0.1.139...v0.1.143
[0.1.139]: https://github.com/suenot/aicommit/compare/v0.1.138...v0.1.139
[0.1.138]: https://github.com/suenot/aicommit/compare/v0.1.134...v0.1.138
[0.1.134]: https://github.com/suenot/aicommit/compare/v0.1.127...v0.1.134
[0.1.127]: https://github.com/suenot/aicommit/compare/v0.1.122...v0.1.127
[0.1.122]: https://github.com/suenot/aicommit/compare/v0.1.104...v0.1.122
[0.1.104]: https://github.com/suenot/aicommit/releases/tag/v0.1.104
