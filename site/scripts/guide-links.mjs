// The guides are written to be read on GitHub too, so their links point at
// files. This turns them into links of the site, or of the repository.
const repo = 'https://github.com/Levyks/sagui/blob/main/';

export function guideLinks({ base }) {
  const root = base.endsWith('/') ? base : `${base}/`;
  const visit = (node) => {
    if (node.type === 'link' && !/^(https?:|#|mailto:)/.test(node.url)) {
      const guide = node.url.match(/^(?:\.\/)?([\w.-]+)\.md(#.*)?$/);
      node.url = guide?.[1] === 'benchmarks'
        ? `${root}performance/`
        : guide
        ? `${root}guides/${slug(guide[1])}/${guide[2] ?? ''}`
        : repo + node.url.replace(/^(\.\.\/)+/, '');
    }
    // `rust,ignore` means something to rustdoc and nothing to a reader.
    if (node.type === 'code' && node.lang) node.lang = node.lang.split(',')[0];
    node.children?.forEach(visit);
  };
  return visit;
}

export const slug = (name) => name.replaceAll('.', '-').toLowerCase();
