# Changelog

Changes to the aicommit website (https://aicommit.suenot.com). The CLI has its own changelog in the repository root.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the site uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Site releases are tagged `site-vX.Y.Z`.

## [Unreleased]

## [1.0.0] - 2026-12-17

### Fixed

- aicommit.suenot.com showed the repository's `index.js` instead of the site: Vercel published the repository root. The site is now built by Vercel from `vercel.json`.

### Added

- New design and logo: the "ai" mark with an amber spark, Commit Mono and Atkinson Hyperlegible Next, light and dark themes.
- Home page with a terminal demo that replays a real run: the staged diff, the generated message, tokens and cost.
- Docs with a grouped sidebar, previous and next links, "Edit on GitHub", folded source lists, links to source files on GitHub and Mermaid diagrams in the site colours.
- Changelog page built from the CLI's `CHANGELOG.md`, with links to each release.
- Footer shows the CLI version and the site version.
- 404 page that explains the move from suenot.github.io/aicommit.
- Icons for browsers, Apple devices and the web manifest; Open Graph image for link previews.

### Changed

- GitHub Pages only redirects old `suenot.github.io/aicommit/...` links to the same page on aicommit.suenot.com.
- Vercel skips builds for commits that do not touch the site, the CLI changelog or the CLI version.
