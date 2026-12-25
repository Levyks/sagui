import { getCollection, render } from 'astro:content';
import { guides } from '../data/guides';
import { controls } from '../data/controls';
import { url } from '../lib/demos';

export async function GET() {
  const all = await getCollection('guides');
  const found: { title: string; where: string; href: string; words: string }[] = [];
  for (const group of controls) for (const c of group.items)
    found.push({ title: c.name, where: group.title, href: url(`components/${c.slug}/`), words: `${c.note} ${c.slug.replaceAll('-', '_')}`.toLowerCase() });
  found.push({ title: 'Inspector and AI agents', where: 'Page', href: url('inspector/'), words: 'mcp server developer tools debug claude' });
  for (const item of guides.flatMap((g) => g.items)) {
    found.push({ title: item.title, where: 'Guide', href: url(`guides/${item.slug}/`), words: item.note.toLowerCase() });
    const { headings } = await render(all.find((e) => e.id === item.slug)!);
    for (const h of headings) if (h.depth === 2 || h.depth === 3)
      found.push({ title: h.text, where: item.title, href: url(`guides/${item.slug}/#${h.slug}`), words: '' });
  }
  return new Response(JSON.stringify(found), { headers: { 'Content-Type': 'application/json' } });
}
