import { rmSync } from 'node:fs';
import { defineConfig } from 'astro/config';
import { unified } from '@astrojs/markdown-remark';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildLive } from './scripts/live.mjs';
import { guideLinks } from './scripts/guide-links.mjs';
import { codeLight, codeDark } from './src/lib/code-theme.mjs';

const base = process.env.SITE_BASE ?? '/';
const demos = fileURLToPath(new URL('./demos/', import.meta.url));

// While developing: a saved demo is compiled again and the page reloads.
const liveDemos = {
  name: 'live-demos',
  hooks: {
    'astro:server:setup': ({ server, logger }) => {
      server.watcher.add([join(demos, 'src'), join(demos, 'Cargo.toml')]);
      let running = false;
      let again = false;
      const build = async () => {
        if (running) return void (again = true);
        running = true;
        const started = Date.now();
        try {
          await buildLive();
          logger.info(`demos rebuilt in ${((Date.now() - started) / 1000).toFixed(1)} s`);
          server.ws.send({ type: 'full-reload' });
        } catch (error) {
          logger.error(error.message);
          server.ws.send({ type: 'error', err: { message: error.message, stack: '' } });
        }
        running = false;
        if (again) ((again = false), build());
      };
      let pause;
      server.watcher.on('all', (_event, path) => {
        if (!/demos[\\/](src|Cargo\.toml)/.test(path)) return;
        clearTimeout(pause);
        pause = setTimeout(build, 200);
      });
    },
  },
};

// A build starts clean, since a change in how guides are read does not show in their
// text, and leaves alone what a running dev server keeps.
const cacheDir = process.argv.includes('build') ? './node_modules/.astro-build' : './node_modules/.astro';
if (process.argv.includes('build')) rmSync(new URL(cacheDir, import.meta.url), { recursive: true, force: true });

export default defineConfig({
  cacheDir,
  site: 'https://levyks.github.io',
  base,
  integrations: [liveDemos],
  devToolbar: { enabled: false },
  markdown: {
    processor: unified({ remarkPlugins: [[guideLinks, { base }]] }),
    shikiConfig: { themes: { light: codeLight, dark: codeDark }, defaultColor: false },
  },
  vite: {
    server: { watch: { ignored: ['**/demos/target/**'] }, fs: { allow: ['..'] } },
  },
});
