# aicommit website

Source of https://aicommit.suenot.com: the home page, the docs and the changelog of the aicommit CLI. Built with [Astro](https://astro.build).

## Run it

```sh
cd docs
npm ci
npm run dev      # http://localhost:4321
npm run build    # static site in docs/dist
npm run preview  # serve docs/dist
```

## Where things are

| Path | What |
|---|---|
| `src/pages/index.astro` | Home page |
| `src/pages/wiki/` | Docs index and pages; the text is in `src/content/wiki/` |
| `src/pages/changelog.astro` | Changelog, read from the repository's `CHANGELOG.md` |
| `src/lib/wiki.ts` | Docs groups, order and titles |
| `src/lib/remark-wiki.mjs` | Turns source-file references into GitHub links and folds source lists |
| `src/lib/meta.ts` | Versions shown in the footer: the CLI version from `Cargo.toml`, the site version from `package.json` |
| `src/styles/global.css` | Design tokens, light and dark |
| `public/` | Logo, icons, Open Graph image |
| `DESIGN.md` | Design tokens and the copy record |
| `CHANGELOG.md` | Site changes |

## Deploy

Vercel builds the site from `vercel.json` in the repository root on every push to `master` that touches `docs/`, `CHANGELOG.md`, `Cargo.toml` or `vercel.json`; other commits are skipped. Pull requests get preview deployments.

GitHub Pages serves only a redirect (`.github/pages/index.html`), so old `https://suenot.github.io/aicommit/...` links open the same page on the new site.

## Releases

Bump `version` in `package.json`, add the entry to `CHANGELOG.md` and tag `site-vX.Y.Z`.
