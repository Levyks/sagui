// What a finger does on a phone: the open menu scrolls with the page, and what a demo
// drags follows the first finger, while any other movement scrolls the page.
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

export async function fingers(tab, root) {
  const problems = [];
  const expect = (ok, text) => ok || problems.push(text);
  await tab.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
  await tab.send('Emulation.setTouchEmulationEnabled', { enabled: true });
  const touch = (type, x, y) => tab.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }] });
  const drag = async (x, y, dx, dy, hold = 0) => {
    await touch('touchStart', x, y);
    await pause(hold);
    for (let i = 1; i <= 10; i++) {
      await touch('touchMove', x + (dx * i) / 10, y + (dy * i) / 10);
      await pause(16);
    }
    await touch('touchEnd');
    await pause(400);
  };

  await tab.open(new URL('guides/more-crates/', root).href);
  await tab.run(`document.querySelector('.side').open = true, 1`);
  await pause(200);
  await drag(150, 700, 0, -300);
  expect((await tab.run('scrollY')) > 200, 'a finger on the open menu does not scroll the page');

  // Drags on a demo that nobody has touched before. Tells how often the browser took the
  // finger away, how far the page scrolled, and whether the demo looks different.
  const demo = async (path, id, x, y, dx, dy, hold) => {
    await tab.open(new URL(path, root).href);
    const at = await tab.run(`(async () => {
      const wait = (ms) => new Promise((r) => setTimeout(r, ms));
      const host = document.querySelector('[data-live="${id}"]');
      host.scrollIntoView({ block: 'center', behavior: 'instant' });
      for (let i = 0; i < 400 && host.dataset.state !== 'live'; i++) await wait(25);
      await wait(400);
      host.scrollIntoView({ block: 'center', behavior: 'instant' });
      await wait(100);
      window.lost = 0;
      addEventListener('pointercancel', () => window.lost++, true);
      window.canvas = host.querySelector('canvas');
      window.from = scrollY;
      const r = canvas.getBoundingClientRect();
      return [r.x, r.y];
    })()`);
    await drag(at[0] + x, at[1] + y, dx, dy, hold);
    const [lost, by] = await tab.run('[window.lost, scrollY - window.from]');
    return { kept: lost === 0 && by === 0, by };
  };
  expect((await demo('components/slider/', 'sliders', 60, 60, 160, 0)).kept, 'a slider does not follow the first finger');
  expect((await demo('showcase/', 'equalizer', 200, 180, 90, 20)).kept, 'the curve of the equalizer does not follow a finger');
  expect((await demo('components/drag-and-drop/', 'board', 70, 75, 0, 200, 440)).kept, 'a card that was held is not dragged');
  expect((await demo('components/drag-and-drop/', 'board', 70, 175, 0, -150)).by > 60, 'the page does not scroll from a card');
  expect((await demo('components/slider/', 'sliders', 100, 60, 0, -150)).by > 60, 'the page does not scroll from a slider');
  expect((await demo('components/button/', 'button', 100, 60, 0, -150)).by > 60, 'the page does not scroll from a demo');
  // Safari asks whose the finger is at its first movement, however small, and does not
  // change its mind. Chrome waits longer, so such a movement is made by hand. Tells
  // whether the demo keeps the finger.
  const first = (x, y, dx, dy) => tab.run(`(async () => {
    const r = canvas.getBoundingClientRect(), wait = (ms) => new Promise((done) => setTimeout(done, ms));
    const send = (kind, x, y) => {
      const at = { identifier: 1, target: canvas, clientX: r.x + x, clientY: r.y + y };
      const pointer = { pointerId: 7, pointerType: 'touch', isPrimary: true, bubbles: true, cancelable: true, clientX: at.clientX, clientY: at.clientY };
      const touches = kind === 'end' ? [] : [new Touch(at)];
      canvas.dispatchEvent(new PointerEvent({ start: 'pointerdown', move: 'pointermove', end: 'pointerup' }[kind], { ...pointer, buttons: kind === 'end' ? 0 : 1 }));
      const event = new TouchEvent('touch' + kind, { touches, targetTouches: touches, changedTouches: [new Touch(at)], bubbles: true, cancelable: true });
      canvas.dispatchEvent(event);
      return event.defaultPrevented;
    };
    // Only a real finger can be captured.
    canvas.setPointerCapture = () => {};
    send('start', ${x}, ${y});
    const kept = send('move', ${x + dx}, ${y + dy});
    send('end', ${x + dx}, ${y + dy});
    await wait(700);
    return kept;
  })()`);
  await demo('components/slider/', 'sliders', 60, 200, 0, 0);
  expect(await first(100, 60, 2, 1), 'Safari would take a finger that slides from a slider');
  expect(!(await first(230, 60, 0, 2)), 'Safari could not scroll the page from beside the thumb of a slider');
  await demo('components/virtual/', 'virtual_items', 150, 5, 0, 0);
  expect(!(await first(150, 150, 0, 2)), 'Safari could not scroll the page back from the start of a list');
  expect(await first(150, 150, 0, -2), 'Safari would take a finger that scrolls a list');
  return [...problems, ...tab.problems];
}
