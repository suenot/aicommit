// @ts-check
import { defineConfig } from 'astro/config';
import remarkWiki from './src/lib/remark-wiki.mjs';

// The site is built by Vercel from the repo's vercel.json and served at aicommit.suenot.com.
// GitHub Pages only redirects the old suenot.github.io/aicommit links here.
export default defineConfig({
  site: 'https://aicommit.suenot.com',
  trailingSlash: 'always',
  build: { format: 'directory' },
  markdown: {
    remarkPlugins: [remarkWiki],
    syntaxHighlight: { type: 'shiki', excludeLangs: ['mermaid'] },
    shikiConfig: {
      themes: { light: 'github-light', dark: 'github-dark-dimmed' },
      defaultColor: 'light',
      wrap: false,
    },
  },
});
