// What a user of `cargo add sagui` and a reader on docs.rs get: the files of the
// package, and no link that leads nowhere in the README, the guides and the
// documentation as docs.rs builds it.
//
//   node scripts/check-docs.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const guides = 'crates/sagui/docs';
const repository = /^https:\/\/github\.com\/Levyks\/sagui\/(?:blob|tree)\/([^/#]+)\/?([^#]*)(#.*)?$/;
const problems = [];
const fail = (message) => problems.push(message);
const cargo = (args, options = {}) =>
  execFileSync('cargo', args, { cwd: root, encoding: 'utf8', ...options });
const markdownIn = (folder) =>
  readdirSync(join(root, folder))
    .filter((name) => name.endsWith('.md'))
    .map((name) => `${folder}/${name}`);

// The package.
const packaged = new Set(
  cargo(['package', '--list', '--allow-dirty', '-p', 'sagui']).split(/\r?\n/).map((l) => l.replaceAll('\\', '/')),
);
for (const file of ['README.md', 'LICENSE', ...markdownIn(guides).map((f) => f.slice('crates/sagui/'.length))]) {
  if (!packaged.has(file)) fail(`the package of sagui has no ${file}`);
}

// The Markdown files, with GitHub's names for their headings.
const withoutCode = (text) => text.replace(/^ *```[\s\S]*?^ *```/gm, '').replace(/`[^`\n]*`/g, 'code');
const anchorsOf = new Map();
function anchors(file) {
  if (!anchorsOf.has(file)) {
    const seen = new Map();
    const found = new Set();
    const text = readFileSync(file, 'utf8').replace(/^ *```[\s\S]*?^ *```/gm, '');
    for (const [, heading] of text.matchAll(/^#{1,6} +(.+?) *$/gm)) {
      const slug = heading
        .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
        .toLowerCase()
        .replace(/[^\p{L}\p{N}\p{M} _-]/gu, '')
        .replaceAll(' ', '-');
      const n = seen.get(slug) ?? 0;
      seen.set(slug, n + 1);
      found.add(n ? `${slug}-${n}` : slug);
    }
    anchorsOf.set(file, found);
  }
  return anchorsOf.get(file);
}

function checkFile(from, url, file, anchor) {
  if (!existsSync(file)) fail(`${from}: ${url}: no such file`);
  else if (anchor && file.endsWith('.md') && !anchors(file).has(anchor)) fail(`${from}: ${url}: no such heading`);
}

const sources = ['README.md', 'CHANGELOG.md', 'ROADMAP-0.5.md', ...markdownIn('docs'), ...markdownIn(guides)];
for (const source of sources) {
  const text = withoutCode(readFileSync(join(root, source), 'utf8'));
  for (const [, url] of text.matchAll(/\]\(([^)\s]+)[^)]*\)/g)) {
    const ours = url.match(repository);
    if (ours) {
      // Links to older tags are a record and are not in this tree.
      if (ours[1] === 'main') checkFile(source, url, join(root, ours[2]), ours[3]?.slice(1));
    } else if (!/^[a-z]+:/.test(url)) {
      const [path, anchor] = url.split('#');
      // crates.io reads the README from another folder than GitHub does.
      if (source === 'README.md' && path) fail(`README.md: ${url}: must be an absolute address`);
      const file = path ? join(root, dirname(source), path) : join(root, source);
      checkFile(source, url, file, anchor);
      // A guide is read in the cargo registry too, where only the package is.
      const inPackage = relative(join(root, 'crates/sagui'), file).replaceAll('\\', '/');
      if (source.startsWith(`${guides}/`) && !packaged.has(inPackage)) {
        fail(`${source}: ${url}: not in the package, so it must be an absolute address`);
      }
    }
  }
}

// The documentation as docs.rs builds it.
cargo(['doc', '-p', 'sagui', '--no-deps', '--all-features'], {
  stdio: 'inherit',
  env: { ...process.env, RUSTDOCFLAGS: '--cfg docsrs -D warnings' },
});
const target = JSON.parse(cargo(['metadata', '--format-version', '1', '--no-deps'])).target_directory;
const built = join(target, 'doc', 'sagui', 'guide');
const pages = existsSync(built)
  ? readdirSync(built, { recursive: true })
      .map((name) => join(built, String(name)))
      .filter((path) => path.endsWith('.html') && statSync(path).isFile())
  : [];
if (pages.length <= markdownIn(guides).length) fail(`${relative(root, built)}: not one page for each guide`);
const ids = new Map();
const idsOf = (file) => {
  if (!ids.has(file)) {
    ids.set(file, new Set([...readFileSync(file, 'utf8').matchAll(/ id="([^"]+)"/g)].map((m) => m[1])));
  }
  return ids.get(file);
};
for (const page of pages) {
  const name = relative(root, page);
  const html = readFileSync(page, 'utf8');
  for (const [, href] of html.matchAll(/<a [^>]*?href="([^"]*)"/g)) {
    const url = href.replaceAll('&amp;', '&');
    const ours = url.match(repository);
    if (ours) {
      if (ours[2].startsWith('crates/') || ours[2].endsWith('.md')) {
        if (!existsSync(join(root, ours[2]))) fail(`${name}: ${url}: no such file in the repository`);
      }
    } else if (!/^[a-z]+:/.test(url)) {
      const [path, anchor] = url.split('?')[0].split('#');
      let file = path ? resolve(dirname(page), path) : page;
      if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html');
      if (!existsSync(file)) fail(`${name}: ${url}: no such page`);
      // Source pages make their line numbers with a script.
      else if (anchor && !/^\d/.test(anchor) && !idsOf(file).has(decodeURIComponent(anchor))) {
        fail(`${name}: ${url}: no such anchor`);
      }
    }
  }
}

if (problems.length) {
  console.error(problems.join('\n'));
  process.exit(1);
}
console.log(`documentation: ${sources.length} Markdown files and ${pages.length} pages have no broken link`);
