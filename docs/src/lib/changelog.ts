import changelog from '../../../CHANGELOG.md?raw';

// Releases come from CHANGELOG.md at the repo root, so the page cannot drift from it.
export interface Release { version: string; date: string; note: string; groups: { title: string; items: string[] }[] }

const escapeHtml = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const inline = (s: string) =>
  escapeHtml(s)
    .replace(/`([^`]+)`/g, '<code>$1</code>')
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/\[([^\]]+)\]\((https?:[^)\s"'<>]+)\)/g, '<a href="$2">$1</a>');

export const releases: Release[] = changelog
  .split(/^## /m)
  .slice(1)
  .map((block) => {
    const [head, ...lines] = block.split('\n');
    const m = head.match(/^\[([^\]]+)\](?:\s*-\s*(\S+))?/);
    const groups: Release['groups'] = [];
    const note: string[] = [];
    let current: Release['groups'][number] | null = null;
    for (const line of lines) {
      const group = line.match(/^### (.+)/);
      const item = line.match(/^- (.+)/);
      if (group) {
        current = { title: group[1].trim(), items: [] };
        groups.push(current);
      } else if (item) {
        if (!current) { current = { title: '', items: [] }; groups.push(current); }
        current.items.push(inline(item[1]));
      } else if (/^\s{2,}\S/.test(line) && current && current.items.length) {
        current.items[current.items.length - 1] += ' ' + inline(line.trim());
      } else if (!current && line.trim() && !/^\[[^\]]+\]:/.test(line)) {
        note.push(inline(line.trim()));
      }
    }
    return { version: m ? m[1] : head.trim(), date: m?.[2] ?? '', note: note.join(' '), groups: groups.filter((g) => g.items.length) };
  })
  .filter((r) => r.groups.length);
