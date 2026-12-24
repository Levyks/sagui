// Runs the live demos. The WebAssembly module is downloaded and compiled once;
// every demo is an instance of it with its own state, started when it comes
// into view.
const root = import.meta.env.BASE_URL.replace(/\/?$/, '/');

type Look = { windows: boolean; dark: boolean; accent: number; radius: number; density: number };
type Bindings = {
  default(input: { module_or_path: WebAssembly.Module }): Promise<unknown>;
  start(name: string, font: Uint8Array, dark: boolean): boolean;
  set_theme(windows: boolean, dark: boolean, accent: number, radius: number, density: number): void;
};

let module: Promise<WebAssembly.Module> | undefined;
const fonts = new Map<string, Promise<Uint8Array>>();
const font = (name: string) => {
  if (!fonts.has(name)) fonts.set(name, fetch(`${root}live/${name}.ttf`).then(async (r) => new Uint8Array(await r.arrayBuffer())));
  return fonts.get(name)!;
};

const isDark = () => document.documentElement.dataset.theme === 'dark';
let tabbed = false;
addEventListener('keydown', (e) => (tabbed = e.key === 'Tab'), true);
addEventListener('pointerdown', () => (tabbed = false), true);
const running = new Map<HTMLElement, { js: Bindings; look: Look }>();
let instances = 0;
let turn: Promise<unknown> = Promise.resolve();

async function start(host: HTMLElement) {
  module ??= WebAssembly.compileStreaming(fetch(`${root}live/demos_bg.wasm`));
  const [compiled, letters] = await Promise.all([module, font(host.dataset.font!)]);
  // A query makes the bindings a fresh module, which is a fresh instance.
  // It is absolute because Vite rewrites the others.
  const url = new URL(`${root}live/demos.js?instance=${++instances}`, location.href).href;
  const js: Bindings = await import(/* @vite-ignore */ url);
  await js.default({ module_or_path: compiled });
  const look: Look = { windows: false, dark: isDark(), accent: 0, radius: -1, density: 0 };

  // sagui puts its canvas in `#sagui-root`, so demos take turns with that name.
  const mounted = new Promise<HTMLCanvasElement>((done) => {
    new MutationObserver((_, watch) => {
      const canvas = host.querySelector('canvas');
      if (canvas) (watch.disconnect(), done(canvas));
    }).observe(host, { childList: true });
  });
  host.id = 'sagui-root';
  if (!js.start(host.dataset.live!, letters, look.dark)) throw new Error(`no demo called ${host.dataset.live}`);
  const canvas = await mounted;
  host.removeAttribute('id');

  canvas.setAttribute('aria-label', host.dataset.label ?? 'Live demo');
  running.set(host, { js, look });
  share(host, canvas);
  // Two frames: one to lay out, one that is on screen.
  requestAnimationFrame(() => requestAnimationFrame(() => (host.dataset.state = 'live')));
}

/** Leaves the page its wheel, its shortcuts and a way out by keyboard. */
function share(host: HTMLElement, canvas: HTMLCanvasElement) {
  // winit focuses the canvas on a press, which would scroll the page to it.
  canvas.focus = () => HTMLElement.prototype.focus.call(canvas, { preventScroll: true });
  const inUse = () => document.activeElement === canvas;
  // The wheel scrolls the page until the demo has been clicked.
  host.addEventListener('wheel', (e) => inUse() || e.stopImmediatePropagation(), { capture: true, passive: true });
  let escaped = 0;
  const keys = (e: KeyboardEvent) => {
    const command = e.ctrlKey || e.metaKey;
    const browsers = /^F([135-9]|1[0-2])$/.test(e.key) || (command && /^[rtwnlf+\-=0]$/i.test(e.key)) || (e.altKey && /^Arrow(Left|Right)$/.test(e.key));
    if (browsers) return e.stopImmediatePropagation();
    if (e.type === 'keydown' && e.key === 'Escape') {
      if (e.timeStamp - escaped < 600) (canvas.blur(), host.closest<HTMLElement>('[data-demo]')?.focus());
      escaped = e.timeStamp;
    }
  };
  host.addEventListener('keydown', keys, { capture: true });
  host.addEventListener('keyup', keys, { capture: true });
  canvas.addEventListener('focus', () => (host.dataset.focus = tabbed ? 'keyboard' : ''));
  canvas.addEventListener('blur', () => delete host.dataset.focus);
}

function show(entry: { js: Bindings; look: Look }) {
  const { windows, dark, accent, radius, density } = entry.look;
  entry.js.set_theme(windows, dark, accent, radius, density);
}

/** Changes the look of one running demo. */
export function restyle(host: HTMLElement, change: Partial<Look>) {
  const entry = running.get(host);
  if (entry) (Object.assign(entry.look, change), show(entry));
}

new MutationObserver(() => {
  for (const entry of running.values()) ((entry.look.dark = isDark()), show(entry));
}).observe(document.documentElement, { attributeFilter: ['data-theme'] });

const seen = new IntersectionObserver(
  (entries) => {
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      seen.unobserve(target);
      const host = target as HTMLElement;
      host.dataset.state = 'loading';
      turn = turn.then(() => start(host)).catch((error) => {
        console.error(error);
        host.dataset.state = 'failed';
      });
    }
  },
  { rootMargin: '200px' },
);

export function watch(scope: ParentNode = document) {
  for (const host of scope.querySelectorAll<HTMLElement>('[data-live]:not([data-state])')) seen.observe(host);
}
watch();
