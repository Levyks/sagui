// What loading a page does not show: a tree answers to the mouse and the keyboard, the
// theme changes while a demo runs, and what is redrawn in part looks as if drawn whole.
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

export async function behaviour(tab, root, scale) {
  const problems = [];
  const expect = (ok, text) => ok || problems.push(`${text}, at ${scale * 100}%`);
  await tab.send('Emulation.setDeviceMetricsOverride', { width: 1360, height: 900, deviceScaleFactor: scale, mobile: false });
  await tab.open(new URL('components/tree/', root).href);
  await tab.run(`(async () => {
    const host = document.querySelector('[data-live]');
    for (let i = 0; i < 400 && host.dataset.state !== 'live'; i++) await new Promise((r) => setTimeout(r, 25));
    window.canvas = host.querySelector('canvas');
    // Read through a copy, so that reading does not change how the canvas is drawn.
    window.pixels = () => {
      const copy = Object.assign(document.createElement('canvas'), { width: canvas.width, height: canvas.height });
      const context = copy.getContext('2d', { willReadFrequently: true });
      context.drawImage(canvas, 0, 0);
      return context.getImageData(0, 0, copy.width, copy.height).data;
    };
    window.differs = (a, b) => { let most = a.length === b.length ? 0 : 255; for (let i = 0; i < a.length && most < 255; i++) most = Math.max(most, Math.abs(a[i] - b[i])); return most; };
    window.before = pixels();
  })()`);
  if (!(await tab.run('!!window.canvas'))) return ['the tree did not start'];
  await pause(400);
  await tab.run('window.before = pixels(), 1');

  const changed = async () => (await tab.run('differs(before, window.before = pixels())')) > 2;
  // A resize draws everything again. Edges may round differently by a step under a clip.
  const asWhole = async (when) => {
    await tab.run(`window.part = pixels(), canvas.parentElement.style.width = canvas.clientWidth - 1 + 'px', 1`);
    await pause(250);
    await tab.run(`canvas.parentElement.style.width = '', 1`);
    await pause(250);
    const most = await tab.run('differs(part, window.before = pixels())');
    expect(most <= 2, `${when}: a partial redraw differs from a whole one by ${most}`);
  };
  const [x, y] = await tab.run(`(() => { const r = canvas.getBoundingClientRect(); return [r.x, r.y]; })()`);
  const mouse = async (type, dx, dy) => tab.send('Input.dispatchMouseEvent', { type, x: x + dx, y: y + dy, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 });
  const key = async (name, code) => {
    for (const type of ['rawKeyDown', 'keyUp']) await tab.send('Input.dispatchKeyEvent', { type, key: name, code: name === ' ' ? 'Space' : name, windowsVirtualKeyCode: code });
    await pause(250);
  };

  // The box of the first row, below the filter.
  await mouse('mousePressed', 68, 92);
  await mouse('mouseReleased', 68, 92);
  await pause(300);
  expect(await changed(), 'clicking a box of the tree changed nothing');
  await asWhole('after a click');
  await mouse('mouseMoved', 120, 156);
  await pause(300);
  expect(await changed(), 'a row of the tree does not answer to the pointer');
  await asWhole('under the pointer');
  // Down to the second row, whose box Space clears, and which Left closes.
  await key('ArrowDown', 40);
  await tab.run('window.before = pixels(), 1');
  await key(' ', 32);
  expect(await changed(), 'the space bar does not change a box of the tree');
  await key('ArrowLeft', 37);
  expect(await changed(), 'the left arrow does not close a branch');
  await asWhole('after the keyboard');

  await tab.run(`document.getElementById('theme').click(), 1`);
  await pause(400);
  expect(await changed(), 'changing the theme did not change a running demo');
  await asWhole('after changing the theme');
  await pause(300);
  expect(!(await changed()), 'a demo at rest keeps changing');
  return [...problems, ...tab.problems];
}
