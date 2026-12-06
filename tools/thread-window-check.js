/**
 * Dev check: which rows of a conversation are drawn.
 *
 * The rule is pure, so it is driven here without a thread, a store or a
 * window. The cases that need a real thread are added by the tasks that
 * change it.
 *
 * Run with `npm run check:threadwindow`.
 */
const path = require('path');
const { pathToFileURL } = require('url');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;

async function main() {
  const W = await import(js('thread-window.js'));
  const cases = [];
  const add = (name, fn) => {
    let ok = false;
    let detail = '';
    try {
      const r = fn();
      ok = r === true;
      if (r !== true) detail = String(r);
    } catch (e) {
      ok = false;
      detail = e.message;
    }
    cases.push([name, ok, detail]);
  };

  await add('the window keeps rows above the reader', () =>
    W.windowRange(10000, 5000, 5020).start === 4750
    || ('start was ' + W.windowRange(10000, 5000, 5020).start));

  await add('the window keeps rows below the reader', () =>
    W.windowRange(10000, 5000, 5020).end === 5171
    || ('end was ' + W.windowRange(10000, 5000, 5020).end));

  await add('the window covers the reader and both halves', () => {
    const range = W.windowRange(10000, 5000, 5020);
    return (range.end - range.start) === (5020 - 5000 + 1) + W.WINDOW_ABOVE + W.WINDOW_BELOW
      || ('size was ' + (range.end - range.start));
  });

  await add('the window never runs past the start', () =>
    W.windowRange(10000, 10, 20).start === 0
    || ('start was ' + W.windowRange(10000, 10, 20).start));

  await add('the window never runs past the end', () =>
    W.windowRange(10000, 9990, 9999).end === 10000
    || ('end was ' + W.windowRange(10000, 9990, 9999).end));

  await add('CONTROL: an empty conversation draws nothing', () => {
    const range = W.windowRange(0, 0, 0);
    return (range.start === 0 && range.end === 0) || ('got ' + JSON.stringify(range));
  });

  await add('a window that already matches does not move', () => {
    const wanted = W.windowRange(10000, 5000, 5020);
    return W.shouldMoveWindow(wanted, wanted, 5000, 5020) === false || 'it moved anyway';
  });

  await add('a window that already matches does not move at the top edge', () => {
    // The reader is within the margin of the top of the window, so the edge
    // tests on their own would move it. Only the "already matches" rule stops
    // that, which is what makes that rule load-bearing.
    const wanted = W.windowRange(10000, 50, 70);
    return W.shouldMoveWindow(wanted, wanted, 50, 70) === false || 'it moved anyway';
  });

  await add('the window moves when the reader nears its top edge', () => {
    const current = { start: 4750, end: 5171 };
    const wanted = W.windowRange(10000, 4800, 4820);
    return W.shouldMoveWindow(current, wanted, 4800, 4820) === true || 'it stayed put';
  });

  await add('the window moves when the reader nears its bottom edge', () => {
    const current = { start: 4750, end: 5171 };
    const wanted = W.windowRange(10000, 5150, 5160);
    return W.shouldMoveWindow(current, wanted, 5150, 5160) === true || 'it stayed put';
  });

  await add('the window moves when it has grown well past the rule', () => {
    const current = { start: 0, end: 900 };
    const wanted = W.windowRange(10000, 500, 520);
    return W.shouldMoveWindow(current, wanted, 500, 520) === true || 'it stayed put';
  });

  await add('CONTROL: nothing drawn yet always moves', () =>
    W.shouldMoveWindow(null, W.windowRange(10, 0, 0), 0, 0) === true || 'it stayed put');

  let failed = 0;
  for (const [name, ok, detail] of cases) {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${ok || !detail ? '' : `  [${detail}]`}`);
  }
  console.log(`\n${cases.length - failed}/${cases.length} checks passed`);
  process.exit(failed ? 1 : 0);
}

main().catch((err) => {
  console.error('failed:', err.message);
  process.exit(1);
});
