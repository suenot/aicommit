import { getCollection, type CollectionEntry } from 'astro:content';

type Entry = CollectionEntry<'wiki'>;
export interface Page { id: string; href: string; title: string; label: string; entry: Entry }
export interface Group { name: string; pages: Page[] }

// Sidebar order. Each group lists file names (without .md) in reading order;
// the first one is the group's overview page.
const GROUPS: { name: string; dir: string; files: string[] }[] = [
  { name: 'Getting started', dir: '', files: ['Tool Overview & Core Value', 'Installation Guide', 'Quick Start Tutorial', 'Troubleshooting'] },
  { name: 'Commands', dir: 'Command Reference', files: ['Command Reference', 'Standard Mode', 'Interactive_Dry-run Mode', 'Message Options', 'Configuration Commands', 'Model Management Commands', 'Version Management Commands', 'Watch Mode'] },
  { name: 'Providers', dir: 'Provider Configuration', files: ['Provider Configuration', 'Simple Free Mode', 'OpenRouter Setup', 'Ollama Integration', 'OpenAI-compatible Endpoints', 'Provider Comparison'] },
  { name: 'Configuration file', dir: 'Configuration File Reference', files: ['Configuration File Reference', 'Global Settings', 'Advanced Configuration', 'Provider-specific Settings', 'OpenRouter Provider Settings', 'Ollama Provider Settings', 'OpenAI-Compatible Provider Settings'] },
  { name: 'Version management', dir: 'Version Management System', files: ['Version Management System', 'Version File Incrementation', 'Cargo.toml Synchronization', 'package.json Synchronization', 'GitHub Release Creation'] },
  { name: 'VS Code extension', dir: 'VS Code Extension', files: ['VS Code Extension', 'Installation', 'Usage', 'Integration Details'] },
  { name: 'Advanced', dir: 'Advanced Features', files: ['Advanced Features', 'Model Jail System', 'Network Resilience', 'Smart Diff Processing', 'Automatic Upstream Setup'] },
  { name: 'Development', dir: '', files: ['Development Guide', 'API Reference (Internal)'] },
];

const path = (e: Entry) => (e.filePath ?? '').replace(/^.*?content\/wiki\//, '').replace(/\.md$/, '').split('/');

export async function wikiGroups(): Promise<Group[]> {
  const entries = await getCollection('wiki');
  const used = new Set<string>();
  const groups = GROUPS.map((g) => {
    const pages = entries
      .filter((e) => {
        const p = path(e);
        return g.dir ? p[0] === g.dir : p.length === 1 && g.files.includes(p[0]);
      })
      .map((e) => {
        const p = path(e);
        const file = p[p.length - 1];
        const title = e.body?.match(/^#\s+(.+)$/m)?.[1]?.trim() || file;
        used.add(e.id);
        return { id: e.id, href: `/wiki/${e.id}/`, title, label: g.dir && file === g.dir ? 'Overview' : title, entry: e, order: g.files.indexOf(file) };
      })
      .sort((a, b) => (a.order < 0 ? 99 : a.order) - (b.order < 0 ? 99 : b.order) || a.title.localeCompare(b.title))
      .map(({ order: _order, ...page }) => page);
    return { name: g.name, pages };
  });
  const rest = entries.filter((e) => !used.has(e.id));
  if (rest.length) {
    groups.push({
      name: 'More',
      pages: rest.map((e) => {
        const title = e.body?.match(/^#\s+(.+)$/m)?.[1]?.trim() || e.id;
        return { id: e.id, href: `/wiki/${e.id}/`, title, label: title, entry: e };
      }),
    });
  }
  return groups.filter((g) => g.pages.length);
}
