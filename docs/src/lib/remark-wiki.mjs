// Cleans up the generated wiki pages at build time:
// - file:// links point at the file on GitHub;
// - the <cite> list of referenced files and the "Section sources" / "Diagram sources"
//   lists fold into a closed <details>, so the article text comes first.
const BLOB = 'https://github.com/suenot/aicommit/blob/master/';
const fileUrl = (url) => BLOB + url.slice('file://'.length).replace(/^\/+/, '');
const textOf = (node) => node.value ?? (node.children ?? []).map(textOf).join('');

const linkList = (links) => ({
  type: 'list',
  ordered: false,
  spread: false,
  children: links.map(({ label, url }) => ({
    type: 'listItem',
    spread: false,
    children: [{ type: 'paragraph', children: [{ type: 'link', url, children: [{ type: 'text', value: label }] }] }],
  })),
});

const details = (summary, list) => ({
  type: 'sources',
  data: { hName: 'details', hProperties: { className: ['sources'] } },
  children: [
    { type: 'sourcesSummary', data: { hName: 'summary' }, children: [{ type: 'text', value: summary }] },
    list,
  ],
});

export default function remarkWiki() {
  const visit = (node) => {
    if (node.type === 'link' && typeof node.url === 'string' && node.url.startsWith('file://')) {
      node.url = fileUrl(node.url);
    }
    if (!node.children) return;
    const out = [];
    for (let i = 0; i < node.children.length; i++) {
      const child = node.children[i];
      if (child.type === 'html' && /^<cite>/.test(child.value.trim())) {
        const links = [...child.value.matchAll(/\[([^\]]+)\]\((file:\/\/[^)\s]+)\)/g)].map((m) => ({
          label: m[1],
          url: fileUrl(m[2]),
        }));
        if (links.length) out.push(details('Source files', linkList(links)));
        continue;
      }
      const next = node.children[i + 1];
      const label = child.type === 'paragraph' ? textOf(child).trim() : '';
      if (/^(Section|Diagram) sources$/.test(label) && next?.type === 'list') {
        visit(next);
        out.push(details(label, next));
        i++;
        continue;
      }
      visit(child);
      out.push(child);
    }
    node.children = out;
  };
  return (tree) => visit(tree);
}
