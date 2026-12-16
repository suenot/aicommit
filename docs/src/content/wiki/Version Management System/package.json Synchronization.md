# package.json Synchronization

<cite>
**Referenced Files in This Document**
- [src/version.rs](file://src/version.rs)
- [src/git.rs](file://src/git.rs)
</cite>

## What it does

`--version-npm` copies the version from the version file into the JavaScript project in the current directory:

```bash
aicommit --version-file version --version-iterate --version-npm
```

1. In `package.json` it replaces the top-level `"version"` string. A `"version"` key inside another object (`engines`, a dependency) is not touched.
2. In `package-lock.json` or `npm-shrinkwrap.json`, when present, it replaces the top-level `"version"` and `packages[""].version`, as `npm version` does.
3. It stages the files it changed, and nothing else, before the commit.

The files are edited as text: key order, indentation and the trailing newline stay as they were, so the diff shows only the version line.

## Errors

- `package.json` is missing, is not valid JSON or has no top-level `"version"` string: aicommit stops before it commits.
- No `--version-file`: aicommit stops with "--version-file must be specified when using --version-npm".

## Other ecosystems

The same version can go to Cargo, Python, Gradle, Maven and Helm files with `--version-cargo`, `--version-python`, `--version-gradle`, `--version-maven` and `--version-helm`; see "Manifest Synchronization" in the Command Reference.
