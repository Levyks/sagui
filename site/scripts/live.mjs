// Builds the live demos for the browser, and the still pictures of them.
//   node scripts/live.mjs [--release] [--stills]
import { spawn } from 'node:child_process';
import { mkdir, stat } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { drawStills } from './stills.mjs';

const site = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const demos = join(site, 'demos');
const live = join(site, 'public/live');

function run(command, args, options = {}) {
  return new Promise((done, fail) => {
    let output = '';
    const child = spawn(command, args, { cwd: demos, ...options });
    child.stdout.on('data', (d) => (output += d));
    child.stderr.on('data', (d) => (output += d));
    child.on('error', fail);
    child.on('close', (code) => (code === 0 ? done(output) : fail(new Error(output))));
  });
}

// The version must be the one in demos/Cargo.toml.
function bindgen() {
  const own = [process.env.WASM_BINDGEN, resolve(site, '../../../../target/web-tools/bin/wasm-bindgen.exe')];
  return own.find((path) => path && existsSync(path)) ?? 'wasm-bindgen';
}

export async function buildLive({ release = false } = {}) {
  const target = ['--target', 'wasm32-unknown-unknown'];
  await run('cargo', ['build', '--lib', ...target, ...(release ? ['--release'] : [])]);
  await mkdir(live, { recursive: true });
  const wasm = join(demos, 'target/wasm32-unknown-unknown', release ? 'release' : 'debug', 'sagui_site_demos.wasm');
  await run(bindgen(), ['--target', 'web', '--no-typescript', '--out-dir', live, '--out-name', 'demos', wasm]);
  return (await stat(join(live, 'demos_bg.wasm'))).size;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const release = process.argv.includes('--release');
  try {
    if (!process.argv.includes('--stills')) console.log('live demos:', await buildLive({ release }), 'bytes');
    if (release || process.argv.includes('--stills')) (await drawStills(), console.log('stills drawn'));
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
