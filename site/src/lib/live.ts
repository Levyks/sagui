// Runs the live demos. The WebAssembly module is downloaded and compiled once;
// every demo is an instance of it with its own state, started when it comes
// into view.
const root = import.meta.env.BASE_URL.replace(/\/?$/, '/');

type Look = { windows: boolean; dark: boolean; accent: number; radius: number; density: number };
type Bindings = {
  default(input: { module_or_path: WebAssembly.Module }): Promise<unknown>;
  start(name: string, id: string, dark: boolean): boolean;
  set_theme(windows: boolean, dark: boolean, accent: number, radius: number, density: number): void;
};

let module: Promise<WebAssembly.Module> | undefined;
// Loaded first, so that no demo starts with another font and then changes.
const font = Promise.all([400, 600].map((weight) => document.fonts.load(`${weight} 14px "Inter Variable"`)));

const isDark = () => document.documentElement.dataset.theme === 'dark';
let tabbed = false;
addEventListener('keydown', (e) => (tabbed = e.key === 'Tab'), true);
addEventListener('pointerdown', () => (tabbed = false), true);
const running = new Map<HTMLElement, { js: Bindings; look: Look }>();
let instances = 0;

async function start(host: HTMLElement) {
  module ??= WebAssembly.compileStreaming(fetch(`${root}live/demos_bg.wasm`));
  const [compiled] = await Promise.all([module, font]);
  // A query makes the bindings a fresh module, which is a fresh instance.
  // It is absolute because Vite rewrites the others.
  const instance = ++instances;
  const url = new URL(`${root}live/demos.js?instance=${instance}`, location.href).href;
  const js: Bindings = await import(/* @vite-ignore */ url);
  await js.default({ module_or_path: compiled });
  const look: Look = { windows: false, dark: isDark(), accent: 0, radius: -1, density: 0 };

  const mounted = new Promise<HTMLCanvasElement>((done) => {
    new MutationObserver((_, watch) => {
      const canvas = host.querySelector('canvas');
      if (canvas) (watch.disconnect(), done(canvas));
    }).observe(host, { childList: true });
  });
  host.id = `live-${instance}`;
  if (!js.start(host.dataset.live!, host.id, look.dark)) throw new Error(`no demo called ${host.dataset.live}`);
  const canvas = await mounted;

  canvas.setAttribute('aria-label', host.dataset.label ?? 'Live demo');
  running.set(host, { js, look });
  share(host);
  // Two frames: one to lay out, one that is on screen.
  requestAnimationFrame(() => requestAnimationFrame(() => (host.dataset.state = 'live')));
}

/** sagui leaves the page what it has no use for. This adds two things. */
function share(host: HTMLElement) {
  // Until a demo is used, the wheel and a moving finger are the page's, so that
  // nobody who scrolls past a long table is caught in it.
  const inUse = () => host.contains(document.activeElement);
  host.addEventListener('wheel', (e) => inUse() || e.stopImmediatePropagation(), { capture: true, passive: true });
  let used = false;
  host.addEventListener('pointerdown', () => (used = inUse()), { capture: true });
  for (const type of ['touchstart', 'touchmove']) host.addEventListener(type, (e) => used || e.stopImmediatePropagation(), { capture: true, passive: true });

  // Escape twice leaves by keyboard: Tab stays in the demo.
  let escaped = 0;
  host.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (e.timeStamp - escaped < 600) host.closest<HTMLElement>('[data-demo]')?.focus({ preventScroll: true });
    escaped = e.timeStamp;
  }, { capture: true });

  // The focus moves between the canvas and the hidden field for typing.
  host.addEventListener('focusin', () => (host.dataset.focus ??= tabbed ? 'keyboard' : ''));
  host.addEventListener('focusout', (e) => host.contains(e.relatedTarget as Node | null) || delete host.dataset.focus);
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
      start(host).catch((error) => {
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
