import sizes from '../../demos/sizes.txt?raw';

const files = import.meta.glob('../../demos/src/demos/**/*.rs', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

export type Demo = { id: string; width: number; height: number; phone: number; source: string; lines: number; narrow: boolean };

export const demos = new Map<string, Demo>(
  sizes.trim().split('\n').map((line) => {
    const [id, width, height, phone = height] = line.trim().split(/\s+/);
    const source = (files[`../../demos/src/demos/${id}.rs`] ?? files[`../../demos/src/demos/${id}/mod.rs`] ?? '').trim();
    return [id, { id, width: +width, height: +height, phone: +phone, source, lines: source.split('\n').length, narrow: id.startsWith('phone_') }];
  }),
);

export function demo(id: string) {
  const found = demos.get(id);
  if (!found?.source) throw new Error(`demo "${id}" needs a file in demos/src/demos and a line in demos/sizes.txt`);
  return found;
}

/** A path of the site, whatever folder it is published in. */
export const url = (path: string) => import.meta.env.BASE_URL.replace(/\/?$/, '/') + path.replace(/^\//, '');
