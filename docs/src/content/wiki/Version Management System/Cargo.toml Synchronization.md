# Cargo.toml Synchronization

<cite>
**Referenced Files in This Document**
- [src/version.rs](file://src/version.rs)
- [src/git.rs](file://src/git.rs)
</cite>

## What it does

`--version-cargo` copies the version from the version file into the Rust project in the current directory:

```bash
aicommit --version-file version --version-iterate --version-cargo
```

1. In `Cargo.toml` it replaces the first `version = "..."` in `[package]`, or in `[workspace.package]` when the package takes its version from the workspace (`version.workspace = true`). Dependency versions and the rest of the file stay as they were.
2. When the project has a `Cargo.lock`, it runs `cargo update --workspace`. That command rewrites only the lock entries of the workspace's own packages. It tries `--offline` first, so a version bump does not need the network, and runs online only if the offline run fails.
3. It stages `Cargo.toml` and `Cargo.lock`, and nothing else, before the commit.

It works in any crate or workspace, not only in aicommit's own repository.

## Errors

- No `version` in `[package]` or `[workspace.package]`: aicommit stops before it commits.
- `cargo update` fails (cargo not in PATH, a broken lock file): the error shows cargo's message. `Cargo.toml` is already updated then; fix the cause and run `cargo update --workspace` yourself, or restore the file with `git checkout Cargo.toml`.
- No `--version-file`: aicommit stops with "--version-file must be specified when using --version-cargo".

## Other ecosystems

The same version can go to npm, Python, Gradle, Maven and Helm files with `--version-npm`, `--version-python`, `--version-gradle`, `--version-maven` and `--version-helm`; see "Manifest Synchronization" in the Command Reference.
