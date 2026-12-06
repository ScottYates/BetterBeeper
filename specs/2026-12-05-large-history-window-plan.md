# Large-history draw window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A conversation of any size draws only a window of rows around the reader, while every message stays in the store and in `history.db`.

**Architecture:** A pure module (`src/renderer/js/thread-window.js`) decides which rows are drawn; `thread.js` draws that slice, moves it as the reader scrolls, and puts the reader back with the viewport anchor it already has. A search reaches a hit anywhere in the conversation by reading the rows around its timestamp (`history:around`) and re-centring the window, instead of paging backwards from the newest message.

**Tech Stack:** Electron renderer (ES modules), Node `node:sqlite` message store, `ipcMain.handle` channels behind a `contextBridge` preload, checks run by `electron tools/run-check.js`.

## Global Constraints

- No window may ever appear on the desktop or take focus. Every Electron check runs through `electron tools/run-check.js` with `BrowserWindow({ show: false })` and `harnessGuard`. Never run an Electron check any other way.
- `npm run check:syntax` before any Electron check after editing JavaScript.
- All documentation and all code comments are pure ASCII: no em dash, no curly quotes, no ellipsis. `npm run check:ascii` must stay green, and it scans every markdown file under the repo root.
- Line endings: every file under `src/` and `tools/` is CRLF, and new files there are written CRLF. `package.json` is LF and must stay LF. `specs/` files are LF.
- Check helpers compare strictly against `true`; a case returns `true` or a reason string.
- Every new behaviour needs a repeatable `npm run check:*`, proven red when broken.
- Every new tool obeys `tools/window-safety-check.js`: `windowsHide: true` in the options object Node actually reads, with no argument after it.
- A red proof breaks rules in the source only, restores every file in a `finally`, verifies the restore by content hash, and handles SIGINT and SIGTERM. Never edit any file while a suite that mutates source is running.
- A mutation pattern must match exactly once. The red proofs try LF and CRLF and report `SKIP` otherwise, which is a hole and a non-zero exit.
- Commits: write the message to a file and use `git commit -F <file>`; add paths explicitly and never `git add -A`; remove the message file with `rm -- "<absolute path>"` as the only command in that call.
- Never delete anything you did not create, and never delete anything outside the working folder.
- Live-account probing stays read-only. Never send a message to any contact.
- Releases never install locally: `npm run release` is `node tools/release.js --skip-install`. Semver, and a GitHub Release after every push.
- `check:scrollanchorredproof` takes 45 to 60 minutes and the sweep's 900 s per-suite timeout can kill the npm wrapper and orphan it. Run it directly with `node tools/scroll-anchor-redproof.js`.

## File Structure

- `src/renderer/js/thread-window.js` (new) - the rule for which rows are drawn. Pure, no DOM, no imports, so a check can drive it directly.
- `src/renderer/js/thread.js` (modify) - draws the window, moves it on scroll, keeps the reader's place, pages the store at the top of the window, and re-centres on a timestamp.
- `src/renderer/js/thread-search.js` (modify) - `goTo()` asks the thread to centre on a hit instead of paging back to it.
- `src/main/message-store.js` (modify) - `around(chatID, ts, opts)`, a bounded read either side of a timestamp.
- `src/main/ipc.js` (modify) - the `history:around` channel.
- `src/preload/preload.js` and `src/renderer/js/api.js` (modify) - the bridge entry and its mirror.
- `tools/thread-window-check.js` (new) - the check.
- `tools/thread-window-redproof.js` (new) - the red proof.
- `package.json`, `README.md`, `HANDOFF-betterbeeper.md` (modify) - scripts and what they prove.

---

### Task 1: the window rule, and a check that drives it

**Files:**
- Create: `src/renderer/js/thread-window.js`
- Create: `tools/thread-window-check.js`
- Modify: `package.json`

**Interfaces:**
- Consumes: nothing.
- Produces: `WINDOW_ABOVE`, `WINDOW_BELOW`, `WINDOW_MARGIN` (numbers); `windowRange(total, first, last, above = WINDOW_ABOVE, below = WINDOW_BELOW)` returning `{ start, end }`; `shouldMoveWindow(current, wanted, first, last, margin = WINDOW_MARGIN)` returning a boolean.

- [ ] **Step 1: write the failing check**

Create `tools/thread-window-check.js` (CRLF):

```js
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
```

- [ ] **Step 2: run it and watch it fail**

Run: `electron tools/run-check.js tools/thread-window-check.js`
Expected: fails, because `src/renderer/js/thread-window.js` does not exist.

- [ ] **Step 3: write the module**

Create `src/renderer/js/thread-window.js` (CRLF):

```js
/**
 * Which rows of a conversation are drawn.
 *
 * A conversation can hold tens of thousands of messages. Drawing all of them
 * costs a rebuild of every row on every redraw and a layout read per row for
 * the reader's place, and a search could page twenty thousand rows into the
 * DOM to reach one hit. The store keeps every message; this decides how many
 * of them are on screen.
 *
 * The rule is pure so a check can drive it without a thread, a store or a
 * window, the same way the search rules can.
 */

/** Rows kept above the first visible one. */
export const WINDOW_ABOVE = 250;

/** Rows kept below the last visible one. */
export const WINDOW_BELOW = 150;

/** How close to an edge the reader may get before the window moves. */
export const WINDOW_MARGIN = 60;

/**
 * The rows to draw, given where the reader is.
 *
 * `first` and `last` are indices into the whole conversation and `total` is
 * its length. The range always contains both, and never more than the
 * conversation holds.
 *
 * `start` is inclusive and `end` is exclusive, so the caller draws
 * `all.slice(start, end)`.
 */
export function windowRange(total, first, last, above = WINDOW_ABOVE, below = WINDOW_BELOW) {
  const n = Math.max(0, Math.floor(Number(total) || 0));
  if (!n) return { start: 0, end: 0 };
  const top = Math.min(n - 1, Math.max(0, Math.floor(Number(first) || 0)));
  const bottom = Math.min(n - 1, Math.max(top, Math.floor(Number(last) || top)));
  return {
    start: Math.max(0, top - above),
    end: Math.min(n, bottom + below + 1),
  };
}

/**
 * True when the drawn range has to move.
 *
 * Moving the window redraws every drawn row, so it is only worth doing when
 * the reader is close enough to an edge that the next rows would run out, or
 * when the drawn range has grown well past the window the rule asks for.
 *
 * `nearBottom` compares the exclusive `end` with the last visible row, so it
 * is one row more generous than the rows actually below the reader. The
 * margin is a threshold, not a count.
 */
export function shouldMoveWindow(current, wanted, first, last, margin = WINDOW_MARGIN) {
  if (!current) return true;
  if (current.start === wanted.start && current.end === wanted.end) return false;
  const nearTop = Number(first) - current.start < margin;
  const nearBottom = current.end - Number(last) <= margin;
  const oversized = (current.end - current.start) - (wanted.end - wanted.start) > margin;
  return nearTop || nearBottom || oversized;
}
```

- [ ] **Step 4: run the check again**

Run: `npm run check:syntax --silent` then `electron tools/run-check.js tools/thread-window-check.js`
Expected: `12/12 checks passed`, exit 0.

- [ ] **Step 5: add the npm script**

In `package.json` (LF, do not reformat the file), add after `"check:threadsearchredproof"`:

```json
    "check:threadwindow": "electron tools/run-check.js tools/thread-window-check.js",
```

Run: `npm run check:threadwindow --silent`
Expected: `12/12 checks passed`.

- [ ] **Step 6: commit**

```bash
git add src/renderer/js/thread-window.js tools/thread-window-check.js package.json
git commit -F <message file>
```

Message: `feat(thread): the rule for which rows of a conversation are drawn`

---

### Task 2: the thread draws only the window

**Files:**
- Modify: `src/renderer/js/thread.js`
- Modify: `tools/thread-window-check.js`
- Modify: `tools/scroll-anchor-check.js`

**Interfaces:**
- Consumes: `windowRange`, `shouldMoveWindow`, `WINDOW_ABOVE`, `WINDOW_BELOW` from `./thread-window.js`.
- Produces: module state `drawn` (`{ start, end }`); internal `drawnWindow()` returning `{ all, messages }`; exported `threadWindow()` returning `{ start, end, total }`; exported `onMessageUpserted()`; exported `renderAll()`; exported `drawWindowOn(messageID, ts)` returning false when the message is not in the conversation; internal `visibleRange()` returning `{ first, last }` or `null`; internal `moveWindowIfNeeded()`.

- [ ] **Step 1: write the failing cases**

Add to `tools/thread-window-check.js` a harness half, following `tools/thread-search-check.js` exactly: build the harness page from `src/renderer/index.html` with the scripts stripped, `app.setPath('userData', ...)` to a temp profile, `harnessGuard(app, { label: 'check:threadwindow', ms: 120000 })`, `new BrowserWindow({ show: false })`, `win.loadFile(HARNESS)`, then `win.webContents.executeJavaScript(harness, true)` and parse the JSON cases. Keep the pure cases and concatenate the harness cases.

The harness body:

```js
async function body() {
  const W = await import(<thread-window.js>);
  const S = await import(<state.js>);
  const T = await import(<thread.js>);
  const envelope = (data) => ({ ok: true, data });
  const bubble = (i) => ({
    id: 'm' + i, chatID: 'c-big', accountID: 'a1', senderID: 'a2',
    senderName: 'Them', text: 'message ' + i, timestamp: 1000 + i,
    isSender: false, type: 'TEXT',
  });
  const BIG = Array.from({ length: 10000 }, (_, i) => bubble(i));
  // A second, short conversation. Its window already starts at 0, which is the
  // only state in which the thread asks the store for more.
  const SMALL = Array.from({ length: 300 }, (_, i) => ({
    ...bubble(i), id: 's' + i, chatID: 'c-small',
  }));
  let pageCalls = 0;

  window.beeper = {
    on: { searchResultsReveal: () => {} },
    chats: {
      list: async () => envelope([]), get: async () => envelope(null),
      patch: async () => envelope({}), markRead: async () => envelope(true),
      markUnread: async () => envelope(true), archive: async () => envelope(true),
      create: async () => envelope({}),
    },
    messages: {
      list: async () => envelope({ items: [], hasMore: false }),
      search: async () => envelope({ items: [] }),
      get: async () => envelope(null),
    },
    search: {
      resultsShow: async () => envelope(true),
      resultsState: async () => envelope(true),
      resultsClose: async () => envelope(true),
    },
    history: {
      open: async () => envelope({ messages: [], hasMore: true, complete: false }),
      page: async () => {
        pageCalls += 1;
        return envelope({ messages: [], hasMore: false, complete: true });
      },
      upsert: async () => envelope({ written: 1 }),
      search: async () => envelope([]),
      searchInChat: async () => envelope([]),
      status: async () => envelope({ messages: 0, chats: 0, bytes: 0 }),
      refresh: async () => envelope({ queued: true }),
      jobs: async () => envelope({ jobs: [] }),
    },
  };

  T.initThread();
  S.state.chats.set('c-big', {
    id: 'c-big', accountID: 'a1', title: 'A long conversation', type: 'single',
    participants: { items: [{ isSelf: true }, { isSelf: false }] },
  });
  S.state.accounts.push({ accountID: 'a1', user: { id: 'a1' } });
  S.upsertMessages('c-big', BIG);
  await T.openChat('c-big');
  await settle(200);

  const drawnRows = () => document.querySelectorAll('#message-list [data-message-id]').length;
  const maxRows = W.WINDOW_ABOVE + W.WINDOW_BELOW;
  // The rows the reader can see, so a bound can allow for them.
  const screenful = () => {
    const list = document.getElementById('message-list');
    const box = list.getBoundingClientRect();
    return [...list.querySelectorAll('[data-message-id]')].filter((row) => {
      const rect = row.getBoundingClientRect();
      return rect.bottom > box.top + 1 && rect.top < box.bottom;
    }).length;
  };
  // Once the window has moved, the drawn rows are the two halves the rule
  // keeps and the rows the reader can see, so a row count after a move is
  // bounded by maxDrawn() rather than by maxRows.
  const maxDrawn = () => maxRows + screenful();

  await add('a ten-thousand-message conversation draws at most the window', () =>
    (drawnRows() > 0 && drawnRows() <= maxRows) || ('drew ' + drawnRows()));

  await add('the newest message is drawn when the chat opens', () => {
    const rows = document.querySelectorAll('#message-list [data-message-id]');
    return rows[rows.length - 1].dataset.messageId === 'm9999' || 'the newest row is missing';
  });

  await add('CONTROL: the store still holds every message', () =>
    S.state.messages.get('c-big').length === 10000
    || ('state holds ' + S.state.messages.get('c-big').length));

  await add('the window is reported for a check to read', () => {
    const w = T.threadWindow();
    return (w.total === 10000 && w.end === 10000 && w.end - w.start <= maxRows)
      || ('got ' + JSON.stringify(w));
  });

  await add('scrolling to the top of the drawn window moves it up', async () => {
    const before = T.threadWindow().start;
    const list = document.getElementById('message-list');
    list.scrollTop = 0;
    list.dispatchEvent(new Event('scroll'));
    await settle(250);
    const after = T.threadWindow().start;
    return (after < before && drawnRows() <= maxRows)
      || ('before ' + before + ', after ' + after + ', drew ' + drawnRows());
  });

  await add('rows dropped above the reader leave them where they were', async () => {
    const list = document.getElementById('message-list');
    const top = list.getBoundingClientRect().top;
    const rows = [...list.querySelectorAll('[data-message-id]')];
    const visible = rows.find((row) => row.getBoundingClientRect().bottom > top + 1);
    const id = visible.dataset.messageId;
    const offset = visible.getBoundingClientRect().top - top;

    list.scrollTop = Math.max(0, list.scrollTop - 200);
    list.dispatchEvent(new Event('scroll'));
    await settle(250);

    const now = document.querySelector(`[data-message-id="${id}"]`);
    if (!now) return 'the message the reader was looking at is no longer drawn';
    const moved = Math.abs((now.getBoundingClientRect().top - top) - offset);
    return moved < 2 || ('it moved ' + moved.toFixed(1) + 'px');
  });

  await add('a message arriving in the conversation draws at most the window', async () => {
    // The other way the thread draws itself. A message that arrives while the
    // reader is further up must not rebuild ten thousand rows either.
    S.upsertMessages('c-big', [bubble(10000)]);
    T.onMessageUpserted();
    await settle(250);
    return (drawnRows() > 0 && drawnRows() <= maxRows
      && S.state.messages.get('c-big').length === 10001)
      || ('drew ' + drawnRows() + ', state holds '
        + S.state.messages.get('c-big').length);
  });

  await add('reaching the top of the drawn window pages the store', async () => {
    // A conversation short enough that the window already starts at 0. On the
    // long one the reader is a window away from the start, so this is the only
    // state in which the store is asked for more.
    S.state.chats.set('c-small', {
      id: 'c-small', accountID: 'a1', title: 'A short conversation', type: 'single',
      participants: { items: [{ isSelf: true }, { isSelf: false }] },
    });
    S.upsertMessages('c-small', SMALL);
    await T.openChat('c-small');
    await settle(250);
    const before = pageCalls;
    const list = document.getElementById('message-list');
    list.scrollTop = 0;
    list.dispatchEvent(new Event('scroll'));
    await settle(500);
    return (pageCalls > before && T.threadWindow().start === 0)
      || ('paged ' + (pageCalls - before) + ' times, start is '
        + T.threadWindow().start);
  });

  await add('a message arriving in front of the window drops none of its rows', async () => {
    await T.openChat('c-big');
    await settle(250);
    T.drawWindowOn('m5000');
    T.renderAll();
    await settle(200);
    const before = [...document.querySelectorAll('#message-list [data-message-id]')]
      .map((row) => row.dataset.messageId);
    // An older message lands in front of everything the window covers, so
    // every index after it moves along by one.
    S.upsertMessages('c-big', [{ ...bubble(0), id: 'm-older', timestamp: 900 }]);
    T.onMessageUpserted();
    await settle(200);
    const after = new Set([...document.querySelectorAll('#message-list [data-message-id]')]
      .map((row) => row.dataset.messageId));
    const lost = before.filter((id) => !after.has(id));
    return lost.length === 0 || ('dropped ' + lost.join(','));
  });

  await add('a message arriving inside the window drops none of its rows', async () => {
    await T.openChat('c-big');
    await settle(250);
    T.drawWindowOn('m5000');
    T.renderAll();
    await settle(200);
    const before = [...document.querySelectorAll('#message-list [data-message-id]')]
      .map((row) => row.dataset.messageId);
    // Between two drawn rows, so the rows after it move along by one.
    S.upsertMessages('c-big', [{ ...bubble(5000), id: 'm-inside', timestamp: 6000.5 }]);
    T.onMessageUpserted();
    await settle(200);
    const after = new Set([...document.querySelectorAll('#message-list [data-message-id]')]
      .map((row) => row.dataset.messageId));
    const lost = before.filter((id) => !after.has(id));
    return lost.length === 0 || ('dropped ' + lost.join(','));
  });

  await add('a message outside the drawn window can be drawn on', async () => {
    await T.openChat('c-big');
    await settle(250);
    const reached = T.drawWindowOn('m100');
    T.renderAll();
    await settle(200);
    const row = document.querySelector('[data-message-id="m100"]');
    // The window covers the reader's visible rows as well as the two halves
    // it keeps above and below them, so the bound is the halves plus a
    // screenful: maxDrawn(), not maxRows.
    return (reached === true && Boolean(row) && drawnRows() <= maxDrawn())
      || ('reached ' + reached + ', row ' + Boolean(row) + ', drew ' + drawnRows());
  });

  await add('CONTROL: a timestamp after every message is not drawn on', () =>
    T.drawWindowOn(null, Number.MAX_SAFE_INTEGER) === false
    || 'it claimed to reach a message that is not there');
}
```

- [ ] **Step 2: run it and watch it fail**

Run: `npm run check:syntax --silent` then `npm run check:threadwindow --silent`
Expected: the new cases FAIL (`threadWindow` is not exported, and ten thousand rows are drawn).

- [ ] **Step 3: draw only the window**

In `src/renderer/js/thread.js`:

Add the import beside the other renderer imports:

```js
import { windowRange, shouldMoveWindow, WINDOW_ABOVE, WINDOW_BELOW } from './thread-window.js';
```

Add the module state beside `const renderedNodes = new Map();`:

```js
// The rows of the conversation that are drawn. The store keeps every message;
// this is how many of them are in the DOM. See thread-window.js for the rule.
let drawn = { start: 0, end: 0 };
```

The thread draws itself in two places - `renderAll()` and `onMessageUpserted()` - so both of them draw the window. Add the rule once, beside `renderAll()`:

```js
/**
 * The rows to draw: the whole conversation, and the window of it.
 *
 * A reader at the bottom is following the newest messages, so the window
 * follows them too. Anywhere else the window stays where it was put, and only
 * the scroll handler moves it.
 */
function drawnWindow() {
  const all = renderableMessages(state.activeChatID);
  const total = all.length;
  if (atBottom) drawn = { start: Math.max(0, total - (WINDOW_ABOVE + WINDOW_BELOW)), end: total };
  else if (drawn.end > total) drawn = { start: Math.min(drawn.start, total), end: total };
  return { all, messages: all.slice(drawn.start, drawn.end) };
}
```

In `renderAll()`, replace the `if (hasMore) { ... }` block and the `const messages = renderableMessages(state.activeChatID);` line with:

```js
  const { all, messages } = drawnWindow();

  // Anything above the drawn window is reachable by scrolling, whether it is
  // in memory or still in the store.
  if (drawn.start > 0 || hasMore) {
    listEl.append(
      el('div', {
        class: 'search-loading',
        text: 'Scroll up for earlier messages',
      }),
    );
  }
```

Leave the rest of `renderAll()` as it is: it already loops over `messages`, fills `renderedNodes`, calls `applyThreadSearchHighlights()` and restores the anchor. Its last line becomes `lastThreadSignature = threadSignature(all);` - the signature still covers the whole conversation here, and Task 5 narrows it.

In `onMessageUpserted()`:

- Change `function onMessageUpserted() {` to `export function onMessageUpserted() {`, so a check can drive the other draw path.
- Replace `const messages = renderableMessages(state.activeChatID);` with `const { all, messages } = drawnWindow();`.
- Change `const signature = threadSignature(messages);` to `const signature = threadSignature(all);`, for the same reason as `renderAll()`.
- Change the hint condition `if (hasMore) {` to `if (drawn.start > 0 || hasMore) {`.

The rebuild below it already loops over `messages`, so it now draws the window without any other change.

`renderAll()` and `drawWindowOn()` are exported as well, so a check can put the window on a message and draw it. `drawWindowOn()` returns false when the message is not in the conversation: it does not fall back to the newest message, because a caller told the window reached a timestamp it never reached would scroll the reader somewhere they did not ask for.

Add beside `captureViewportAnchor()`:

```js
/**
 * The first and last row the reader can see, as indices into the whole
 * conversation.
 *
 * Only the drawn rows are measured, so the cost is the window rather than the
 * conversation. That is the whole point: the old walk measured every row of a
 * ten-thousand-message chat on every redraw.
 */
function visibleRange() {
  const listEl = $('#message-list');
  if (!listEl) return null;
  const box = listEl.getBoundingClientRect();
  const rows = [...listEl.querySelectorAll('[data-message-id]')];
  let first = -1;
  let last = -1;
  for (let i = 0; i < rows.length; i += 1) {
    const rect = rows[i].getBoundingClientRect();
    if (first === -1 && rect.bottom > box.top + 1) first = i;
    if (rect.top < box.bottom) last = i;
  }
  if (first === -1) return null;
  return { first: drawn.start + first, last: drawn.start + last };
}

/**
 * Move the drawn window when the reader has reached an edge of it.
 *
 * This is what keeps a long conversation cheap: rows far above and below the
 * reader are dropped, and the rows just out of reach are drawn before the
 * reader gets to them. The reader's place survives because renderAll() puts
 * the anchor message back at the same offset.
 */
function moveWindowIfNeeded() {
  const total = renderableMessages(state.activeChatID).length;
  const visible = visibleRange();
  if (!visible) return;
  const wanted = windowRange(total, visible.first, visible.last);
  if (!shouldMoveWindow(drawn, wanted, visible.first, visible.last)) return;
  drawn = wanted;
  renderAll();
}

/** What the thread is drawing, for a check to read. */
export function threadWindow() {
  return {
    start: drawn.start,
    end: drawn.end,
    total: renderableMessages(state.activeChatID).length,
  };
}
```

In the scroll listener (`messageList.addEventListener('scroll', ...)`), call `moveWindowIfNeeded();` after `maybeLoadOlder(state.activeChatID);`.

Change the `maybeLoadOlder` guard from `if (messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();` to:

```js
    if (drawn.start === 0 && messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();
```

In `openChat()`, beside `hasMore = false;`, add:

```js
  drawn = { start: 0, end: 0 };
```

- [ ] **Step 4: run the check**

Run: `npm run check:syntax --silent` then `npm run check:threadwindow --silent`
Expected: all cases PASS. The paging case reads `pageCalls`, which counts the stubbed `history.page`; the stubbed `history.open` already answers `hasMore: true`, so the short conversation offers scroll-back.

- [ ] **Step 5: re-point the reconnect case in `tools/scroll-anchor-check.js`**

The case `a reconnect that brings earlier history back leaves the reader where they were` asserts `hintWasGone && Boolean(hint()) && samePlace(...) && !atBottomNow()`. Its premise - no hint on screen before the reconnect - only held when every message was drawn; under the window the hint is on screen whenever there is anything above the window. Keep the case's name, the substance of its comment and its assertion, and make the premise true: before the reconnect the reader is at the top of the conversation, the window starts at 0, and the store holds nothing older, so no hint is drawn; the reconnect then brings earlier history back, so the hint appears above the reader and must not shift them.

Then prove the case still bites: break `onMessageUpserted()`'s anchor line (`const anchor = stick ? null : currentViewportAnchor();` to `const anchor = null;`), run `npm run check:scrollanchor --silent`, expect that case to FAIL, restore the file in a `finally` and verify the restore by content hash. `tools/scroll-anchor-redproof.js` names this case, so a case that no longer fails under that break would leave the proof with a hole.

- [ ] **Step 6: run the neighbouring checks**

Run: `npm run check:threadsearch --silent`, `npm run check:scrollanchor --silent`, `npm run check:threadopen --silent`, `npm run check:api --silent`
Expected: all green. `check:threadsearch` drives the real `thread.js`, so a window that broke the search wiring fails here.

- [ ] **Step 7: commit**

```bash
git add src/renderer/js/thread.js tools/thread-window-check.js tools/scroll-anchor-check.js
git commit -F <message file>
```

Message: `feat(thread): draw a window of rows, and move it as the reader scrolls`

---

### Task 3: read the rows around a timestamp

**Files:**
- Modify: `src/main/message-store.js`
- Modify: `src/main/ipc.js`
- Modify: `src/preload/preload.js`
- Modify: `src/renderer/js/api.js`
- Modify: `tools/thread-window-check.js`

**Interfaces:**
- Consumes: nothing from earlier tasks.
- Produces: `historyStore.around(chatID, ts, { before, after })` returning `{ messages, hasBefore, hasAfter }`; the `history:around` channel; `window.beeper.history.around(chatID, ts, opts)`; `api.history.around(chatID, ts, opts)`.

- [ ] **Step 1: write the failing cases**

Add to `tools/thread-window-check.js` a source-case block, the way `tools/thread-search-check.js` reads `preload.js`, `ipc.js` and `api.js` and compares the channel names:

```js
  const preloadSrc = fs.readFileSync(path.join(ROOT, 'src', 'preload', 'preload.js'), 'utf8');
  const ipcSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'ipc.js'), 'utf8');
  const apiSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'api.js'), 'utf8');

  const preloadChannel = (preloadSrc.match(/around: \(chatID, ts, opts\) => invoke\('([^']+)'/) || [])[1];
  const ipcChannel = (ipcSrc.match(/ipcMain\.handle\('([^']+)', handle\(async \(chatID, ts, opts\)/) || [])[1];

  const sourceCases = [
    ['the preload can ask for the rows around a timestamp',
      /around: \(chatID, ts, opts\) => invoke\('history:around'/.test(preloadSrc)],
    ['the main process has a handler for it',
      /ipcMain\.handle\('history:around'/.test(ipcSrc)],
    ['and the two sides are talking about the same channel',
      Boolean(preloadChannel) && preloadChannel === ipcChannel,
      `the preload listens on "${preloadChannel}", the main process handles "${ipcChannel}"`],
    ['the renderer mirror has it too',
      /around: \(chatID, ts, opts\) => window\.beeper\.history\.around\(/.test(apiSrc)],
  ].map(([name, ok, detail]) => [name, ok, detail || '']);
```

Then a main-process block that drives the real store against a database in a temp folder, so the read itself is proved rather than only its wiring:

```js
  // --- the store read itself, against a real database in a temp folder ----

  const os = require('os');
  const { openMessageStore } = require(path.join(ROOT, 'src', 'main', 'message-store.js'));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bb-window-store-'));
  const store = openMessageStore(dir);
  const stored = Array.from({ length: 500 }, (_, i) => ({
    id: 's' + i, chatID: 'c-store', timestamp: 1000 + i,
    senderID: 'a2', senderName: 'Them', text: 'row ' + i,
  }));
  store.upsertMessages('c-store', stored);

  const storeCases = [];
  const addStore = (name, fn) => {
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
    storeCases.push([name, ok, detail]);
  };

  addStore('the read around a timestamp returns the rows either side of it', () => {
    const ids = store.around('c-store', 1250, { before: 5, after: 5 }).messages.map((m) => m.id);
    return (ids.length === 10 && ids[0] === 's246' && ids[9] === 's255')
      || ('got ' + ids.join(','));
  });

  addStore('the read is bounded by the limits it was given', () =>
    store.around('c-store', 1250, { before: 2, after: 3 }).messages.length === 5
    || ('got ' + store.around('c-store', 1250, { before: 2, after: 3 }).messages.length));

  addStore('the read says whether anything older or newer exists', () => {
    const middle = store.around('c-store', 1250, { before: 5, after: 5 });
    const top = store.around('c-store', 1000, { before: 5, after: 5 });
    const bottom = store.around('c-store', 1499, { before: 5, after: 5 });
    return (middle.hasBefore === true && middle.hasAfter === true
      && top.hasBefore === false && bottom.hasAfter === false)
      || ('middle ' + JSON.stringify(middle) + ' top ' + JSON.stringify(top));
  });

  addStore('CONTROL: the store still holds every message it was given', () =>
    store.chatStatus('c-store').count === 500
    || ('holds ' + store.chatStatus('c-store').count));

  store.close();
```

Concatenate `sourceCases` and `storeCases` onto the harness cases before printing.

- [ ] **Step 2: run it and watch it fail**

Run: `npm run check:threadwindow --silent`
Expected: the four new cases FAIL.

- [ ] **Step 3: write the store read**

In `src/main/message-store.js`, inside the `store` object after `pageWithMore`:

```js
    /**
     * The messages either side of a timestamp, oldest first.
     *
     * A search can land anywhere in a conversation of tens of thousands of
     * messages, and paging backwards from the newest one to get there reads
     * thousands of rows into memory. (chatID, ts, id) is indexed, so this is
     * two range reads instead of a walk.
     *
     * One extra row is fetched on each side and dropped, so `hasBefore` and
     * `hasAfter` are exact rather than guessed from a full page.
     */
    around(chatID, ts, { before = 100, after = 100 } = {}) {
      const target = Number(ts);
      if (!chatID || !Number.isFinite(target)) {
        return { messages: [], hasBefore: false, hasAfter: false };
      }
      const takeOlder = Math.max(1, before) + 1;
      const takeNewer = Math.max(1, after) + 1;

      const older = db.prepare(`
        SELECT payload FROM messages
         WHERE chatID = ? AND gone = 0 AND ts <= ?
         ORDER BY ts DESC, id DESC
         LIMIT ?
      `).all(chatID, target, takeOlder);

      const newer = db.prepare(`
        SELECT payload FROM messages
         WHERE chatID = ? AND gone = 0 AND ts > ?
         ORDER BY ts ASC, id ASC
         LIMIT ?
      `).all(chatID, target, takeNewer);

      return {
        messages: [
          ...older.slice(0, before).reverse().map((row) => safeParse(row.payload)),
          ...newer.slice(0, after).map((row) => safeParse(row.payload)),
        ],
        hasBefore: older.length > before,
        hasAfter: newer.length > after,
      };
    },
```

- [ ] **Step 4: add the channel, the bridge entry and the mirror**

In `src/main/ipc.js`, after the `history:page` handler:

```js
  // The rows either side of a timestamp, so a search can be put on a hit
  // without reading the whole conversation back to it.
  ipcMain.handle('history:around', handle(async (chatID, ts, opts) => {
    if (!chatID) return ok({ messages: [], hasBefore: false, hasAfter: false });
    return ok(historyStore.around(chatID, ts, opts || {}));
  }));
```

In `src/preload/preload.js`, in the `history` block after `searchInChat`:

```js
    around: (chatID, ts, opts) => invoke('history:around', chatID, ts, opts),
```

In `src/renderer/js/api.js`, in the `history` block after `searchInChat`:

```js
    around: (chatID, ts, opts) => window.beeper.history.around(chatID, ts, opts),
```

- [ ] **Step 5: run the checks**

Run: `npm run check:syntax --silent`, then `npm run check:threadwindow --silent`, then `npm run check:api --silent`
Expected: all green, and `check:api` still reports the same surface it did before plus the new entry.

- [ ] **Step 6: commit**

```bash
git add src/main/message-store.js src/main/ipc.js src/preload/preload.js src/renderer/js/api.js tools/thread-window-check.js
git commit -F <message file>
```

Message: `feat(history): read the rows around a timestamp instead of walking back to it`

---

### Task 4: a search hit re-centres the window

**Files:**
- Modify: `src/renderer/js/thread.js`
- Modify: `src/renderer/js/thread-search.js`
- Modify: `tools/thread-window-check.js`

**Interfaces:**
- Consumes: `api.history.around` from Task 3; `WINDOW_ABOVE`, `WINDOW_BELOW` from Task 1; `drawWindowOn()`, `renderAll()` and `drawn` from Task 2.
- Produces: exported `centreOn(targetTs)` returning a boolean - true when the window was put on the timestamp, false when the conversation does not hold it; the `deps.centreOn` entry handed to `initThreadSearch`; `loadHistoryUntil` removed.

- [ ] **Step 1: write the failing cases**

Add to the harness body of `tools/thread-window-check.js`, after the existing cases. The last Task 2 cases left `c-big` open, and opening it again is harmless, so the long conversation is opened first anyway:

```js
  await T.openChat('c-big');
  await settle(250);

  await add('a hit further back than the drawn window is reached', async () => {
    order.length = 0;
    const field = document.getElementById('thread-search-input');
    document.getElementById('btn-thread-search').click();
    field.value = 'message 100';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    await settle(500);
    const row = document.querySelector('[data-message-id="m100"]');
    const marks = document.querySelectorAll('#message-list mark.ts-hit').length;
    return (Boolean(row) && marks > 0) || ('row ' + Boolean(row) + ', marks ' + marks);
  });

  await add('the results window is asked for before the thread is moved', () =>
    (order[0] === 'show' && order.includes('around'))
    || ('order was ' + order.join(',')));

  await add('CONTROL: reaching it did not draw the whole conversation', () =>
    drawnRows() <= maxRows || ('drew ' + drawnRows()));

  await add('a hit the renderer does not hold is read from the store and drawn', async () => {
    // A second conversation whose renderer holds only its newest messages. The
    // hit is far behind them, so the only way it can be drawn is the bounded
    // read around its timestamp. The long conversation above cannot show this:
    // its harness seeds every message into the renderer.
    S.state.chats.set('c-far', {
      id: 'c-far', accountID: 'a1', title: 'A conversation the renderer only partly holds',
      type: 'single', participants: { items: [{ isSelf: true }, { isSelf: false }] },
    });
    S.upsertMessages('c-far', FAR_TAIL);
    await T.openChat('c-far');
    await settle(250);
    order.length = 0;
    const field = document.getElementById('thread-search-input');
    document.getElementById('btn-thread-search').click();
    field.value = 'far hit';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    await settle(600);
    const row = document.querySelector('[data-message-id="f100"]');
    const held = S.state.messages.get('c-far').some((m) => m.id === 'f100');
    return (Boolean(row) && held && order.includes('around'))
      || ('row ' + Boolean(row) + ', in state ' + held + ', order ' + order.join(','));
  });
```

Three stub changes come with those cases, all in the `window.beeper` block of the harness:

```js
  const order = [];
```

- `search.resultsShow` becomes `async (payload) => { order.push('show'); shown.push(payload); return envelope(true); }`, with `const shown = [];` beside `order`.
- `history.around` is added, and answers per chat:

```js
      around: async (chatID, ts, opts) => {
        order.push('around');
        const before = opts?.before ?? 100;
        const after = opts?.after ?? 100;
        const source = chatID === 'c-far' ? FAR_HEAD : BIG;
        return envelope({
          messages: source.filter((m) => m.timestamp >= ts - before && m.timestamp <= ts + after),
          hasBefore: true,
          hasAfter: true,
        });
      },
```

- `history.searchInChat` answers per chat: `c-big` gets `[{ chatID: 'c-big', id: 'm100', text: 'message 100', ts: 1100, senderID: 'a2', senderName: 'Them' }]` and `c-far` gets `[{ chatID: 'c-far', id: 'f100', text: 'far hit', ts: 1100, senderID: 'a2', senderName: 'Them' }]`.

Beside `SMALL` in the harness body, the two lists the new case needs:

```js
  // The messages only the store holds, and the newest ones the renderer holds,
  // of a conversation whose hit is far behind what the renderer has.
  const FAR_HEAD = Array.from({ length: 150 }, (_, i) => ({
    ...bubble(i), id: 'f' + i, chatID: 'c-far',
  }));
  const FAR_TAIL = Array.from({ length: 300 }, (_, i) => ({
    ...bubble(i), id: 'f' + (700 + i), chatID: 'c-far', timestamp: 1000 + 700 + i,
  }));
```

The order case is the search window itself: on a long conversation the move reads from the store, and the list of matches must not wait behind it. The far case is the bounded read itself: it fails when `centreOn()` does not put the rows it read into the renderer.

- [ ] **Step 2: run it and watch it fail**

Run: `npm run check:threadwindow --silent`
Expected: "a hit further back than the drawn window is reached" and "the results window is asked for before the thread is moved" both FAIL.

- [ ] **Step 3: replace the page-until loop with a centred read**

In `src/renderer/js/thread.js`, delete `loadHistoryUntil()` and add:

```js
/**
 * Put the drawn window on a timestamp, reading only the rows around it.
 *
 * A search can land anywhere in a conversation of tens of thousands of
 * messages. Paging backwards from the newest message to get there read
 * thousands of rows into memory and drew every one of them; this reads the
 * neighbourhood of the timestamp and moves the window onto it.
 *
 * The reader is being put on a message on purpose, so their old place is not
 * preserved: the caller scrolls to the row afterwards.
 *
 * Returns true when the window was moved onto the timestamp.
 */
export async function centreOn(targetTs) {
  const chatID = state.activeChatID;
  if (!chatID) return false;

  const result = await call(
    () => api.history.around(chatID, targetTs, { before: WINDOW_ABOVE, after: WINDOW_BELOW }),
    { context: 'older messages' },
  );
  if (!result || state.activeChatID !== chatID) return false;

  upsertMessages(chatID, result.messages || []);
  // The window is put on the timestamp by the rule Task 2 built, so its edges
  // follow their own messages when anything else arrives. It says so when the
  // timestamp is not in the conversation at all: a window put on the newest
  // message would answer a question nobody asked.
  if (!drawWindowOn(null, Number(targetTs))) return false;
  viewportAnchor = null;
  renderAll();
  return true;
}
```

Replace both callers:

- In `initThreadSearch({...})` change `loadHistoryUntil: (ts) => loadHistoryUntil(ts),` to `centreOn: (ts) => centreOn(ts),`.
- In `focusMessageOnOpen()` (the `if (!node && ts)` branch) change `await loadHistoryUntil(ts);` to `await centreOn(ts);` and drop the `renderAll();` that follows it - `centreOn()` draws the thread itself. Keep the `state.activeChatID !== chatID` guard that is between them.

In `src/renderer/js/thread-search.js`:

- Change the default dep `loadHistoryUntil: async () => false,` to `centreOn: async () => false,`.
- In `goTo()`, replace the `else if (!node) { await deps.loadHistoryUntil(hit.ts); deps.renderAll(); node = ...; }` branch with:

```js
  } else if (!node) {
    // The hit is in the store but not in the drawn window, so the window is
    // moved onto it rather than the conversation being paged back to it.
    await deps.centreOn(hit.ts);
    node = document.querySelector(`[data-message-id="${CSS.escape(hit.id)}"]`);
  }
```

- Leave the note and `reportState(hit.id)` for a hit that still cannot be drawn.

In `runSearch()`, hand the hits over before moving the thread. The two lines at the end become:

```js
  applyThreadSearchHighlights();
  // The list of matches is handed over before the thread is moved onto one of
  // them. Moving the thread reads from the store, and on a long conversation
  // the reader should not wait for that to see what was found.
  showResults();
  if (hits.length) await goTo(0);
```

`showResults()` reads `currentHitID()`, which is already set above it, so the list opens on the same hit the counter shows.

- [ ] **Step 4: run the checks**

Run: `npm run check:syntax --silent`, then `npm run check:threadwindow --silent`, then `npm run check:threadsearch --silent`, then `npm run check:searchresults --silent`
Expected: all green. `check:threadsearch` stubs `deps`, so give its default dep the new name and keep every case that drives `goTo` green.

- [ ] **Step 5: commit**

```bash
git add src/renderer/js/thread.js src/renderer/js/thread-search.js tools/thread-window-check.js tools/thread-search-check.js
git commit -F <message file>
```

Message: `feat(search): a hit re-centres the drawn window instead of paging back to it`

---

### Task 5: compute the filtered list and the signature once, over the window

**Files:**
- Modify: `src/renderer/js/thread.js`
- Modify: `tools/thread-window-check.js`

**Interfaces:**
- Consumes: `drawn` and `drawnWindow()` from Task 2.
- Produces: every signature computed over the drawn slice - in `renderAll()`, `onMessageUpserted()`, `markEditing()` and `markNotEditable()`.

- [ ] **Step 1: write the failing case**

Add to the harness body, after the Task 4 cases:

```js
  await add('a change outside the drawn window does not redraw', async () => {
    await T.openChat('c-big');
    await settle(250);
    const before = document.querySelector('#message-list [data-message-id]');
    // A message far above the window, edited where it lies. The rows on
    // screen are the same rows, so nothing has to be drawn again.
    const far = S.state.messages.get('c-big')[0];
    far.text = 'edited far above the window';
    T.onMessageUpserted();
    await settle(150);
    const after = document.querySelector('#message-list [data-message-id]');
    return (before !== null && before === after)
      || 'the thread redrew for a change nobody can see';
  });
```

The comparison is of the elements themselves, not of their ids: a redraw replaces every row with a new element carrying the same id.

Add a second case after it, named exactly `a quoted message edited outside the window redraws the quote`. The body is written against the harness as it stands, and it must do all of this:

- open `c-big` and settle, so the window sits on the newest rows;
- pick a drawn row as the reply and the oldest message in `state.messages.get('c-big')` as the message it quotes, and return `the quoted message is inside the drawn window, so the case proves nothing` when that message's row is in the document;
- give the reply a `linkedMessageID` naming the quoted message, call `onMessageUpserted()`, read `#message-list .reply-quote` and require it to carry the quoted message's text - `replyQuoteNode()` looks the message up by `message.chatID`, so the reply has to carry one;
- set the quoted message's `text` to `edited while it was quoted`, call `onMessageUpserted()` again, and require the quote on screen to carry the new text; otherwise return `the quote still shows the text the quoted message had before it was edited`.

- [ ] **Step 2: run it and watch it fail**

Run: `npm run check:threadwindow --silent`
Expected: the first case FAILS, because `onMessageUpserted()` signs the whole conversation, so an edit above the window redraws. The second case PASSES here, and that is correct: the whole-conversation signature covers the quoted message's text. It goes red the moment the signature is narrowed to the slice, which is what the second part in Step 3 is for.

- [ ] **Step 3: make the signature cover the window**

Three places, all in `src/renderer/js/thread.js`:

- In `onMessageUpserted()`, change `const signature = threadSignature(all);` to `const signature = threadSignature(messages);`.
- In `renderAll()`, change `lastThreadSignature = threadSignature(all);` to `lastThreadSignature = threadSignature(messages);`.
- In `markEditing()` and `markNotEditable()`, replace `threadSignature(renderableMessages(state.activeChatID))` with `threadSignature(drawnWindow().messages)`.

And one part inside `threadSignature()` itself: the scroll-up hint is drawn above the rows when `drawn.start > 0 || hasMore`, and it is not one of the rows, so signing the rows alone leaves it out. The store can learn that there is more behind the conversation while the rows on screen stay the same ones, and the hint has to appear anyway. Add `drawn.start > 0 || hasMore ? 'hint' : '',` to `parts`.

The reply quote is the other field `messageNode()` reads from outside the slice. `replyQuoteNode()` builds it from the store's copy of the message a reply quotes (`text`, `type`, `senderName`), and that message is normally older than the window; the signature signs only the link id. So a quoted message edited outside the window leaves stale text on screen: the signature over the slice does not change, and the rebuild is skipped. Add a second part, as one entry in the per-message parts array, written exactly as `      quotedSignature(m, lookups),`:

```js
// The message a reply quotes, as the quote on screen is built from it. One map
// of the conversation per chat per call: a find() per reply would cost
// O(drawn x conversation) on every event, and this task exists to make each
// event cheap.
function quotedSignature(message, lookups) {
  if (!message.linkedMessageID) return '';
  const list = state.messages.get(message.chatID) || [];
  let byID = lookups.get(message.chatID);
  if (!byID) {
    byID = new Map(list.map((m) => [m.id, m]));
    lookups.set(message.chatID, byID);
  }
  const original = byID.get(message.linkedMessageID);
  return original ? [original.text || '', original.type || '', original.senderName || ''].join('~') : '';
}
```

`lookups` is a `new Map()` created once per `threadSignature()` call, above the loop. The map is built from the same array `replyQuoteNode()` reads, and only when a message handed in carries a `linkedMessageID`.

Apart from those two parts, `threadSignature()` does not change. It takes the list it is handed, and every caller now hands it the drawn slice. The range is deliberately not added to `parts`: the slice already changes whenever the window moves, so the range would sign nothing the slice does not already carry.

- [ ] **Step 4: run the checks**

Run: `npm run check:syntax --silent`, then `npm run check:threadwindow --silent`, then `npm run check:threadsearch --silent`, then `npm run check:scrollanchor --silent`
Expected: all green.

- [ ] **Step 5: commit**

```bash
git add src/renderer/js/thread.js tools/thread-window-check.js
git commit -F <message file>
```

Message: `perf(thread): the signature covers the drawn window, not the conversation`

---

### Task 6: the red proof, the scripts and the docs

**Files:**
- Create: `tools/thread-window-redproof.js`
- Modify: `package.json`
- Modify: `README.md`
- Modify: `HANDOFF-betterbeeper.md`

**Interfaces:**
- Consumes: `check:threadwindow` and every source file the mutations touch.
- Produces: `npm run check:threadwindowredproof`.

- [ ] **Step 1: write the red proof**

Create `tools/thread-window-redproof.js` (CRLF), following `tools/thread-search-redproof.js` exactly for the harness: `FILES`, `hash`, `hashOf`, `replaceOnce` (trying LF and CRLF), `applyEdit`, `runCheck()` through `npm.cmd run check:threadwindow --silent`, `verdictFor`, the SIGINT and SIGTERM restore, the pattern pre-flight with `--dry-run`, the baseline gate, the mutation loop with a `finally` restore verified by hash, and the holes report.

`FILES`:

```js
const FILES = {
  window: path.join(ROOT, 'src', 'renderer', 'js', 'thread-window.js'),
  thread: path.join(ROOT, 'src', 'renderer', 'js', 'thread.js'),
  search: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  store: path.join(ROOT, 'src', 'main', 'message-store.js'),
};
```

`MUTATIONS`:

```js
const MUTATIONS = [
  {
    what: 'the window keeps no rows above the reader',
    file: 'window',
    from: '    start: Math.max(0, top - above),',
    to: '    start: top,',
    expect: 'the window keeps rows above the reader',
  },
  {
    what: 'a window that already matches still moves',
    file: 'window',
    from: '  if (current.start === wanted.start && current.end === wanted.end) return false;\n',
    to: '',
    expect: 'a window that already matches does not move at the top edge',
  },
  {
    what: 'the thread draws the whole conversation',
    file: 'thread',
    from: '  return { all, messages: all.slice(drawn.start, drawn.end) };',
    to: '  return { all, messages: all };',
    expect: 'a ten-thousand-message conversation draws at most the window',
  },
  {
    what: 'the reader is not anchored when rows are dropped',
    file: 'thread',
    // The anchor line is written in onMessageUpserted() as well, so the anchor
    // carries the line that follows it in renderAll() only.
    from: '  const anchor = stick ? null : currentViewportAnchor();\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();',
    to: '  const anchor = null;\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();',
    expect: 'rows dropped above the reader leave them where they were',
  },
  {
    what: 'a message arriving in front of the window moves it off its messages',
    file: 'thread',
    // The id lookup that keeps the window's top edge on the message it was on.
    from: '      const at = all.findIndex((m) => m.id === drawnFrom);\n      if (at >= 0) drawn.start = at;\n',
    to: '',
    expect: 'the window still starts on the message it started at',
  },
  {
    what: 'a message outside the drawn window cannot be drawn on',
    file: 'thread',
    from: '  drawn = windowRange(all.length, at, at);',
    to: '  return false;',
    expect: 'a message outside the drawn window can be drawn on',
  },
  {
    what: 'a timestamp the conversation does not hold falls back to the newest message',
    file: 'thread',
    from: '  if (at < 0) return false;',
    to: '  if (at < 0) at = all.length - 1;',
    expect: 'CONTROL: a timestamp after every message is not drawn on',
  },
  {
    what: 'the store is never paged at the top of the drawn window',
    file: 'thread',
    from: '    if (drawn.start === 0 && messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();',
    to: '    if (false) loadOlder();',
    expect: 'reaching the top of the drawn window pages the store',
  },
  {
    what: 'the signature covers the whole conversation',
    file: 'thread',
    from: '  const signature = threadSignature(messages);',
    to: '  const signature = threadSignature(all);',
    expect: 'a change outside the drawn window does not redraw',
  },
  {
    what: 'the signature does not cover the message a reply quotes',
    file: 'thread',
    // The one entry in the per-message parts array that signs the quoted
    // message, as Task 5 wrote it.
    from: '      quotedSignature(m, lookups),\n',
    to: '',
    expect: 'a quoted message edited outside the window redraws the quote',
  },
  {
    what: 'the results window waits for the thread to be moved',
    file: 'search',
    from: '  showResults();\n  if (hits.length) await goTo(0);',
    to: '  if (hits.length) await goTo(0);\n  showResults();',
    expect: 'the results window is asked for before the thread is moved',
  },
  {
    what: 'a hit further back is never centred on',
    file: 'search',
    from: '    await deps.centreOn(hit.ts);\n',
    to: '',
    expect: 'a hit further back than the drawn window is reached',
  },
  {
    what: 'the read around a timestamp returns nothing',
    file: 'store',
    // The witness is the renderer-facing case again.
    //
    // The harness stub for history.around used to answer every conversation
    // from its own list, so "a hit the renderer does not hold is read from
    // the store and drawn" never reached this file: with the read emptied it
    // stayed green and the proof reported a hole. The stub now passes c-far
    // through the real bridge - the real preload entry, the real handler in
    // the main process and the store the check opened - so that case reaches
    // this file too. With the read emptied the hit is never fetched, so it
    // is never drawn and the case goes red.
    from: '          ...older.slice(0, before).reverse().map((row) => safeParse(row.payload)),\n'
      + '          ...newer.slice(0, after).map((row) => safeParse(row.payload)),',
    to: '          ...[],\n          ...[],',
    expect: 'a hit the renderer does not hold is read from the store and drawn',
  },
  {
    // Not a bug. The same comparison, bracketed.
    what: 'TOLERATED: the top edge is compared with brackets',
    file: 'window',
    from: '  const nearTop = Number(first) - current.start < margin;',
    to: '  const nearTop = (Number(first) - current.start) < margin;',
    expect: 'the window moves when the reader nears its top edge',
    expectGreen: true,
  },
];
```

Task 2 reshaped `renderAll()`, `drawnWindow()` and `onMessageUpserted()`, so read the source as it stands when this task runs and write every anchor against it. An anchor that does not match exactly once is a hole; correct the anchor, never loosen the mutation.

- [ ] **Step 2: check the patterns before running anything**

Run: `node tools/thread-window-redproof.js --dry-run`
Expected: `14 mutation patterns match the source exactly once`, exit 0. A `PATTERNS FAILED` line means an anchor does not match the file: read the file and correct the anchor, never loosen the mutation.

- [ ] **Step 3: run the proof**

Run: `node tools/thread-window-redproof.js`
Expected: `13/13 mutations caught by the check they were written for` and `1/1 neutral rewrites tolerated`, exit 0.

- [ ] **Step 4: add the script and the docs**

In `package.json`, after `"check:threadwindow"`:

```json
    "check:threadwindowredproof": "node tools/thread-window-redproof.js",
```

In `README.md`, after the `check:threadsearchredproof` line:

```
npm run check:threadwindow # a ten-thousand-message conversation draws a window of rows, and the reader keeps their place
npm run check:threadwindowredproof # each of those rules is load-bearing: break one in the source and its case goes red
```

In `HANDOFF-betterbeeper.md`, record what the window is, why the store keeps everything, and that a search re-centres rather than paging back.

- [ ] **Step 5: run the checks the docs must not break**

Run: `npm run check:ascii --silent`
Expected: `OK  no non-ASCII characters in documentation or comments.`

- [ ] **Step 6: commit**

```bash
git add tools/thread-window-redproof.js package.json README.md HANDOFF-betterbeeper.md
git commit -F <message file>
```

Message: `test(thread): the window rules are load-bearing, and the docs say what they prove`

---

### Task 7: the full sweep, the slow proof, and the final commit

**Files:**
- Modify: whatever the sweep forces.

**Interfaces:**
- Consumes: every task above.
- Produces: a green sweep on the branch tip.

Task 8 runs before this task, because the sweep has to cover the case it adds.

- [ ] **Step 1: what the task reviews parked, and the reconnect hint**

Eight things in `tools/thread-window-check.js`, all found by the task reviews:

- The store cases leave their temp folder behind. Remove it in a `finally`, the way `tools/history-check.js` does: `store.close()` and then `fs.rmSync(dir, { recursive: true, force: true })`. The folder is created by the check itself.
- `app.exit(0)` runs inside the harness group, before the source cases and the store cases and before any result is printed. Move the exit so it happens after the results are printed; a check that exits with no output is a silent green.
- The drawn-row bound in "a message outside the drawn window can be drawn on" is `maxDrawn()`, which is measured from the same DOM it bounds, and the case was intermittent before that change. Run `npm run check:threadwindow --silent` five times in a row and expect the same count every time.
- The case "CONTROL: reaching it did not draw the whole conversation" still bounds its row count at `maxRows`. Bound it with `maxDrawn()`, as the other post-move row-count cases do. This case is intermittently red at the branch tip - 2 of 12 runs measured in Task 8's fix round - and this is the fix for it.
- The harness window sets no `setWindowOpenHandler`, and `src/renderer/js/util.js` renders message links as `<a target="_blank">`. `util.js` is loaded by the harness, so activating a link would create a child window that shows. Deny it: `win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))`, and assert in the harness that the handler is set.
- The guard case "the harness cannot open a dialog or a browser" asserts only that some channel was faked and that `dialog:pickAttachment` is among them, so a fake list of three would pass. Make it assert that every channel in `OPENING_CHANNELS` was faked.
- The handler removal is regex-derived and requires the quote straight after the bracket, so a handler written with double quotes, a space or a template literal would stay live. Assert that the number of channels the removal matches equals the number of `ipcMain.handle(` occurrences in `src/main/ipc.js`, so a differently-quoted handler fails the check instead of staying live.
- `OPENING_CHANNELS` lists four channels, and two more open windows: `auth:connect` (`src/main/ipc.js:256` through `src/main/auth.js:196`) and `images:openViewer` (`src/main/ipc.js:442` through `src/main/main.js:379`). Add both. Removal covers them today, so this is accuracy rather than safety.

Then one item that may not stay inside the check file. The case `a reconnect that brings earlier history back leaves the reader where they were` in `tools/scroll-anchor-check.js` is red at the branch tip, and the failure is specific: `hint gone first true, hint back false`, with the row unmoved and the window unchanged (`{"start":0,"end":161}` before and after, total 1426 to 1427). The hint is drawn when `drawn.start > 0 || hasMore`, and here `drawn.start` is 0, so the hint depends on `hasMore` being true after `refreshActiveChat()` has loaded a page reporting `complete: false, hasMore: true`.

Work out which of these it is: the renderer's refresh path leaves `hasMore` stale; it sets `hasMore` after the redraw that would have drawn the hint; or the case's own timing is at fault. If it is the renderer, fix it there - a stale `hasMore` also stops the top-of-window paging guard (`if (drawn.start === 0 && messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();`), so older history would be unreachable after a reconnect. If it is the case, fix the case's premise. Do not weaken the assertion, do not drop `hintWasGone`, and do not add a longer wait to hide it: that assertion is the mechanism the window leans on.

- [ ] **Step 2: the fast suites**

Run every `check:*` script in `package.json` except `check:live`, `check:paste-live`, `check:imagecopy-live`, `check:sendrace`, `check:all` and `check:scrollanchorredproof`, in three batches through `node tools/run-all-checks.js`.

Expected: every suite green. `check:released` is expected red until a release exists; report it rather than fixing it.

- [ ] **Step 3: the slow scroll-anchor proof**

`tools/scroll-anchor-redproof.js` breaks rules by exact text, and Task 2 changed some of that text: the scroll-up hint condition in `onMessageUpserted()` is now `if (drawn.start > 0 || hasMore) {`, and `renderAll()` works the window out before it clears the list. Read the proof's `MUTATIONS` against the source as it stands and re-point every anchor that no longer matches exactly once. A mutation that reports SKIP is a hole and a non-zero exit: correct the anchor, never loosen the mutation, and do not change what a mutation breaks.

Run: `node tools/scroll-anchor-redproof.js`
Expected: exit 0, every mutation caught. This is the mechanism eviction leans on, so a red here blocks the work. It takes 45 to 60 minutes; do not run it through the sweep.

Then the second slow proof. Task 5 re-pointed two anchors in `tools/composer-edit-redproof.js` when the signature moved onto the drawn window, and that proof has never been run end to end, so its per-mutation expectations are unproven. Read its `MUTATIONS` against the source as it stands, re-point any anchor that no longer matches exactly once the way the paragraph above says, and run:

`node tools/composer-edit-redproof.js`

Expected: exit 0, every mutation caught. It is not wired to a `check:` script and stays that way; do not add it to `check:all`.

- [ ] **Step 4: the search window**

The results window never opening was caused by `runSearch()` awaiting the move onto the first hit before it handed the hits over, and on a long conversation that move read the whole conversation back. Task 4 hands the hits over first, so re-run `npm run check:searchresults --silent` and `npm run check:threadsearch --silent` to prove the feature and its wiring are intact. Do not claim the defect is fixed in the installed app: that is Scott's to confirm after a release.

- [ ] **Step 5: commit anything the sweep forced**

```bash
git add <the explicit paths the sweep changed>
git commit -F <message file>
```

Message: `fix(thread): what the sweep found`

---

### Task 8: the renderer reads the real store for a hit it does not hold

**Files:**
- Modify: `tools/thread-window-check.js`
- Modify, only if Step 3 re-points it: `tools/thread-window-redproof.js`

**Interfaces:**
- Consumes: the `history:around` channel in `src/main/ipc.js`, the preload entry and the `api.history.around` mirror from Task 3; `centreOn()` and `drawWindowOn()` from Tasks 2 and 4; the temporary store the check's own store cases already open.
- Produces: a case that proves the renderer's bounded read travels the real bridge to the real store and draws what comes back.

Task 6 could not use the case this task fixes as the witness for the store mutation: `tools/thread-window-check.js` stubs `window.beeper.history.around`, so the case only proves the stub was called. The store's own cases call the real store, so the two halves are each proven and their composition is not. This task closes that.

- [ ] **Step 1: make the read travel the real bridge for that one case**

The harness stubs `window.beeper.history.around` so the renderer cases do not need the main process. For the case named `a hit the renderer does not hold is read from the store and drawn`, the read has to travel the real path instead: the page calls `window.beeper.history.around`, which is the preload entry, which reaches the `history:around` handler in `src/main/ipc.js`, which calls `around()` on a real store the check opens itself. A hand-rolled copy of that path proves nothing, and a second stub proves nothing either.

Every other case keeps the stub it has. Do not remove a stub another case depends on, and do not change what any other case asserts.

- [ ] **Step 2: make the case prove the rows came from the store**

Keep the case's name and its existing assertions. Add the one assertion that closes the gap: the row drawn for the hit carries the text the store holds for it, not a placeholder and not the stub's answer. The case still returns `true` or a reason string, compared strictly.

If the harness cannot host the real handler, or the real bridge makes this case intermittent, do not weaken the case and do not add a wait or a retry to hide it: add a separate case that travels the real bridge, leave the existing one alone, and say so in the report.

- [ ] **Step 3: give the store mutation its witness back, or say why not**

If the case now goes red when the store's read returns nothing, change the store mutation's `expect` in `tools/thread-window-redproof.js` back to `a hit the renderer does not hold is read from the store and drawn`, and re-run the proof:

`node tools/thread-window-redproof.js`

Expected: `14 mutation patterns match the source exactly once`, `13/13 mutations caught by the check they were written for`, `1/1 neutral rewrites tolerated`, exit 0.

If it does not go red, leave the witness as Task 6 shipped it and report why. A witness that cannot fail is a hole, and inventing one is not allowed.

- [ ] **Step 4: prove the suite is still stable**

Run `npm run check:threadwindow --silent` five times in a row and expect the same count every time. The reason this read was stubbed may have been timing; a suite that is intermittent is not a proof, so report an intermittent case rather than papering over it.

- [ ] **Step 5: run the checks the change touches**

Run: `npm run check:syntax --silent`, then `npm run check:threadwindow --silent`, then `npm run check:threadsearch --silent`, then `npm run check:scrollanchor --silent`, then `npm run check:api --silent`, then `npm run check:history --silent`, then `npm run check:nowindow --silent`, then `npm run check:ascii --silent`

Expected: all green.

- [ ] **Step 6: commit**

```bash
git add tools/thread-window-check.js tools/thread-window-redproof.js
git commit -F <message file>
```

Add `tools/thread-window-redproof.js` only if Step 3 re-pointed it.

Message: `test(thread): a hit the renderer does not hold is read from the real store and drawn`
