# Search results in their own window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Collecting what a conversation's search found into a second, draggable window, where one click on a row scrolls the conversation to that message, and the in-thread search keeps working exactly as it does today.

**Architecture:** The main window keeps the search and the reveal. A new page, `src/renderer/search-results.html`, is a list and nothing else: it draws the payload it is given and marks the current row from a push, so it can never disagree with the counter in the thread. The main process owns the window, remembers its bounds under a settings key of its own, stores the payload so a late or reloaded page can ask for it, and relays a click back to the main window as `search:results:reveal`. The highlighter moves to `src/renderer/js/search-highlight.js` so the list window can mark the same words without importing the thread's state and API bridge; `thread-search.js` re-exports it, so the existing check and its red proof keep working.

**Tech Stack:** Electron 38 (Node 22), vanilla ES modules in the renderer, CommonJS in main and in both preloads, no new dependencies.

## Global Constraints

- Spec: `specs/2026-12-04-search-results-window-design.md`. Where this plan and the spec disagree, the spec wins and the plan is wrong. The refinements this plan adds are listed under "Refinements recorded by this plan" and are written back into the spec in Task 6.
- **No window may ever appear on the desktop or take focus** while anything here runs. Every Electron check goes through `electron tools/run-check.js`, creates its `BrowserWindow` with `show: false`, and installs `harnessGuard(app, { label: ... })`.
- Red proofs break a rule **in the source only**. Every file is restored in a `finally` and verified by content hash. **Never edit the source while a suite that mutates it is running** - that is a red proof, or the full sweep, which contains red proofs.
- Validate first: `npm run check:syntax` before any Electron check, after every edit that touches JavaScript.
- All documentation and code comments are ASCII. `npm run check:ascii` must stay green. Emoji are allowed in UI strings only.
- Every new behaviour gets a repeatable `npm run check:*` script, **proven red when the behaviour is broken**, before it is believed.
- Check helpers compare strictly against `true`. A helper that coerces with `!!` cannot tell a pass from a failure reason.
- Every new assertion has a control case that reproduces the behaviour it replaced.
- IPC channels are added to all three lists or `npm run check:api` fails: `src/main/ipc.js` (handler), `src/preload/preload.js` (contextBridge), `src/renderer/js/api.js` (mirror). The dialog's own channels live in `src/preload/search-results.js` and are deliberately invisible to that check.
- Never disable `webSecurity`. Every window keeps `contextIsolation: true` and `nodeIntegration: false`.
- `thread-search.js` must never import `thread.js`: the dependency runs one way only.
- `goTo` in `src/renderer/js/thread-search.js` keeps two pieces of text **byte for byte**, because `tools/scroll-anchor-redproof.js` matches them literally: the page-back block (`await deps.loadHistoryUntil(hit.ts);` / `deps.renderAll();` / the `node = document.querySelector(...)` line) and the note line (`if (note()) note().textContent = 'This match is further back than this chat has loaded.';`). Reformatting either breaks that proof.
- Line endings: every file under `src/` and `tools/` is CRLF; `package.json` is LF and must stay LF. Write new files with CRLF and never re-normalise an existing file. `core.autocrlf` is `true`, so git normalises on commit.
- If an `edit` on a `src/` or `tools/` file reports no match, the anchor is CRLF: read the file and retry with the anchor's line breaks written as CRLF, or apply the change with a one-off Node script that tries both endings and writes the file back unchanged apart from the edit.
- A mutation pattern written with `\n` must match exactly once. Both red proofs try LF and CRLF and report `SKIP` (a hole, and a non-zero exit) otherwise.
- `tools/window-safety-check.js` rules, which apply to every new tool: any process a tool starts has `windowsHide: true` in the options object Node actually reads, with no argument after it; no check suite shows a browser window.
- Commit messages go in a file used with `git commit -F`; add paths **explicitly**, never `git add -A`. Remove the message file with `rm -- "<absolute path>"` as the **only** command in that call.
- Never delete anything this work did not create, and never delete anything outside the working folder.
- Live probing of the real Beeper account stays read-only: no message is ever sent.
- This plan commits after each task. It does **not** push: a push to `main` needs a release behind it, and that is Scott's call.

## Refinements recorded by this plan

The spec is right about the design; these are the details the spec left open, decided here so two implementers cannot disagree.

1. **One push channel to the dialog.** The dialog learns of a new search and of a change of current row through a single channel, `search:results:update`, carrying `{ kind: 'payload', ... }` or `{ kind: 'state', ... }`. That is what keeps its preload at exactly three entries: `current`, `goto`, `onUpdate`.
2. **The main window's state report is a request, not a push.** `search:results:state` is invoked by the main window and relayed by main to the dialog as `{ kind: 'state', ... }`. A renderer cannot push to another renderer; main is the only thing that can.
3. **The payload is enriched twice.** The main window adds `isSelf` to each row (a hit from the store carries `senderID` but not `isSender`, so "You" is worked out from the account's own id); the main process adds `theme` from settings. Neither changes the count, the order or the ids.
4. **A first search with no hits does not open a window; an open one is told.** `search:results:show` opens a window only when there are hits to show, and updates a window that is already open even when the new search found nothing, so it can say `No matches`. Clearing the query closes the dialog.
5. **The summary is singular for one hit** (`1 match for "drawer"`), and a row's time is the app's own absolute stamp from `fullTime(ts)` rather than the date-only sketch in the spec's mock.
6. **A row with no sender name says `Unknown`.** A hit from Beeper's own search can arrive without one.

## File structure

| File | Created or modified | Responsibility |
| --- | --- | --- |
| `src/renderer/js/search-highlight.js` | create | The matching rule and the DOM highlighter, with no state and no API bridge, so both the thread and the list window can use them. |
| `src/renderer/js/thread-search.js` | modify | Still owns the search, the merge, the step order and the reveal. Gains `revealHit`, the results-window calls and the state report. Re-exports the highlighter. |
| `src/preload/search-results.js` | create | The dialog's whole bridge: `current`, `goto`, `onUpdate`. Nothing else. |
| `src/renderer/search-results.html` | create | The dialog's page: heading, summary, list, note. Its own CSP. |
| `src/renderer/search-results.css` | create | The dialog's layout, on the app's own tokens. |
| `src/renderer/js/search-results.js` | create | Draws a payload, marks the current row, sends a click. Holds no state of its own. |
| `src/main/main.js` | modify | Owns the window: creation, bounds, `showInactive`, closing, and the relay in both directions. |
| `src/main/ipc.js` | modify | Five handlers for the five channels. |
| `src/main/settings.js` | modify | `searchResultsBounds` in `DEFAULTS`. |
| `src/preload/preload.js` | modify | The main window's `search` group and the `searchResultsReveal` push. |
| `src/renderer/js/api.js` | modify | The mirror of those three, so `check:api` stays honest. |
| `tools/search-results-check.js` | create | Drives the real page and the real preload in a hidden window, then asserts the main-process plumbing from source text. |
| `tools/search-results-redproof.js` | create | Reintroduces each rule in the source and asserts the named case goes red. |
| `tools/thread-search-check.js` | modify | Cases for `revealHit`, the payload, the state report and the close. |
| `tools/thread-search-redproof.js` | modify | Mutations for the new rules, a baseline assertion, and `--dry-run`. |
| `package.json` | modify | Three scripts: `check:searchresults`, `check:searchresultsredproof`, and `check:threadsearchredproof`. |
| `README.md`, `HANDOFF-betterbeeper.md`, the spec | modify | What was built, what proves it, and the refinements above. |

---

### Task 1: The highlighter moves to a module the list window can import

`thread-search.js` imports `api.js` and `state.js`. A list window has no use for either, so the pure parts move out and are re-exported. Nothing about the thread's behaviour changes; the existing check must stay green without an edit.

**Files:**
- Create: `src/renderer/js/search-highlight.js`
- Modify: `src/renderer/js/thread-search.js` (the import block at the top, and the block from `const HIT_CLASS` through `markTextNode`)
- Modify: `tools/thread-search-redproof.js` (`FILES`, and four mutations whose text moves)
- Test: `tools/thread-search-check.js` (unchanged; it is the proof that nothing moved)

**Interfaces:**
- Consumes: nothing.
- Produces:
  - `src/renderer/js/search-highlight.js` exports `HIT_CLASS` (the string `'ts-hit'`), `termsOf(query) -> string[]`, `matchesQuery(text, query) -> boolean`, `highlightIn(root, query) -> number`, `clearHighlights(root) -> number`.
  - `src/renderer/js/thread-search.js` still exports `termsOf`, `matchesQuery`, `highlightIn`, `clearHighlights` (re-exported) and `nextIndex`.

- [x] **Step 1: Create the module**

`src/renderer/js/search-highlight.js`, CRLF, with exactly this content:

```js
/**
 * The matching rule and the highlighter, with nothing else.
 *
 * Both the thread and the results window mark the same words, so the marking
 * has one implementation. It lives here rather than in thread-search.js
 * because that module imports the app's state and its API bridge, and a list
 * window has no use for either.
 *
 * The matching rule is a substring, not a whole word: a search box is
 * expected to find a fragment.
 */

/** The class every mark this module makes carries. */
export const HIT_CLASS = 'ts-hit';

/** The lowercased terms of a query. An empty query has no terms. */
export function termsOf(query) {
  return String(query ?? '').trim().toLowerCase().split(/\s+/).filter(Boolean);
}

/** True when the text contains every term of the query, ignoring case. */
export function matchesQuery(text, query) {
  const terms = termsOf(query);
  if (!terms.length) return false;
  const haystack = String(text ?? '').toLowerCase();
  return terms.every((term) => haystack.includes(term));
}

/**
 * Wrap every match of the query in a mark.
 *
 * The thread draws message text as rich HTML, because Beeper sends markup,
 * so the match is found in the DOM rather than in the raw string: a term
 * inside a tag is not a match, and a term split across tags still is.
 */
export function highlightIn(root, query) {
  clearHighlights(root);
  const terms = termsOf(query);
  if (!root || !terms.length) return 0;

  let count = 0;
  for (const node of textNodesUnder(root)) {
    count += markTextNode(node, terms);
  }
  return count;
}

/**
 * Remove the marks this module made.
 *
 * Only marks carrying its own class are touched, because a message may
 * arrive from Beeper carrying a real `mark` of its own.
 */
export function clearHighlights(root) {
  if (!root) return 0;
  const marks = [...root.querySelectorAll(`mark.${HIT_CLASS}`)];
  for (const mark of marks) {
    const parent = mark.parentNode;
    if (!parent) continue;
    const doc = root.ownerDocument || document;
    parent.replaceChild(doc.createTextNode(mark.textContent), mark);
    parent.normalize();
  }
  return marks.length;
}

/** The text nodes under a root that could hold a match. */
function textNodesUnder(root) {
  const doc = root.ownerDocument || document;
  // The named constants, not their numbers: FILTER_ACCEPT is 1 and
  // FILTER_REJECT is 2, and swapping them silently rejects every node.
  const walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => {
      if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
      const parent = node.parentElement;
      if (!parent) return NodeFilter.FILTER_REJECT;
      // Our own marks, and anything that is not text the reader reads.
      if (parent.closest(`mark.${HIT_CLASS}, script, style, textarea`)) {
        return NodeFilter.FILTER_REJECT;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  const out = [];
  let node = walker.nextNode();
  while (node) {
    out.push(node);
    node = walker.nextNode();
  }
  return out;
}

/**
 * Wrap the matches in one text node.
 *
 * The node is replaced by a fragment of text and marks, so every match in
 * it is found in one pass and the text around them is kept exactly.
 */
function markTextNode(node, terms) {
  const doc = node.ownerDocument || document;
  const value = node.nodeValue;
  const lower = value.toLowerCase();
  const fragment = doc.createDocumentFragment();
  let cursor = 0;
  let count = 0;

  while (cursor < value.length) {
    let index = -1;
    let matched = '';
    for (const term of terms) {
      const at = lower.indexOf(term, cursor);
      if (at >= 0 && (index < 0 || at < index)) {
        index = at;
        matched = term;
      }
    }
    if (index < 0) break;
    if (index > cursor) fragment.append(doc.createTextNode(value.slice(cursor, index)));
    const mark = doc.createElement('mark');
    mark.className = HIT_CLASS;
    mark.textContent = value.slice(index, index + matched.length);
    fragment.append(mark);
    count += 1;
    cursor = index + matched.length;
  }

  if (!count) return 0;
  if (cursor < value.length) fragment.append(doc.createTextNode(value.slice(cursor)));
  node.parentNode.replaceChild(fragment, node);
  return count;
}
```

- [x] **Step 2: Import and re-export it from the thread's search**

In `src/renderer/js/thread-search.js`, replace the import block and the two functions that follow it:

```js
import { api, call } from './api.js';
import { upsertMessages } from './state.js';
import { nextIndex } from './search-nav.js';

// The step rule belongs to both searches, so it lives in a module of its own
// and is re-exported here, where the check and the app have always found it.
export { nextIndex };

/** The lowercased terms of a query. An empty query has no terms. */
export function termsOf(query) {
  return String(query ?? '').trim().toLowerCase().split(/\s+/).filter(Boolean);
}

/** True when the text contains every term of the query, ignoring case. */
export function matchesQuery(text, query) {
  const terms = termsOf(query);
  if (!terms.length) return false;
  const haystack = String(text ?? '').toLowerCase();
  return terms.every((term) => haystack.includes(term));
}
```

with:

```js
import { api, call } from './api.js';
import { upsertMessages } from './state.js';
import { nextIndex } from './search-nav.js';
import {
  HIT_CLASS,
  termsOf,
  matchesQuery,
  highlightIn,
  clearHighlights,
} from './search-highlight.js';

// The step rule belongs to both searches, so it lives in a module of its own
// and is re-exported here, where the check and the app have always found it.
export { nextIndex };

// The matching rule and the highlighter live in a module of their own, because
// the results window marks the same words the thread marks and must not drag
// the thread's state and API bridge in with them. They are re-exported here,
// where the check and the app have always found them.
export { termsOf, matchesQuery, highlightIn, clearHighlights };
```

Then delete the whole block that starts at the line

```js
/** The class every mark this module makes carries. */
const HIT_CLASS = 'ts-hit';
```

and ends at the closing brace of `markTextNode` (the last function before the `// The interface` banner). `isSingleWord`, `toMillis`, `normaliseHit` and `mergeHits` stay exactly where they are, and the interface section below keeps using `HIT_CLASS` and `highlightIn` through the new import.

- [x] **Step 3: Point the red proof at the file the text now lives in**

In `tools/thread-search-redproof.js`, add the new file to `FILES`:

```js
const FILES = {
  module: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  highlight: path.join(ROOT, 'src', 'renderer', 'js', 'search-highlight.js'),
  thread: path.join(ROOT, 'src', 'renderer', 'js', 'thread.js'),
  main: path.join(ROOT, 'src', 'renderer', 'js', 'main.js'),
};
```

Then change `file: 'module'` to `file: 'highlight'` on exactly these four mutations, leaving their `from`, `to` and `expect` untouched:

1. `what: 'the matching rule accepts anything'`
2. `what: 'only the first match in a message is marked'`
3. `what: 'clearing the search removes marks it did not make'`
4. `what: 'TOLERATED: the match is compared against true'`

- [x] **Step 4: Validate, then prove nothing moved**

```
npm run check:syntax --silent
npm run check:threadsearch --silent
node tools/thread-search-redproof.js
node tools/scroll-anchor-redproof.js --dry-run
```

Expected: syntax OK; `check:threadsearch` prints every case `PASS` and the same count as before the change; the thread-search red proof reports every mutation `RED`, the tolerated one `TOLERATED`, and exits 0; the scroll-anchor dry run prints that every pattern matches exactly once.

- [x] **Step 5: Commit**

```
git add -- src/renderer/js/search-highlight.js src/renderer/js/thread-search.js tools/thread-search-redproof.js
```

Message file `.commit-msg.txt`:

```
refactor(search): the highlighter moves to a module the list window can import

The matching rule and the DOM highlighter now live in
src/renderer/js/search-highlight.js, which imports nothing. thread-search.js
re-exports them, so the check and its red proof are unchanged.
```

```
git commit -F .commit-msg.txt
```

Then remove the message file with `rm -- "<absolute path to .commit-msg.txt>"` as the only command in that call.

---

### Task 2: The results page and its own bridge

The page and the bridge it talks through belong together: neither is any use without the other, and the check drives both for real.

**Files:**
- Create: `src/preload/search-results.js`
- Create: `src/renderer/search-results.html`
- Create: `src/renderer/search-results.css`
- Create: `src/renderer/js/search-results.js`
- Create: `tools/search-results-check.js`
- Modify: `package.json` (one script)

**Interfaces:**
- Consumes: `search-highlight.js` (`highlightIn`), `util.js` (`el`, `clear`, `fullTime`) from Task 1 and the existing tree.
- Produces:
  - `window.searchResults` in the dialog: `current() -> Promise<{ok, data}>`, `goto(id) -> Promise<{ok, data}>`, `onUpdate(fn) -> unsubscribe`.
  - IPC channels the dialog invokes: `search:results:current`, `search:results:goto`. The channel it listens on: `search:results:update`.
  - A payload the page draws: `{ chatID, chatTitle, query, hits: [{ id, text, ts, senderID, senderName, isSelf }], currentID, theme }`.
  - A state push the page applies: `{ kind: 'state', chatID, currentID, failedID }`.
  - `npm run check:searchresults`.

- [x] **Step 1: Write the failing check**

`tools/search-results-check.js`, CRLF, with exactly this content:

```js
/**
 * Dev check: the search results window.
 *
 * The window itself is never opened. Its page is loaded into a BrowserWindow
 * that is never shown and driven from inside the page, with the dialog's real
 * preload and two handlers in this check's own main process - so the bridge is
 * exercised end to end without an app, an account or a network.
 *
 * Run with `npm run check:searchresults`.
 */
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const { app, BrowserWindow, ipcMain } = require('electron');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const PAGE = path.join(ROOT, 'src', 'renderer', 'search-results.html');
const PRELOAD = path.join(ROOT, 'src', 'preload', 'search-results.js');

const PAYLOAD = {
  chatID: 'c-note',
  chatTitle: 'Alice',
  query: 'batt',
  theme: 'dark',
  hits: [
    { id: 'm1', text: 'the spare battery is in the drawer', ts: Date.UTC(2024, 2, 4, 9, 30), senderID: 'a2', senderName: 'Alice', isSelf: false },
    { id: 'm2', text: 'did you find the battery pack?', ts: Date.UTC(2024, 2, 11, 17, 5), senderID: 'a1', senderName: 'Scott', isSelf: true },
    { id: 'm3', text: 'no battery here', ts: Date.UTC(2024, 2, 12, 8, 0), senderID: 'a2', senderName: 'Alice', isSelf: false },
  ],
  currentID: 'm1',
};

// Page scripts are built from this prelude. They use no backticks and no
// interpolations, so nothing in a page script can close a template literal in
// this file early - which is how a check comes to look like a syntax error.
const PRELUDE = `
  const cases = [];
  const add = (name, fn) => {
    let ok = false;
    let detail = '';
    try { const r = fn(); ok = r === true; if (r !== true) detail = String(r); }
    catch (e) { ok = false; detail = e.message; }
    cases.push([name, ok, detail]);
  };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const byId = (id) => document.getElementById(id);
  const rows = () => [...byId('results-list').querySelectorAll('.result-row')];
  const marks = () => [...byId('results-list').querySelectorAll('mark.ts-hit')].map((m) => m.textContent);
`;

const script = (body) => '(async () => {' + PRELUDE + '\n' + body + '\nreturn JSON.stringify(cases);})()';

const STEPS = [
  {
    script: script(`
      await wait(250);
      const title = byId('results-title');
      const summary = byId('results-summary');
      const note = byId('results-note');

      add('the preload exposes exactly its three entries', () =>
        Object.keys(window.searchResults).sort().join(',') === 'current,goto,onUpdate'
        || ('it exposes ' + Object.keys(window.searchResults).sort().join(',')));

      add('the dialog cannot reach the app bridge', () =>
        window.beeper === undefined || 'window.beeper is exposed here');

      add('the heading is the name of the conversation', () =>
        title.textContent === 'Alice' || ('it reads ' + title.textContent));

      add('the summary counts the hits and names the query', () =>
        summary.textContent === '3 matches for "batt"' || ('it reads ' + summary.textContent));

      add('there is one row per hit', () =>
        rows().length === 3 || ('there are ' + rows().length));

      add('the rows are in the order the payload gave them', () =>
        rows().map((r) => r.dataset.hitId).join(',') === 'm1,m2,m3'
        || ('they are ' + rows().map((r) => r.dataset.hitId).join(',')));

      add('a row names its sender', () =>
        byId('results-list').querySelector('.result-row[data-hit-id="m1"] .result-sender').textContent === 'Alice'
        || 'the sender is wrong');

      add('a message the reader wrote says You', () =>
        byId('results-list').querySelector('.result-row[data-hit-id="m2"] .result-sender').textContent === 'You'
        || 'it does not say You');

      add('a row carries the time its message was sent', () =>
        byId('results-list').querySelector('.result-row[data-hit-id="m1"] .result-time').textContent.length > 0
        || 'the time is empty');

      add('the matched words are marked, and only those', () =>
        (marks().length === 3 && marks().every((t) => t.toLowerCase() === 'batt'))
        || ('marked ' + JSON.stringify(marks())));

      add('the text around a match is left exactly as it was', () =>
        byId('results-list').querySelector('.result-row[data-hit-id="m1"] .result-text').textContent
          === 'the spare battery is in the drawer'
        || ('it reads ' + byId('results-list').querySelector('.result-row[data-hit-id="m1"] .result-text').textContent));

      add('the row the conversation is showing is marked', () =>
        (rows().filter((r) => r.classList.contains('is-current')).length === 1
          && byId('results-list').querySelector('.result-row.is-current').dataset.hitId === 'm1')
        || 'the current row is wrong');

      add('CONTROL: the note is empty until something goes wrong', () =>
        note.textContent === '' || ('the note reads ' + note.textContent));

      // The click is delivered through the real preload to a handler in this
      // check's own main process; the assertion is made there, where the id
      // that arrived can be read.
      byId('results-list').querySelector('.result-row[data-hit-id="m2"]').click();
      await wait(150);
    `),
  },
  {
    push: { kind: 'state', chatID: 'c-note', currentID: 'm3', failedID: null },
    script: script(`
      await wait(150);
      add('a state push moves the current row', () =>
        (rows().filter((r) => r.classList.contains('is-current')).length === 1
          && byId('results-list').querySelector('.result-row.is-current').dataset.hitId === 'm3')
        || 'the current row is wrong');
      add('and it leaves the note empty', () =>
        byId('results-note').textContent === '' || ('the note reads ' + byId('results-note').textContent));
    `),
  },
  {
    push: { kind: 'state', chatID: 'c-note', currentID: 'm3', failedID: 'm3' },
    script: script(`
      await wait(150);
      add('a reveal that failed is said so', () =>
        byId('results-note').textContent === 'Could not show that match.'
        || ('the note reads ' + byId('results-note').textContent));
    `),
  },
  {
    push: { kind: 'state', chatID: 'c-note', currentID: 'm3', failedID: null },
    script: script(`
      await wait(150);
      add('and the note goes when a reveal succeeds', () =>
        byId('results-note').textContent === '' || ('the note reads ' + byId('results-note').textContent));
    `),
  },
  {
    push: { kind: 'state', chatID: 'c-other', currentID: 'm1', failedID: null },
    script: script(`
      await wait(150);
      add('CONTROL: a state push for another conversation is ignored', () =>
        byId('results-list').querySelector('.result-row.is-current').dataset.hitId === 'm3'
        || 'the current row moved');
    `),
  },
  {
    push: {
      kind: 'payload',
      chatID: 'c-note',
      chatTitle: 'Alice',
      query: 'drawer',
      theme: 'light',
      hits: [{ id: 'm9', text: 'in the drawer', ts: Date.UTC(2024, 2, 13, 10, 0), senderID: 'a2', senderName: 'Alice', isSelf: false }],
      currentID: 'm9',
    },
    script: script(`
      await wait(200);
      add('a new search replaces the rows', () =>
        (rows().length === 1 && rows()[0].dataset.hitId === 'm9')
        || ('there are ' + rows().length + ' rows'));
      add('and the marks follow the new query', () =>
        marks().join(',') === 'drawer' || ('marked ' + JSON.stringify(marks())));
      add('and the summary follows the new query', () =>
        byId('results-summary').textContent === '1 match for "drawer"'
        || ('it reads ' + byId('results-summary').textContent));
      add('and the theme follows the payload', () =>
        document.documentElement.dataset.theme === 'light'
        || ('the theme is ' + document.documentElement.dataset.theme));
    `),
  },
  {
    push: { kind: 'payload', chatID: 'c-note', chatTitle: 'Alice', query: 'zzz', theme: 'dark', hits: [], currentID: null },
    script: script(`
      await wait(200);
      add('a search with no hits says so', () =>
        (byId('results-summary').textContent === 'No matches' && rows().length === 0)
        || ('it reads ' + byId('results-summary').textContent + ' with ' + rows().length + ' rows'));
    `),
  },
  {
    push: {
      kind: 'payload',
      chatID: 'c-note',
      chatTitle: 'Alice',
      query: 'img',
      theme: 'dark',
      hits: [{ id: 'm10', text: '<img src="x" onerror="window.__pwned = true"> img', ts: Date.UTC(2024, 2, 14, 10, 0), senderID: 'a2', senderName: 'Alice', isSelf: false }],
      currentID: 'm10',
    },
    script: script(`
      await wait(200);
      add('CONTROL: message markup is drawn as text, not as elements', () =>
        (byId('results-list').querySelector('img') === null
          && window.__pwned === undefined
          && byId('results-list').querySelector('.result-text').textContent.indexOf('<img') === 0)
        || 'the markup was parsed');
    `),
  },
];

async function main() {
  app.setPath('userData', path.join(os.tmpdir(), 'bb-search-results-profile'));
  await app.whenReady();
  harnessGuard(app, { label: 'check:searchresults', ms: 120000 });

  const calls = { current: 0, goto: [] };
  ipcMain.handle('search:results:current', async () => {
    calls.current += 1;
    return { ok: true, data: PAYLOAD };
  });
  ipcMain.handle('search:results:goto', async (_event, id) => {
    calls.goto.push(String(id));
    return { ok: true, data: true };
  });

  const win = new BrowserWindow({
    show: false,
    width: 420,
    height: 560,
    webPreferences: {
      preload: PRELOAD,
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false,
    },
  });
  await win.loadFile(PAGE);

  const cases = [];
  for (const step of STEPS) {
    if (step.push) win.webContents.send('search:results:update', step.push);
    const out = await win.webContents.executeJavaScript(step.script, true);
    for (const entry of JSON.parse(out)) cases.push(entry);
  }

  cases.push([
    'the page asked the main process for its payload',
    calls.current === 1,
    'it asked ' + calls.current + ' times',
  ]);
  cases.push([
    'a click sent exactly that hit id',
    calls.goto.length === 1 && calls.goto[0] === 'm2',
    'it sent ' + JSON.stringify(calls.goto),
  ]);

  app.exit(0);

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

- [x] **Step 2: Add the script and run it to see it fail**

In `package.json`, immediately after the `check:threadsearch` line, add:

```json
    "check:searchresults": "electron tools/run-check.js tools/search-results-check.js",
```

Keep the file LF. Then:

```
npm run check:syntax --silent
npm run check:searchresults --silent
```

Expected: the check fails, because `src/renderer/search-results.html` does not exist. `loadFile` rejects and the check prints `failed: ...`.

- [x] **Step 3: Write the dialog's preload**

`src/preload/search-results.js`, CRLF:

```js
'use strict';

const { contextBridge, ipcRenderer } = require('electron');

/**
 * The results window's entire bridge, and nothing else.
 *
 * This window has no business reaching the chats, the messages or the
 * settings, so it is not given `window.beeper`. It asks for the payload it
 * was opened with, says which hit was clicked, and listens for the pushes
 * that keep it in step with the search.
 */
const invoke = (channel, ...args) => ipcRenderer.invoke(channel, ...args);

function on(channel, handler) {
  const wrapped = (_event, payload) => handler(payload);
  ipcRenderer.on(channel, wrapped);
  return () => ipcRenderer.removeListener(channel, wrapped);
}

contextBridge.exposeInMainWorld('searchResults', {
  current: () => invoke('search:results:current'),
  goto: (id) => invoke('search:results:goto', String(id ?? '')),
  onUpdate: (fn) => on('search:results:update', fn),
});
```

- [x] **Step 4: Write the page**

`src/renderer/search-results.html`, CRLF:

```html
<!doctype html>
<html lang="en" data-theme="dark">
  <head>
    <meta charset="utf-8" />
    <meta
      http-equiv="Content-Security-Policy"
      content="default-src 'none'; style-src 'self'; script-src 'self'"
    />
    <title>Matches</title>
    <link rel="stylesheet" href="styles.css" />
    <link rel="stylesheet" href="search-results.css" />
  </head>
  <body>
    <!--
      The matches of one conversation's search, in a window of their own.
      Everything drawn here comes from the payload the main process holds, and
      every change arrives as a push, so this window cannot disagree with the
      counter in the thread.
    -->
    <header class="results-header">
      <h1 id="results-title">Matches</h1>
      <p id="results-summary">Searching...</p>
    </header>
    <div id="results-list" class="results-list" role="list"></div>
    <p id="results-note" class="results-note"></p>
    <script type="module" src="js/search-results.js"></script>
  </body>
</html>
```

- [x] **Step 5: Write the stylesheet**

`src/renderer/search-results.css`, CRLF:

```css
/* The search results window. The tokens come from styles.css, which this page
   links, so the list follows the app's theme and its text size. */

body {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.results-header {
  padding: 12px 14px 10px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-elev);
}

.results-header h1 {
  font-size: 15px;
  margin: 0;
}

#results-summary {
  margin: 2px 0 0;
  font-size: 12.5px;
  color: var(--text-dim);
}

.results-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

.result-row {
  padding: 10px 14px;
  border-bottom: 1px solid var(--border-soft);
  cursor: pointer;
}

.result-row:hover { background: var(--bg-hover); }

.result-row.is-current { background: var(--accent-soft); }

.result-meta {
  display: flex;
  gap: 8px;
  align-items: baseline;
  font-size: 12px;
  color: var(--text-dim);
}

.result-sender {
  font-weight: 600;
  color: var(--text);
}

.result-text {
  margin-top: 2px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.results-note {
  margin: 0;
  padding: 8px 14px;
  border-top: 1px solid var(--border);
  background: var(--bg-elev);
  font-size: 12.5px;
  color: var(--text-faint);
}

.results-note:empty { display: none; }
```

- [x] **Step 6: Write the page's module**

`src/renderer/js/search-results.js`, CRLF:

```js
/**
 * The search results window: a list of what the conversation's search found.
 *
 * This window holds no state of its own. The main window owns the search and
 * the reveal, and the main process owns this window and relays between the
 * two. Everything drawn here comes from a payload, and every change arrives
 * as a push, so the list can never disagree with the counter in the thread.
 */

import { highlightIn } from './search-highlight.js';
import { el, clear, fullTime } from './util.js';

const bridge = window.searchResults;

const titleEl = document.getElementById('results-title');
const summaryEl = document.getElementById('results-summary');
const listEl = document.getElementById('results-list');
const noteEl = document.getElementById('results-note');

const FAILED_NOTE = 'Could not show that match.';

let payload = null;

/**
 * The app's own rule, in this window: 'system' follows the desktop, anything
 * else is taken as given, and nothing at all is dark.
 */
function applyTheme(theme) {
  const prefersLight = window.matchMedia?.('(prefers-color-scheme: light)').matches;
  const resolved = theme === 'light' || (theme === 'system' && prefersLight) ? 'light' : 'dark';
  document.documentElement.dataset.theme = resolved;
}

function summaryFor(p) {
  if (!p || !p.query) return 'Searching...';
  const count = Array.isArray(p.hits) ? p.hits.length : 0;
  if (!count) return 'No matches';
  return count + (count === 1 ? ' match' : ' matches') + ' for "' + p.query + '"';
}

function senderFor(hit) {
  if (hit.isSelf) return 'You';
  return hit.senderName || 'Unknown';
}

function rowFor(hit, query) {
  const text = el('div', { class: 'result-text', text: hit.text ?? '' });
  const row = el(
    'div',
    { class: 'result-row', role: 'listitem', dataset: { hitId: String(hit.id) } },
    el(
      'div',
      { class: 'result-meta' },
      el('span', { class: 'result-sender', text: senderFor(hit) }),
      el('span', { class: 'result-time', text: fullTime(hit.ts) }),
    ),
    text,
  );
  // The text is set as text, never as markup: a message is not allowed to
  // become elements in this window either.
  highlightIn(text, query);
  return row;
}

function markCurrent(currentID) {
  const wanted = String(currentID ?? '');
  for (const row of listEl.querySelectorAll('.result-row')) {
    row.classList.toggle('is-current', row.dataset.hitId === wanted);
  }
}

function render(next) {
  payload = next && typeof next === 'object' ? next : null;
  if (!payload) return;
  const chatTitle = payload.chatTitle || 'this conversation';
  document.title = 'Matches in ' + chatTitle;
  titleEl.textContent = chatTitle;
  summaryEl.textContent = summaryFor(payload);
  noteEl.textContent = '';
  clear(listEl);
  const hits = Array.isArray(payload.hits) ? payload.hits : [];
  for (const hit of hits) listEl.append(rowFor(hit, payload.query));
  markCurrent(payload.currentID);
  if (payload.theme) applyTheme(payload.theme);
}

function applyState(state) {
  // A push for another conversation belongs to a search this window is not
  // showing, so it is dropped rather than drawn over the wrong list.
  if (!payload || !state || state.chatID !== payload.chatID) return;
  markCurrent(state.currentID);
  noteEl.textContent = state.failedID ? FAILED_NOTE : '';
}

listEl.addEventListener('click', (event) => {
  const row = event.target.closest?.('.result-row');
  if (!row) return;
  bridge?.goto?.(row.dataset.hitId);
});

bridge?.onUpdate?.((message) => {
  if (!message || typeof message !== 'object') return;
  if (message.kind === 'payload') render(message);
  else if (message.kind === 'state') applyState(message);
});

(async () => {
  try {
    // Asked for rather than sent: a page that loads late, or is reloaded,
    // would otherwise be waiting for a push that had already gone.
    const res = await bridge?.current?.();
    if (res?.ok && res.data) render(res.data);
  } catch {
    /* nothing to draw yet; the next push fills this in */
  }
})();
```

- [x] **Step 7: Run the check and see it pass**

```
npm run check:syntax --silent
npm run check:searchresults --silent
```

Expected: `26/26 checks passed` (24 page cases and 2 main-process cases), every line `PASS`.

- [x] **Step 8: Commit**

```
git add -- package.json src/preload/search-results.js src/renderer/search-results.html src/renderer/search-results.css src/renderer/js/search-results.js tools/search-results-check.js
```

Message file `.commit-msg.txt`:

```
feat(search): the results window has a page and a bridge of its own

The list draws the payload it is given and marks the current row from a
push, so it cannot disagree with the counter in the thread. Its preload
exposes three things and no window.beeper.
```

```
git commit -F .commit-msg.txt
```

Then remove `.commit-msg.txt` with `rm -- "<absolute path>"` as the only command in that call.

---

### Task 3: The main process owns the window and the relay

Nothing here can be run for real without putting a window on the desktop, so the window options, the bounds and the relay are asserted from source text - the precedent is `check:chatfilter`.

**Files:**
- Modify: `src/main/settings.js` (`DEFAULTS`)
- Modify: `src/main/main.js` (a new section before `createWindow`, `applyTextScale`, the `closed` handler, the `ipc.register` call)
- Modify: `src/main/ipc.js` (`register`'s parameters, and five handlers)
- Modify: `tools/search-results-check.js` (source cases)

**Interfaces:**
- Consumes: the channels from Task 2 (`search:results:current`, `search:results:goto`, `search:results:update`).
- Produces:
  - `ipc.register({ getWindow, openImageViewer, applyTextScale, searchResults })`, where `searchResults` is the controller below.
  - `searchResults.show(payload) -> boolean`, `searchResults.close() -> boolean`, `searchResults.current() -> payload | null`, `searchResults.state(payload) -> boolean`, `searchResults.goto(id) -> boolean`.
  - IPC channels `search:results:show`, `search:results:state`, `search:results:close` (invoked by the main window), `search:results:current`, `search:results:goto` (invoked by the dialog), and the push `search:results:reveal` to the main window.
  - Settings key `searchResultsBounds` (`null` by default).

- [x] **Step 1: Add the settings key**

In `src/main/settings.js`, in `DEFAULTS`, immediately after `windowMaximized: false,` add:

```js
  // Where the search results window was last left. A key of its own: the
  // main window's bounds are the main window's, and a dialog that opened at
  // the main window's size would not be a list.
  searchResultsBounds: null,
```

- [x] **Step 2: Add the results window to `src/main/main.js`**

Insert this whole section immediately before `function createWindow() {`:

```js
// ---------------------------------------------------------------------------
// Search results window
// ---------------------------------------------------------------------------

let resultsWindow = null;
/** What the results window was last told, so a late or reloaded page can ask. */
let resultsPayload = null;
let resultsBoundsTimer = 0;

/** The smallest results window: a list, not a document. */
const RESULTS_MIN_WIDTH = 320;
const RESULTS_MIN_HEIGHT = 240;
const RESULTS_WIDTH = 420;
const RESULTS_HEIGHT = 560;

function displayList() {
  const primary = screen.getPrimaryDisplay();
  return screen.getAllDisplays().map((display) => ({
    bounds: display.bounds,
    workArea: display.workArea,
    primary: display.id === primary.id,
  }));
}

/** The right-hand edge of the display the app is on, on a first run. */
function defaultResultsBounds() {
  let display = null;
  try {
    if (typeof mainWindow?.getDisplay === 'function') display = mainWindow.getDisplay();
  } catch {
    display = null;
  }
  if (!display) display = screen.getPrimaryDisplay();
  const area = display.workArea;
  return {
    x: Math.round(area.x + area.width - RESULTS_WIDTH - 16),
    y: Math.round(area.y + 16),
    width: RESULTS_WIDTH,
    height: RESULTS_HEIGHT,
  };
}

/** Where the results window was last left, under a key of its own. */
function restoreResultsBounds() {
  const saved = services?.settings?.read().searchResultsBounds;
  if (!saved || typeof saved !== 'object') return defaultResultsBounds();
  try {
    return (
      resolveWindowBounds(saved, displayList(), {
        minWidth: RESULTS_MIN_WIDTH,
        minHeight: RESULTS_MIN_HEIGHT,
      }) || defaultResultsBounds()
    );
  } catch {
    return defaultResultsBounds();
  }
}

function saveResultsBounds() {
  if (!resultsWindow || resultsWindow.isDestroyed()) return;
  try {
    const bounds = resultsWindow.getNormalBounds();
    services?.settings?.write({
      searchResultsBounds: {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
      },
    });
  } catch {
    /* a failed write just means we open at the default next time */
  }
}

function persistResultsBounds() {
  clearTimeout(resultsBoundsTimer);
  resultsBoundsTimer = setTimeout(saveResultsBounds, 400);
}

function pushResultsUpdate(message) {
  if (!resultsWindow || resultsWindow.isDestroyed()) return false;
  resultsWindow.webContents.send('search:results:update', message);
  return true;
}

function createResultsWindow() {
  const saved = restoreResultsBounds();
  resultsWindow = new BrowserWindow({
    width: saved.width || RESULTS_WIDTH,
    height: saved.height || RESULTS_HEIGHT,
    ...(Number.isFinite(saved.x) && Number.isFinite(saved.y) ? { x: saved.x, y: saved.y } : {}),
    minWidth: RESULTS_MIN_WIDTH,
    minHeight: RESULTS_MIN_HEIGHT,
    title: 'Matches',
    icon: APP_ICON,
    frame: true,
    movable: true,
    resizable: true,
    alwaysOnTop: true,
    skipTaskbar: true,
    autoHideMenuBar: true,
    show: false,
    parent: mainWindow ?? undefined,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload', 'search-results.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false, // the preload needs `require`
    },
  });

  const win = resultsWindow;

  // Opening it must not take the caret out of the composer while a query is
  // being typed, so it is shown without asking for the focus.
  win.once('ready-to-show', () => {
    if (!win.isDestroyed()) win.showInactive();
  });

  win.on('closed', () => {
    if (resultsWindow === win) resultsWindow = null;
  });

  win.on('resize', persistResultsBounds);
  win.on('move', persistResultsBounds);
  win.on('close', () => {
    clearTimeout(resultsBoundsTimer);
    saveResultsBounds();
  });

  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  win.webContents.on('will-navigate', (event, url) => {
    if (!url.startsWith('file://')) event.preventDefault();
  });
  win.webContents.on('did-finish-load', () => {
    applyTextScale(services?.settings?.read().textScale);
  });

  win.loadFile(path.join(__dirname, '..', 'renderer', 'search-results.html'));
  applyTextScale(services?.settings?.read().textScale);
}

/**
 * The results window as the IPC layer sees it.
 *
 * The main window keeps the search and the reveal; this window is a list and
 * nothing else. Main owns it and relays between the two, so a click in the
 * list cannot name a conversation the search was not about.
 */
const searchResults = {
  show(payload) {
    if (!payload || typeof payload !== 'object') return false;
    resultsPayload = { ...payload };
    if (resultsWindow && !resultsWindow.isDestroyed()) {
      pushResultsUpdate({ kind: 'payload', ...resultsPayload, theme: services?.settings?.read().theme });
      return true;
    }
    // A search that found nothing does not get a window of its own. One that
    // is already open is told, so it can say "No matches".
    if (!(resultsPayload.hits || []).length) return false;
    createResultsWindow();
    return true;
  },

  close() {
    resultsPayload = null;
    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();
    return true;
  },

  current() {
    if (!resultsPayload) return null;
    return { ...resultsPayload, theme: services?.settings?.read().theme };
  },

  state(payload) {
    if (!resultsPayload || !payload || payload.chatID !== resultsPayload.chatID) return false;
    return pushResultsUpdate({
      kind: 'state',
      chatID: resultsPayload.chatID,
      currentID: payload.currentID ?? null,
      failedID: payload.failedID ?? null,
    });
  },

  goto(id) {
    if (!resultsPayload?.chatID || !id) return false;
    if (!mainWindow || mainWindow.isDestroyed()) return false;
    mainWindow.webContents.send('search:results:reveal', {
      chatID: resultsPayload.chatID,
      id: String(id),
    });
    return true;
  },
};
```

Then make three more edits in the same file.

1. `applyTextScale`, which currently reads:

```js
  for (const win of [mainWindow, viewerWindow]) {
```

becomes:

```js
  for (const win of [mainWindow, viewerWindow, resultsWindow]) {
```

2. The main window's `closed` handler, which currently reads:

```js
  mainWindow.on('closed', () => {
    mainWindow = null;
  });
```

becomes:

```js
  mainWindow.on('closed', () => {
    mainWindow = null;
    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();
    resultsWindow = null;
    resultsPayload = null;
  });
```

3. The registration, which currently reads:

```js
  services = ipc.register({
    getWindow: () => mainWindow,
    openImageViewer,
    applyTextScale,
  });
```

becomes:

```js
  services = ipc.register({
    getWindow: () => mainWindow,
    openImageViewer,
    applyTextScale,
    searchResults,
  });
```

- [x] **Step 3: Add the handlers to `src/main/ipc.js`**

Change the signature:

```js
function register({ getWindow, openImageViewer, applyTextScale }) {
```

to:

```js
function register({ getWindow, openImageViewer, applyTextScale, searchResults }) {
```

Then, immediately after the `images:openViewer` handler, add:

```js
  // ---- the search results window ----------------------------------------
  //
  // The main window owns the search and the reveal; this window is a list of
  // what that search found. Main owns the window itself, so the two can only
  // ever talk through here, and a click cannot name a conversation the search
  // was not about.

  ipcMain.handle('search:results:show', handle(async (payload) => ok(searchResults.show(payload))));
  ipcMain.handle('search:results:state', handle(async (payload) => ok(searchResults.state(payload))));
  ipcMain.handle('search:results:close', handle(async () => ok(searchResults.close())));
  ipcMain.handle('search:results:current', handle(async () => ok(searchResults.current())));
  ipcMain.handle('search:results:goto', handle(async (id) => ok(searchResults.goto(id))));
```

- [x] **Step 4: Assert the plumbing from source**

In `tools/search-results-check.js`, add this function immediately before `async function main() {`:

```js
/**
 * The wiring across the processes, read from the source.
 *
 * The window cannot be opened to be measured: that would put a window on the
 * desktop. So the options, the bounds key and the relay are asserted as text,
 * which is also what makes a typo on one side of a channel visible - the two
 * names are read out of the two files and compared.
 */
function sourceCases() {
  const read = (rel) => fs.readFileSync(path.join(ROOT, rel), 'utf8');
  const mainSrc = read(path.join('src', 'main', 'main.js'));
  const ipcSrc = read(path.join('src', 'main', 'ipc.js'));
  const settingsSrc = read(path.join('src', 'main', 'settings.js'));
  const preloadSrc = read(path.join('src', 'preload', 'search-results.js'));

  const start = mainSrc.indexOf('// Search results window');
  const end = mainSrc.indexOf('function createWindow()');
  const resultsSrc = start === -1 || end === -1 || end < start ? '' : mainSrc.slice(start, end);

  const dialogChannels = [...preloadSrc.matchAll(/invoke\('([^']+)'/g)].map((m) => m[1]).sort();
  const handledChannels = ['search:results:current', 'search:results:goto']
    .filter((channel) => ipcSrc.includes("ipcMain.handle('" + channel + "'"))
    .sort();

  return [
    ['the results window is a real second window',
      /new BrowserWindow\(\{[\s\S]*?frame: true[\s\S]*?movable: true[\s\S]*?resizable: true[\s\S]*?alwaysOnTop: true[\s\S]*?skipTaskbar: true[\s\S]*?show: false/.test(resultsSrc)],
    ['it belongs to the main window and has a preload of its own',
      /parent: mainWindow/.test(resultsSrc)
        && /preload: path\.join\(__dirname, '\.\.', 'preload', 'search-results\.js'\)/.test(resultsSrc)
        && /contextIsolation: true/.test(resultsSrc)
        && /nodeIntegration: false/.test(resultsSrc)],
    ['it has a minimum size of its own',
      /const RESULTS_MIN_WIDTH = 320;/.test(resultsSrc)
        && /const RESULTS_MIN_HEIGHT = 240;/.test(resultsSrc)
        && /minWidth: RESULTS_MIN_WIDTH/.test(resultsSrc)
        && /minHeight: RESULTS_MIN_HEIGHT/.test(resultsSrc)],
    ['it never takes the focus when it opens',
      /showInactive\(\)/.test(resultsSrc) && !/\.show\(\)/.test(resultsSrc) && !/\.focus\(\)/.test(resultsSrc)],
    ['the bounds are remembered under a key of their own',
      /settings\?\.read\(\)\.searchResultsBounds/.test(resultsSrc)
        && /searchResultsBounds: \{/.test(resultsSrc)
        && !/\bwindowBounds\b/.test(resultsSrc)],
    ['and the geometry rule is the app\'s own',
      /resolveWindowBounds\(saved, displayList\(\), \{[\s\S]*?minWidth: RESULTS_MIN_WIDTH[\s\S]*?minHeight: RESULTS_MIN_HEIGHT/.test(resultsSrc)],
    ['the relay reaches the main window',
      /webContents\.send\('search:results:reveal',/.test(resultsSrc)],
    ['and the pushes reach the dialog',
      /webContents\.send\('search:results:update',/.test(resultsSrc)],
    ['the payload carries the theme',
      /theme: services\?\.settings\?\.read\(\)\.theme/.test(resultsSrc)],
    ['the dialog goes when the main window closes',
      /mainWindow\.on\('closed', \(\) => \{[\s\S]*?resultsWindow\.close\(\)[\s\S]*?\}\);/.test(mainSrc)],
    ['the text size is applied to it as well',
      /for \(const win of \[mainWindow, viewerWindow, resultsWindow\]\)/.test(mainSrc)],
    ['the main process handles every channel',
      ['search:results:show', 'search:results:state', 'search:results:close', 'search:results:current', 'search:results:goto']
        .every((channel) => ipcSrc.includes("ipcMain.handle('" + channel + "'"))],
    ['the dialog and the main process name the same channels',
      dialogChannels.length === 2 && dialogChannels.join(',') === handledChannels.join(','),
      'the preload invokes ' + dialogChannels.join(', ') + '; main handles ' + handledChannels.join(', ')],
    ['the dialog has no access to the app bridge',
      /exposeInMainWorld\('searchResults'/.test(preloadSrc) && !/exposeInMainWorld\('beeper'/.test(preloadSrc)],
    ['the bounds key is a setting',
      /searchResultsBounds: null/.test(settingsSrc)],
  ].map(([name, ok, detail]) => [name, ok === true, detail || '']);
}
```

And in `main()`, immediately after `app.exit(0);`, add:

```js
  for (const [name, ok, detail] of sourceCases()) cases.push([name, ok, detail]);
```

- [x] **Step 5: Run everything this touched**

```
npm run check:syntax --silent
npm run check:settings --silent
npm run check:api --silent
npm run check:windowbounds --silent
npm run check:nowindow --silent
npm run check:searchresults --silent
npm run check:viewer --silent
```

Expected: syntax OK; `check:settings` green (the new key is in `DEFAULTS`, so a fresh read carries it); `check:api` green; `check:windowbounds` green; `check:nowindow` green; `check:searchresults` prints `45/45 checks passed` (26 from Task 2 plus 19 source cases); `check:viewer` unchanged and green.

- [x] **Step 6: Commit**

```
git add -- src/main/settings.js src/main/main.js src/main/ipc.js tools/search-results-check.js
```

Message file `.commit-msg.txt`:

```
feat(search): the main process owns the results window

A framed, movable, always-on-top window that is shown with showInactive, with
bounds remembered under a key of its own. Main stores the payload so a late
page can ask for it, and relays a click back to the main window.
```

```
git commit -F .commit-msg.txt
```

Then remove `.commit-msg.txt` with `rm -- "<absolute path>"` as the only command in that call.

---

### Task 4: The main window's side

The thread's search gains one export and three calls. A click in the dialog lands through the same `goTo` the arrows use, so nothing about landing on a hit is written twice.

**Files:**
- Modify: `src/preload/preload.js` (a `search` group, and one push)
- Modify: `src/renderer/js/api.js` (the mirror)
- Modify: `src/renderer/js/thread-search.js` (the state import, the payload, the state report, `revealHit`, the subscription, the close)
- Modify: `tools/thread-search-check.js` (the stub, one extra hit, and the new cases)

**Interfaces:**
- Consumes: `api.search.resultsShow/resultsState/resultsClose` and `window.beeper.on.searchResultsReveal` (this task defines them), and the channels from Task 3.
- Produces:
  - `window.beeper.search.resultsShow(payload)`, `window.beeper.search.resultsState(payload)`, `window.beeper.search.resultsClose()`, `window.beeper.on.searchResultsReveal(fn)`.
  - `api.search.resultsShow(payload)`, `api.search.resultsState(payload)`, `api.search.resultsClose()`.
  - `revealHit(id) -> Promise<boolean>` exported from `thread-search.js`: `true` when the search holds that id and it was landed on, `false` for an id it does not hold.

- [x] **Step 1: Write the failing cases**

In `tools/thread-search-check.js`, three edits.

1. The stub. It currently begins:

```js
        const searchCalls = [];
        const refreshCalls = [];
        window.beeper = {
          on: () => {},
```

Replace those four lines with:

```js
        const searchCalls = [];
        const refreshCalls = [];
        const shown = [];
        const states = [];
        let closes = 0;
        let reveal = null;
        window.beeper = {
          on: { searchResultsReveal: (fn) => { reveal = fn; } },
```

and add a `search` group to the same stub object, immediately before its `history: {` line:

```js
          search: {
            resultsShow: async (payload) => { shown.push(payload); return envelope(true); },
            resultsState: async (payload) => { states.push(payload); return envelope(true); },
            resultsClose: async () => { closes += 1; return envelope(true); },
          },
```

2. The hits the store returns. The `searchInChat` stub currently returns three hits with no sender. Replace its `return envelope([...])` with four hits that carry a sender:

```js
              return envelope([
                { chatID: 'c-note', id: 'm1', text: 'the battery is flat', ts: 1000, senderID: 'a2', senderName: 'Them' },
                { chatID: 'c-note', id: 'm2', text: 'a battery in the bag', ts: 2000, senderID: 'a2', senderName: 'Them' },
                { chatID: 'c-note', id: 'm3', text: 'batt batt batt', ts: 3000, senderID: 'a1', senderName: 'Me' },
                // Never drawn by the thread and never paged to, so a reveal of
                // it is the one that has to be said so rather than answered
                // with a move somewhere else.
                { chatID: 'c-note', id: 'm9', text: 'a battery nobody has', ts: 9000, senderID: 'a2', senderName: 'Them' },
              ]);
```

3. One hit only Beeper knows about. The `messages.search` stub currently reads:

```js
            search: async () => envelope({ items: [] }),
```

Replace it with:

```js
            // One hit this machine has never stored, and the newest of the
            // lot, so no existing step lands on it by accident and the
            // reveal of it is the only thing that fetches it.
            search: async () => envelope({
              items: [{
                chatID: 'c-note', id: 'remote-2', text: 'a battery only Beeper has',
                timestamp: 9500, senderID: 'a2', senderName: 'Them',
              }],
            }),
```

4. The account, so "You" can be worked out. Immediately after the existing `S.state.chats.set('c-note', {` block, add:

```js
        // The account the reader is signed in as, so a hit they wrote can be
        // told apart from one somebody else wrote. A hit carries a senderID
        // and no isSender.
        S.state.accounts.push({ accountID: 'a1', user: { id: 'a1' } });
```

and give that chat an account: the `S.state.chats.set('c-note', {` object gains `accountID: 'a1',` beside its `id`.

- [x] **Step 2: Add the new cases**

Still in `tools/thread-search-check.js`, immediately after the case `CONTROL: paging to a hit that is already on screen does nothing` and before `a message arriving during a search does not wipe the marks`, add:

```js
        // --- the results window -------------------------------------------

        await add('the search hands its hits to the results window', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await settle(400);
          const last = shown[shown.length - 1];
          if (!last) return 'nothing was sent';
          return (last.chatID === 'c-note'
            && last.query === 'batt'
            && last.chatTitle === 'A conversation'
            && last.hits.map((h) => h.id).join(',') === 'm1,m2,m3,m9,remote-2'
            && last.currentID === 'm1')
            || ('sent ' + JSON.stringify({
              chatID: last.chatID,
              query: last.query,
              title: last.chatTitle,
              ids: last.hits.map((h) => h.id),
              currentID: last.currentID,
            }));
        });

        await add('a hit the reader wrote is marked as theirs', () => {
          const last = shown[shown.length - 1];
          const mine = last.hits.find((h) => h.id === 'm3');
          const theirs = last.hits.find((h) => h.id === 'm1');
          return (mine.isSelf === true && theirs.isSelf === false)
            || ('m3 is ' + JSON.stringify(mine.isSelf) + ', m1 is ' + JSON.stringify(theirs.isSelf));
        });

        await add('a reveal from the results window lands on that hit', async () => {
          await reveal({ chatID: 'c-note', id: 'm3' });
          await settle(250);
          const state = TS.threadSearchState();
          const marked = document.querySelector('#message-list mark.ts-hit.is-current');
          return (state.index === 2
            && document.getElementById('thread-search-count').textContent === '3 of 5'
            && marked?.closest('[data-message-id]')?.getAttribute('data-message-id') === 'm3')
            || ('index ' + state.index + ', counter '
              + document.getElementById('thread-search-count').textContent);
        });

        await add('stepping tells the results window where the search is', async () => {
          states.length = 0;
          // Backwards, onto a hit that is on screen. Stepping forward from here
          // would land on the one that cannot be drawn, and the state would
          // carry a failure rather than a plain position.
          document.getElementById('thread-search-prev').click();
          await settle(250);
          const last = states[states.length - 1];
          return (last && last.chatID === 'c-note' && last.failedID === null && typeof last.currentID === 'string')
            || ('the last state was ' + JSON.stringify(last));
        });

        await add('a hit that cannot be shown is said so, and nobody is moved', async () => {
          const scrolled = [];
          const real = Element.prototype.scrollIntoView;
          Element.prototype.scrollIntoView = function (options) {
            scrolled.push(this);
            try { return real.call(this, options); } catch (e) { return undefined; }
          };
          try {
            await reveal({ chatID: 'c-note', id: 'm9' });
            await settle(300);
          } finally {
            Element.prototype.scrollIntoView = real;
          }
          const note = document.getElementById('thread-search-note').textContent;
          const last = states[states.length - 1];
          return (note.length > 0
            && last && last.currentID === 'm9' && last.failedID === 'm9'
            && !scrolled.some((el) => el.closest('[data-message-id]')?.getAttribute('data-message-id') === 'm9'))
            || ('note "' + note + '", state ' + JSON.stringify(last) + ', scrolled ' + scrolled.length);
        });

        await add('CONTROL: an id the search does not hold is ignored', async () => {
          const before = TS.threadSearchState().index;
          await reveal({ chatID: 'c-note', id: 'not-a-hit' });
          await settle(150);
          return TS.threadSearchState().index === before
            || ('the index moved to ' + TS.threadSearchState().index);
        });

        await add('a reveal fetches a hit only Beeper knows', async () => {
          const scrolled = [];
          const real = Element.prototype.scrollIntoView;
          Element.prototype.scrollIntoView = function (options) {
            scrolled.push(this);
            try { return real.call(this, options); } catch (e) { return undefined; }
          };
          try {
            await reveal({ chatID: 'c-note', id: 'remote-2' });
            await settle(300);
          } finally {
            Element.prototype.scrollIntoView = real;
          }
          const last = states[states.length - 1];
          return (document.querySelector('[data-message-id="remote-2"]') !== null
            && document.getElementById('thread-search-count').textContent === '5 of 5'
            && last && last.currentID === 'remote-2' && last.failedID === null
            && scrolled.some((el) => el.closest('[data-message-id]')?.getAttribute('data-message-id') === 'remote-2'))
            || ('drawn ' + (document.querySelector('[data-message-id="remote-2"]') !== null)
              + ', counter ' + document.getElementById('thread-search-count').textContent
              + ', state ' + JSON.stringify(last) + ', scrolled ' + scrolled.length);
        });

        await add('closing the search closes the results window', async () => {
          const before = closes;
          document.getElementById('thread-search-input')
            .dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
          await settle(200);
          return closes === before + 1 || ('closes went from ' + before + ' to ' + closes);
        });
```

There is deliberately no case here for "a reveal pages back to a hit that is not drawn". With the hits ordered oldest first, a hit the thread has not drawn is always the first one, so the first landing (`goTo(0)`) is what pages for it; a later reveal can only meet a hit that is already drawn, or one that cannot be reached at all. The paging branch of `goTo` - including the rule that it looks for the hit again after paging - is covered by `check:scrollanchor` and its red proof, so it is not duplicated here.

Then, in the source-case block at the bottom of the same file, add a read of the main process and four cases. Next to the existing `const mainSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'main.js'), 'utf8');` add:

```js
  const mainProcessSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'main.js'), 'utf8');
```

and add to `sourceCases`:

```js
    ['the main window can ask for the results window',
      /resultsShow: \(payload\) => invoke\('search:results:show', payload\)/.test(preloadSrc)],
    ['and the main process handles it',
      /ipcMain\.handle\('search:results:show'/.test(ipcSrc)],
    ['the renderer mirror has it too',
      /resultsShow: \(payload\) => window\.beeper\.search\.resultsShow\(payload\)/.test(apiSrc)],
    ['the reveal push is the same channel on both sides',
      /searchResultsReveal: \(fn\) => on\('search:results:reveal', fn\)/.test(preloadSrc)
      && /webContents\.send\('search:results:reveal'/.test(mainProcessSrc)],
```

- [x] **Step 3: Run the check and see the new cases fail**

```
npm run check:syntax --silent
npm run check:threadsearch --silent
```

Expected: the eight new cases fail (`nothing was sent`, `reveal is not a function`, and so on). Every pre-existing case still passes - that is what the extra hit, the sender fields and the remote hit have to be checked against.

- [x] **Step 4: Add the main window's channels to the preload**

In `src/preload/preload.js`, immediately before the `shell: {` group, add:

```js
  search: {
    // The results window. The main window owns the search and the reveal;
    // these three only say what was found, where the search is, and when the
    // search is over.
    resultsShow: (payload) => invoke('search:results:show', payload),
    resultsState: (payload) => invoke('search:results:state', payload),
    resultsClose: () => invoke('search:results:close'),
  },
```

and in the `on` group, after `notificationClick`, add:

```js
    searchResultsReveal: (fn) => on('search:results:reveal', fn),
```

- [x] **Step 5: Mirror them in `src/renderer/js/api.js`**

Immediately before the `shell: {` group, add:

```js
  search: {
    resultsShow: (payload) => window.beeper.search.resultsShow(payload),
    resultsState: (payload) => window.beeper.search.resultsState(payload),
    resultsClose: () => window.beeper.search.resultsClose(),
  },
```

- [x] **Step 6: Teach the thread's search about the window**

In `src/renderer/js/thread-search.js`:

1. The state import becomes:

```js
import { state, chatTitle, selfUserIDFor, upsertMessages } from './state.js';
```

2. In `initThreadSearch`, immediately after the `box.addEventListener('keydown', onKeyDown);` line and the closing brace of that `if`, add:

```js
  // A click in the results window arrives here as a push, and lands through
  // the same path the arrows use. A push handler has nobody to await it, so a
  // failure must not become an unhandled rejection; the note in the thread is
  // where it is said.
  window.beeper?.on?.searchResultsReveal?.((payload) => {
    revealHit(payload?.id).catch(() => {});
  });
```

3. `closeThreadSearch` gains one line before `deps.focusComposer();`:

```js
  closeResults();
```

4. The empty-query branch of `runSearch` gains one line before its `return;`:

```js
    closeResults();
```

5. The end of `runSearch` currently reads:

```js
  applyThreadSearchHighlights();
  if (hits.length) goTo(0);
```

and becomes:

```js
  applyThreadSearchHighlights();
  if (hits.length) await goTo(0);
  showResults();
```

6. `goTo` returns whether it landed, and reports where the search is. Replace its first line and its two endings:

```js
async function goTo(index) {
  const hit = hits[index];
  if (!hit) return;
```

becomes:

```js
async function goTo(index) {
  const hit = hits[index];
  if (!hit) return false;
```

```js
  if (!node) {
    // The reader is left where they are. Moving them somewhere else would be
    // answering a question nobody asked.
    if (note()) note().textContent = 'This match is further back than this chat has loaded.';
    markCurrent(index);
    return;
  }

  deps.scrollToMessage(hit.id);
  markCurrent(index);
}
```

becomes:

```js
  if (!node) {
    // The reader is left where they are. Moving them somewhere else would be
    // answering a question nobody asked.
    if (note()) note().textContent = 'This match is further back than this chat has loaded.';
    markCurrent(index);
    reportState(hit.id);
    return false;
  }

  deps.scrollToMessage(hit.id);
  markCurrent(index);
  reportState(null);
  return true;
}
```

The page-back block and the note line inside it are **not touched**: `tools/scroll-anchor-redproof.js` matches both literally.

7. Add these functions immediately after `goTo` and before `markCurrent`:

```js
/** The id of the hit the conversation is showing, or null. */
function currentHitID() {
  return hits[currentIndex]?.id ?? null;
}

/**
 * Tell the results window where the search is.
 *
 * Every landing reports, so the list's current row follows the counter and the
 * arrows, and a reveal that could not be drawn is said so in both places. It is
 * silent: a list that failed to update is not worth a toast in the thread.
 */
function reportState(failedID = null) {
  const chatID = deps.getChatID();
  if (!chatID) return;
  call(
    () => api.search.resultsState({ chatID, currentID: currentHitID(), failedID: failedID ?? null }),
    { context: 'search results', fallback: null, silent: true },
  );
}

/** True when the hit was written by the reader. */
function isSelfHit(hit) {
  const accountID = hit.accountID || state.chats.get(hit.chatID)?.accountID || null;
  const selfID = accountID ? selfUserIDFor(accountID) : null;
  return Boolean(selfID && hit.senderID && hit.senderID === selfID);
}

/**
 * Hand the hits to the results window.
 *
 * The rows are the search's own hits in the search's own order, so the list
 * and the counter can never disagree about how many there are or which is
 * which. The main process decides whether that opens a window or updates the
 * one that is already open.
 */
function showResults() {
  const chatID = deps.getChatID();
  if (!chatID) return;
  const payload = {
    chatID,
    chatTitle: chatTitle(state.chats.get(chatID)) || 'Conversation',
    query: activeQuery,
    hits: hits.map((hit) => ({ ...hit, isSelf: isSelfHit(hit) })),
    currentID: currentHitID(),
  };
  call(() => api.search.resultsShow(payload), { context: 'search results', fallback: null, silent: true });
}

/** The search is over, so the list that belonged to it goes too. */
function closeResults() {
  call(() => api.search.resultsClose(), { context: 'search results', fallback: null, silent: true });
}

/**
 * Reveal the hit the results window was asked about.
 *
 * A click in the list moves the same current hit the arrows move, through the
 * same path, so nothing about landing on a hit is written twice. An id the
 * search does not hold is ignored: the list and the thread cannot be a search
 * apart, and a stale click must not move the reader anywhere.
 */
export async function revealHit(id) {
  const index = hits.findIndex((hit) => hit.id === String(id ?? ''));
  if (index < 0) return false;
  currentIndex = index;
  await goTo(index);
  return true;
}
```

- [x] **Step 7: Run the checks**

```
npm run check:syntax --silent
npm run check:threadsearch --silent
npm run check:api --silent
npm run check:scrollanchor --silent
node tools/scroll-anchor-redproof.js --dry-run
```

Expected: syntax OK; `check:threadsearch` green with the eight new cases passing and every pre-existing case still passing; `check:api` green; `check:scrollanchor` 22/22; the scroll-anchor dry run still reports every pattern matching exactly once (which is what proves `goTo`'s two guarded lines were not reformatted).

- [x] **Step 8: Commit**

```
git add -- src/preload/preload.js src/renderer/js/api.js src/renderer/js/thread-search.js tools/thread-search-check.js
```

Message file `.commit-msg.txt`:

```
feat(search): a click in the results window reveals that hit

revealHit lands through the same goTo the arrows use, so nothing about
landing on a hit is written twice. Every landing reports where the search
is, so the list's current row follows the counter, and a reveal that could
not be drawn is said so in both places.
```

```
git commit -F .commit-msg.txt
```

Then remove `.commit-msg.txt` with `rm -- "<absolute path>"` as the only command in that call.

---

### Task 5: Both red proofs

A check that has never been seen to fail is not evidence of anything. This task reintroduces each rule in the source, one at a time, and asserts the named case goes red. It also makes `tools/thread-search-redproof.js` refuse to run against a suite that is not green, which it does not do today.

**Files:**
- Modify: `tools/thread-search-redproof.js` (mutations, baseline assertion, `--dry-run`)
- Create: `tools/search-results-redproof.js`
- Modify: `package.json` (one script)

**Interfaces:**
- Consumes: the checks and the source from Tasks 1-4.
- Produces: `npm run check:searchresultsredproof`, and a `tools/thread-search-redproof.js` that exits non-zero when the baseline is not green or a named case is not in it.

- [x] **Step 1: Add the mutations to the thread-search red proof**

In `tools/thread-search-redproof.js`, add these eight entries to `MUTATIONS`, immediately before the existing tolerated entry:

```js
  {
    what: 'a reveal for an id the search does not hold moves the search',
    file: 'module',
    from: '  const index = hits.findIndex((hit) => hit.id === String(id ?? \'\'));\n'
      + '  if (index < 0) return false;\n'
      + '  currentIndex = index;',
    to: '  const index = hits.findIndex((hit) => hit.id === String(id ?? \'\'));\n'
      + '  currentIndex = index;',
    expect: 'CONTROL: an id the search does not hold is ignored',
  },
  {
    what: 'a reveal that cannot be drawn is not reported',
    file: 'module',
    from: '    markCurrent(index);\n    reportState(hit.id);\n    return false;',
    to: '    markCurrent(index);\n    return false;',
    expect: 'a hit that cannot be shown is said so, and nobody is moved',
  },
  {
    what: 'the hits are never handed to the results window',
    file: 'module',
    from: "  call(() => api.search.resultsShow(payload), { context: 'search results', fallback: null, silent: true });",
    to: '',
    expect: 'the search hands its hits to the results window',
  },
  {
    what: 'the reader\'s own hits are not marked as theirs',
    file: 'module',
    from: '  return Boolean(selfID && hit.senderID && hit.senderID === selfID);',
    to: '  return false;',
    expect: 'a hit the reader wrote is marked as theirs',
  },
  {
    what: 'closing the search leaves the results window open',
    file: 'module',
    from: '  closeResults();\n  deps.focusComposer();',
    to: '  deps.focusComposer();',
    expect: 'closing the search closes the results window',
  },
  {
    what: 'stepping does not tell the results window where the search is',
    file: 'module',
    from: '  deps.scrollToMessage(hit.id);\n  markCurrent(index);\n  reportState(null);',
    to: '  deps.scrollToMessage(hit.id);\n  markCurrent(index);',
    expect: 'stepping tells the results window where the search is',
  },
  {
    what: 'clearing the query leaves the results window open',
    file: 'module',
    from: '    closeResults();\n    return;',
    to: '    return;',
    expect: 'clearing the query closes the results window',
  },
  {
    // Not a bug. The same value, read without optional chaining.
    what: 'TOLERATED: the current hit id is read without optional chaining',
    file: 'module',
    from: '  return hits[currentIndex]?.id ?? null;',
    to: '  const hit = hits[currentIndex];\n  return hit ? hit.id : null;',
    expect: 'stepping tells the results window where the search is',
    expectGreen: true,
  },
```

- [x] **Step 2: Make the thread-search red proof assert its baseline and support `--dry-run`**

In the same file, replace the block that currently reads:

```js
const before = {};
for (const [k, p] of Object.entries(FILES)) before[k] = hash(p);

let caught = 0;
let tolerated = 0;
const holes = [];
const expected = MUTATIONS.filter((m) => !m.expectGreen).length;
console.log(`baseline: ${runCheck().out.match(/(\d+\/\d+) checks passed/)?.[1] || '?'}\n`);
```

with:

```js
const before = {};
for (const [k, p] of Object.entries(FILES)) before[k] = hash(p);

const holes = [];

// ---------------------------------------------------------------------------
// The patterns
// ---------------------------------------------------------------------------
// Every mutation is tried against the real files before anything is run, so a
// pattern that no longer matches is found in a second rather than after the
// whole proof has been round the loop. `--dry-run` stops here.

const unmatched = [];
for (const m of MUTATIONS) {
  const edit = applyEdit(fs.readFileSync(FILES[m.file], 'utf8'), m.from, m.to);
  if (!edit.ok) unmatched.push(`${m.what} -- ${edit.why}`);
}
if (unmatched.length) {
  console.log('PATTERNS FAILED');
  for (const u of unmatched) console.log(`  - ${u}`);
  process.exit(1);
}
console.log(`${MUTATIONS.length} mutation patterns match the source exactly once`);
if (process.argv.includes('--dry-run')) process.exit(0);

// ---------------------------------------------------------------------------
// The baseline
// ---------------------------------------------------------------------------
// A mutation "caught" against a case that was already red proves nothing, so
// the suite has to be green and every named case has to be PASS in it.

const baseline = runCheck();
const counts = baseline.out.match(/(\d+)\/(\d+) checks passed/);
if (!counts) {
  console.log('BASELINE FAILED\n      the suite did not print a count');
  process.exit(1);
}
if (baseline.code !== 0 || counts[1] !== counts[2]) {
  console.log(`BASELINE FAILED\n      it printed ${counts[1]}/${counts[2]} checks passed`);
  process.exit(1);
}
console.log(`baseline  ${counts[1]}/${counts[2]} checks passed`);

for (const m of MUTATIONS) {
  const verdict = verdictFor(baseline.out, m.expect);
  if (verdict === 'PASS') continue;
  const state = verdict === null ? 'not in the baseline' : 'already ' + verdict;
  holes.push(`${m.what} -- "${m.expect}" is ${state}`);
  console.log(`HOLE  ${m.what}\n      "${m.expect}" is ${state}`);
}

if (holes.length) {
  console.log('\nThe baseline does not prove these mutations, so the proof cannot run.');
  process.exit(1);
}
console.log('');

let caught = 0;
let tolerated = 0;
const expected = MUTATIONS.filter((m) => !m.expectGreen).length;
```

- [x] **Step 3: Write the results-window red proof**

`tools/search-results-redproof.js`, CRLF, with exactly this content:

```js
/**
 * Red proof for check:searchresults.
 *
 * The results window is a second window that opens by itself while a query is
 * being typed, and a list that must never disagree with the counter in the
 * thread. Both of those are small rules that rot quietly: a `show()` where a
 * `showInactive()` was, a row built from markup, a current row that is never
 * moved, a relay that stops relaying.
 *
 * Every mutation below breaks one of those rules in the source and asserts
 * that the named case in check:searchresults fails. A mutation that leaves the
 * suite green is reported as a hole, because it means that rule is not
 * load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay green.
 *
 * The baseline is asserted. A mutation "caught" against a case that was
 * already red proves nothing, so the suite has to be green and every named
 * case has to be PASS in it, or the proof refuses to run.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/search-results-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');

const ROOT = path.join(__dirname, '..');
const FILES = {
  page: path.join(ROOT, 'src', 'renderer', 'js', 'search-results.js'),
  preload: path.join(ROOT, 'src', 'preload', 'search-results.js'),
  main: path.join(ROOT, 'src', 'main', 'main.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
 *
 * The repository is mostly CRLF, so a literal written with \n would silently
 * not match, every mutation would report SKIP, and the suite would look green
 * for the wrong reason.
 */
function applyEdit(original, from, to) {
  for (const pattern of [from, from.replace(/\n/g, '\r\n')]) {
    if (pattern !== from && !original.includes('\r\n')) continue;
    const count = original.split(pattern).length - 1;
    if (count === 1) return { ok: true, text: original.replace(pattern, to) };
    if (count > 1) return { ok: false, why: 'pattern appears ' + count + ' times' };
  }
  return { ok: false, why: 'pattern not found' };
}

const MUTATIONS = [
  {
    what: 'a new search adds its rows to the old ones',
    file: 'page',
    from: '  clear(listEl);\n  const hits = Array.isArray(payload.hits) ? payload.hits : [];',
    to: '  const hits = Array.isArray(payload.hits) ? payload.hits : [];',
    expect: 'a new search replaces the rows',
  },
  {
    what: 'a row is built from the message as markup',
    file: 'page',
    from: "  const text = el('div', { class: 'result-text', text: hit.text ?? '' });",
    to: "  const text = el('div', { class: 'result-text', html: hit.text ?? '' });",
    expect: 'CONTROL: message markup is drawn as text, not as elements',
  },
  {
    what: 'the current row is never marked',
    file: 'page',
    from: "    row.classList.toggle('is-current', row.dataset.hitId === wanted);",
    to: "    row.classList.remove('is-current');",
    expect: 'the row the conversation is showing is marked',
  },
  {
    what: 'a reveal that failed is not said so',
    file: 'page',
    from: "  noteEl.textContent = state.failedID ? FAILED_NOTE : '';",
    to: "  noteEl.textContent = '';",
    expect: 'a reveal that failed is said so',
  },
  {
    what: 'a state push for another conversation is applied',
    file: 'page',
    from: '  if (!payload || !state || state.chatID !== payload.chatID) return;\n',
    to: '',
    expect: 'CONTROL: a state push for another conversation is ignored',
  },
  {
    // The plan renames the exposure outright. That leaves the page with no
    // bridge at all, and the suite then dies on its own unguarded click
    // before it has printed a single case, so the named case never appears.
    // Giving the dialog the app's name as well keeps the page working and
    // still breaks the rule: the dialog must not reach the app bridge.
    what: 'the dialog is given the app bridge',
    file: 'preload',
    from: "contextBridge.exposeInMainWorld('searchResults', {",
    to: "contextBridge.exposeInMainWorld('beeper', { chats: () => [] });\n"
      + "contextBridge.exposeInMainWorld('searchResults', {",
    expect: 'the dialog cannot reach the app bridge',
  },
  {
    what: 'the results window takes the focus when it opens',
    file: 'main',
    from: '    if (!win.isDestroyed()) win.showInactive();',
    to: '    if (!win.isDestroyed()) win.show();',
    expect: 'it never takes the focus when it opens',
  },
  {
    what: 'the results window remembers the main window\'s bounds',
    file: 'main',
    from: '  const saved = services?.settings?.read().searchResultsBounds;',
    to: '  const saved = services?.settings?.read().windowBounds;',
    expect: 'the bounds are remembered under a key of their own',
  },
  {
    what: 'the relay to the main window is dropped',
    file: 'main',
    from: "    mainWindow.webContents.send('search:results:reveal', {",
    to: "    mainWindow.webContents.send('search:results:reveal:dropped', {",
    expect: 'the relay reaches the main window',
  },
  {
    // That line is in two places: the bridge's own close() and the main
    // window's closed handler. A pattern has to match exactly once, so the
    // line under it is part of the anchor, and it is the closed handler the
    // named case is about.
    what: 'the dialog is left open when the main window closes',
    file: 'main',
    from: '    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();\n'
      + '    resultsWindow = null;\n',
    to: '    resultsWindow = null;\n',
    expect: 'the dialog goes when the main window closes',
  },
  {
    // Not a bug. The same string, built with a template literal. The space
    // after the count has to go: the original runs the count straight into
    // the word, and the word carries a leading space of its own, so a space
    // in the literal would make it two.
    what: 'TOLERATED: the summary is built with a template literal',
    file: 'page',
    from: "  return count + (count === 1 ? ' match' : ' matches') + ' for \"' + p.query + '\"';",
    to: "  return `${count}${count === 1 ? ' match' : ' matches'} for \"${p.query}\"`;",
    expect: 'the summary counts the hits and names the query',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync('npm.cmd', ['run', 'check:searchresults', '--silent'], {
      cwd: ROOT, encoding: 'utf8', timeout: 300000, shell: true, windowsHide: true,
    });
    return { code: 0, out };
  } catch (err) {
    return {
      code: typeof err.status === 'number' ? err.status : 1,
      out: String(err.stdout || '') + String(err.stderr || ''),
    };
  }
}

/** The verdict for the one named check, ignoring every other line. */
function verdictFor(out, name) {
  for (const line of out.split(/\r?\n/)) {
    const clean = line.replace(/\x1b\[[0-9;]*m/g, '').trim();
    if (!clean.startsWith('PASS') && !clean.startsWith('FAIL')) continue;
    const rest = clean.slice(5).trim();
    const detail = rest.indexOf('  [');
    const printed = detail === -1 ? rest : rest.slice(0, detail);
    if (printed === name) return clean.startsWith('FAIL') ? 'FAIL' : 'PASS';
  }
  return null;
}

const before = {};
for (const [k, p] of Object.entries(FILES)) before[k] = hash(p);

const holes = [];

// ---------------------------------------------------------------------------
// The patterns
// ---------------------------------------------------------------------------

const unmatched = [];
for (const m of MUTATIONS) {
  const edit = applyEdit(fs.readFileSync(FILES[m.file], 'utf8'), m.from, m.to);
  if (!edit.ok) unmatched.push(`${m.what} -- ${edit.why}`);
}
if (unmatched.length) {
  console.log('PATTERNS FAILED');
  for (const u of unmatched) console.log(`  - ${u}`);
  process.exit(1);
}
console.log(`${MUTATIONS.length} mutation patterns match the source exactly once`);
if (process.argv.includes('--dry-run')) process.exit(0);

// ---------------------------------------------------------------------------
// The baseline
// ---------------------------------------------------------------------------

const baseline = runCheck();
const counts = baseline.out.match(/(\d+)\/(\d+) checks passed/);
if (!counts) {
  console.log('BASELINE FAILED\n      the suite did not print a count');
  process.exit(1);
}
if (baseline.code !== 0 || counts[1] !== counts[2]) {
  console.log(`BASELINE FAILED\n      it printed ${counts[1]}/${counts[2]} checks passed`);
  process.exit(1);
}
console.log(`baseline  ${counts[1]}/${counts[2]} checks passed`);

for (const m of MUTATIONS) {
  const verdict = verdictFor(baseline.out, m.expect);
  if (verdict === 'PASS') continue;
  const state = verdict === null ? 'not in the baseline' : 'already ' + verdict;
  holes.push(`${m.what} -- "${m.expect}" is ${state}`);
  console.log(`HOLE  ${m.what}\n      "${m.expect}" is ${state}`);
}

if (holes.length) {
  console.log('\nThe baseline does not prove these mutations, so the proof cannot run.');
  process.exit(1);
}
console.log('');

let caught = 0;
let tolerated = 0;
const expected = MUTATIONS.filter((m) => !m.expectGreen).length;

for (const m of MUTATIONS) {
  const target = FILES[m.file];
  const original = fs.readFileSync(target, 'utf8');
  let applied = false;
  try {
    const edit = applyEdit(original, m.from, m.to);
    if (!edit.ok) {
      holes.push(`${m.what} -- ${edit.why}`);
      console.log(`SKIP  ${m.what}\n      ${edit.why}`);
      continue;
    }
    fs.writeFileSync(target, edit.text, 'utf8');
    applied = true;

    const { out } = runCheck();
    const verdict = verdictFor(out, m.expect);
    if (verdict === null) {
      holes.push(`${m.what} -- "${m.expect}" never printed`);
      console.log(`HOLE  ${m.what}\n      the named check never printed`);
    } else if (m.expectGreen) {
      if (verdict === 'PASS') {
        tolerated++;
        console.log(`TOLERATED  ${m.what}\n      stayed green, as it should`);
      } else {
        holes.push(`${m.what} -- went red on a neutral rewrite, so it is pinned to the code`);
        console.log(`HOLE  ${m.what}\n      went red on a neutral rewrite`);
      }
    } else if (verdict === 'FAIL') {
      caught++;
      console.log(`RED   ${m.what}\n      "${m.expect}" failed as it should`);
    } else {
      holes.push(`${m.what} -- "${m.expect}" stayed green`);
      console.log(`HOLE  ${m.what}\n      "${m.expect}" stayed green`);
    }
  } finally {
    if (applied) fs.writeFileSync(target, original, 'utf8');
    const now = hash(target);
    if (now !== before[m.file]) {
      console.log(`\nRESTORE FAILED for ${path.basename(target)}`);
      process.exit(1);
    }
  }
}

console.log(`\n${caught}/${expected} mutations caught by the check they were written for`);
console.log(`${tolerated}/${MUTATIONS.length - expected} neutral rewrites tolerated (not re-pinned)`);
if (holes.length) {
  console.log('\nHoles:');
  for (const h of holes) console.log(`  - ${h}`);
  process.exit(1);
}
process.exit(0);
```

- [x] **Step 4: Add the script**

In `package.json`, immediately after the `check:searchresults` line, add:

```json
    "check:searchresultsredproof": "node tools/search-results-redproof.js",
```

Keep the file LF.

- [x] **Step 5: Prove both, dry run first**

```
npm run check:syntax --silent
node tools/search-results-redproof.js --dry-run
node tools/thread-search-redproof.js --dry-run
```

Expected: both print that every mutation pattern matches the source exactly once, and exit 0 without running anything. If a pattern does not match, the source in this plan and the source in the tree disagree: fix the plan's code, not the pattern.

- [x] **Step 6: Run both proofs for real**

**Do not edit any file while these run.** Each one rewrites source files and restores them.

```
node tools/thread-search-redproof.js
node tools/search-results-redproof.js
```

Expected: the thread-search proof reports `18/18 mutations caught` and `2/2 neutral rewrites tolerated` (12 existing, of which one is tolerated, plus the 8 added, of which one is tolerated); the results proof reports `14/14 mutations caught` and `1/1 neutral rewrites tolerated`. Both exit 0, and `git status --short` afterwards shows only the files this task added.

- [x] **Step 7: Commit**

```
git add -- package.json tools/thread-search-redproof.js tools/search-results-redproof.js
```

Message file `.commit-msg.txt`:

```
test(search): both red proofs, and the thread one now asserts its baseline

A rule nothing has been seen to break is not evidence. The new proof covers
the results window; the thread proof gains the new rules and refuses to run
against a suite that is not green.
```

```
git commit -F .commit-msg.txt
```

Then remove `.commit-msg.txt` with `rm -- "<absolute path>"` as the only command in that call.

---

### Task 6: Docs, the whole sweep, and one commit

**Files:**
- Modify: `specs/2026-12-04-search-results-window-design.md`
- Modify: `README.md`
- Modify: `HANDOFF-betterbeeper.md`
- Modify: `specs/2026-12-04-search-results-window-plan.md` (tick the boxes as they are done)

**Interfaces:**
- Consumes: everything above.
- Produces: a tree that is green end to end and committed, and nothing pushed.

- [x] **Step 1: Write the refinements back into the spec**

In `specs/2026-12-04-search-results-window-design.md`:

1. Replace the channel table with:

```markdown
| Channel | Direction | Payload | Purpose |
| --- | --- | --- | --- |
| `search:results:show` | main window to main | `{ chatID, chatTitle, query, hits, currentID }` | Create or update the dialog. Never takes focus. |
| `search:results:state` | main window to main | `{ chatID, currentID, failedID }` | Relayed to the dialog as a state push. `failedID` is null unless the last reveal attempt failed. |
| `search:results:close` | main window to main | none | Close the dialog: the search closed, or the chat changed. |
| `search:results:current` | dialog to main | none | The payload the dialog missed, asked for on load and on reload. |
| `search:results:goto` | dialog to main | the hit id, as a string | Relayed to the main window as `search:results:reveal`. |
| `search:results:reveal` | main to main window (push) | `{ chatID, id }` | The main window reveals that hit. |
| `search:results:update` | main to dialog (push) | `{ kind: 'payload', ... }` or `{ kind: 'state', ... }` | One channel for both, so the dialog's preload stays at three entries. |
```

2. Replace the three bullets under the table with:

```markdown
- The main window's side is `window.beeper.search.resultsShow` /
  `resultsState` / `resultsClose` and `window.beeper.on.searchResultsReveal`,
  mirrored in `src/renderer/js/api.js` so `check:api` stays honest.
- The dialog gets a preload of its own, `src/preload/search-results.js`,
  exposing exactly three things under a name of its own (`current`, `goto`,
  `onUpdate`). It deliberately does not expose `window.beeper`: this window has
  no business reaching the chats, the messages or the settings, and
  `check:api` would otherwise demand those channels of the main preload.
- The payload is stored in the main process, so a dialog that loads late, or
  is reloaded, asks for it rather than being sent it into a page that is not
  listening yet. The main process adds `theme` from settings; the main window
  adds `isSelf` to each row, because a hit from the store carries a sender id
  and no `isSender`. Neither changes the count, the order or the ids.
- `revealHit(id)` is a new export of `thread-search.js`: it finds the hit by
  id, makes it current, and hands it to the existing `goTo`. Nothing about
  landing on a hit is written twice.
```

3. In the interface table, change the summary row's description to:

```markdown
| Summary | `#results-summary` | `12 matches for "battery"`, `1 match for "drawer"`, `No matches`, or `Searching...`. |
```

and the row description to:

```markdown
| Row | `.result-row` | Carries `data-hit-id`. Sender (`You` for the reader's own message, `Unknown` when the hit has no name), the time the message was sent, and the message text with the matches marked. Clicking it reveals that hit. |
```

4. In "Failure handling", replace the `No hits` row with these two:

```markdown
| A first search with no hits | No window opens. There is nothing to list, and the thread's counter already says `No matches`. |
| A search that finds nothing while the dialog is open | The summary says `No matches` and the list is emptied. |
| The query is cleared | The dialog closes: the search is over. |
```

- [x] **Step 2: README**

Three edits.

1. In the check list, immediately after the line that reads:

```
npm run check:scrollanchorredproof # each of those rules is load-bearing: break one in the source and its case goes red
```

add:

```
npm run check:searchresults # the results window lists what the search found, and a click reveals that hit
npm run check:searchresultsredproof # each of those rules is load-bearing: break one in the source and its case goes red
npm run check:threadsearchredproof # each of those rules is load-bearing: break one in the source and its case goes red
```

2. Under `## Features`, immediately after the line that reads:

```
- Send, edit, delete, and emoji-react to messages
```

add:

```
- Searching inside a conversation opens a second window listing every match, oldest first. Clicking one
  scrolls the conversation to that message; the counter, the arrows and Enter in the thread keep working
  exactly as they did. It opens by itself as soon as a search has hits, never takes the focus, stays on
  top, and closes with the search
```

3. In `### Behaviours that are easy to break`, immediately after the bullet that begins `**A debounced page load outlives a chat switch.**` and ends `timer fires.`, add:

```
- **A second window that opens by itself must not take the focus.** The results window is shown with
  `showInactive()` on `ready-to-show`, never with `show()`: the query is being typed into the thread,
  and a window that stole the caret would take the next keystroke out of it. `check:searchresults`
  reads the window's own source for that, because opening the real window to see whether it took the
  focus would put a window on the desktop.
- **A list that keeps state of its own drifts from the counter it belongs to.** The results window
  draws the payload it was given and nothing else: the rows are the search's own hits in the search's
  own order, and the current row arrives as a push. It keeps no count of its own - the number in its
  summary is the payload's own hit count, and the rows are in the order the payload gave them - so the
  list and the `3 of 12` in the thread cannot disagree about how many there are or which is which.
```

- [x] **Step 3: HANDOFF**

Three edits to `HANDOFF-betterbeeper.md`.

1. Replace the header paragraph (the one that begins `Last updated 2026-12-04`) with:

```
Last updated 2026-12-04, with the search results collected into a window of
their own: a second, draggable window that opens by itself as soon as a
conversation's search has hits, lists every match oldest first, and scrolls
the conversation to the one that is clicked. Committed, **not pushed and not
released** - a push to `main` needs a release behind it.
```

2. In `## Git state`, replace the contents of the fenced commit list with the output of `git log --oneline -8`, and leave the sentence above it as it is.

3. Immediately before `## Still outstanding`, add:

```
### The search results have a window of their own

The in-conversation search found the hits and then threw the list away: the
row under the thread header said `3 of 12`, and the only way through them was
Enter, Shift+Enter or the two arrows. The ask was to collect the found
sections into a dialog of their own and let a click scroll the conversation to
one, with the dialog as a separate, draggable window.

What was built:

- **A real second window**, not a panel drawn over the thread: framed, movable,
  resizable, always on top, off the taskbar, and a child of the main window so
  it goes away with the app. It is shown with `showInactive()` on
  `ready-to-show`, so opening it never takes the caret out of the composer
  while a query is being typed.
- **The list holds no state.** The rows are the search's own hits in the
  search's own order, and the current row arrives as a push, so the list and
  the counter cannot disagree. A click sends that hit's id to the main window,
  which runs the reveal it already had: page back, fetch, scroll, mark current.
  A hit that cannot be shown is said so in both places and the reader is not
  moved.
- **The highlighter moved** to `src/renderer/js/search-highlight.js`, which
  imports nothing, so the list window marks the same words the thread marks
  without dragging the thread's state and API bridge in with it.
  `thread-search.js` re-exports it, so `check:threadsearch` keeps working.
  The check itself did not stand still: it grew by fourteen cases, and its red
  proof grew by eight mutations, a baseline gate that refuses to run against a
  suite that is not green, and a `--dry-run`.
- **The dialog's bridge is three entries** - `current`, `goto`, `onUpdate` -
  and deliberately not `window.beeper`: this window has no business reaching
  the chats, the messages or the settings.

What proves it: `npm run check:searchresults` loads the real page with the real
preload into a window that is never shown, drives the pushes and a real click,
and asserts the main-process plumbing from source text - the window options,
the remembered bounds, the `showInactive`, the relay in both directions - since
opening the real window to measure it would put a window on the desktop. Its
red proof, `npm run check:searchresultsredproof`, reintroduces each of those
rules in the source and asserts the named case goes red.
```

- [x] **Step 4: Validate and run the whole sweep**

First, wire the thread-search red proof into `package.json`. It carries eight
new mutations and a baseline gate, and a proof nobody runs proves nothing. Put
it immediately after the `check:threadsearch` line, the way
`check:searchresultsredproof` sits after `check:searchresults`:

```json
    "check:threadsearchredproof": "node tools/thread-search-redproof.js",
```

Keep the file LF.

Then validate:

```
npm run check:syntax --silent
npm run check:ascii --silent
```

Then the sweep, in three batches so no single command outlives its foreground
window. **Do not edit any file while it runs**: it contains both red proofs,
which rewrite source files and restore them.

```powershell
$suites = (Get-Content package.json -Raw | ConvertFrom-Json).scripts.PSObject.Properties.Name |
  Where-Object { $_ -like 'check:*' -and $_ -notin @('check:live','check:paste-live','check:imagecopy-live','check:sendrace','check:all') }
$batches = @(@($suites[0..24]), @($suites[25..49]), @($suites[50..($suites.Count - 1)]))
foreach ($batch in $batches) { node tools/run-all-checks.js @batch }
```

Expected: `25/25`, `23/25` and `24/25 suites passed` - 75 in all, the 72 that
were there plus `check:searchresults`, `check:searchresultsredproof` and
`check:threadsearchredproof`. Three of them are red, and all three are about
the branch rather than about the search results:

- `check:released` is red because the branch is ahead of the newest tag with
  no release behind it. That is the rule this plan's Step 6 describes, and
  cutting a release is Scott's call.
- `check:prune` is red for the same reason: its baseline is `check:released`,
  and `tools/prune-redproof.js` gives up when the baseline is not green.
- `check:scrollanchorredproof` needs longer than the sweep allows one suite.
  `tools/run-all-checks.js` gives a suite 900 seconds, and this one runs the
  whole scroll-anchor check once per mutation - 22 of them - so it is still
  working when the runner gives up on it. It is slow, not broken: its
  baseline is green and every mutation it reached was caught. Give that one
  suite a run of its own.

The runner's timeout kills the `npm` wrapper and not the proof behind it, so
a proof that is still working when the runner gives up keeps rewriting the
source afterwards. Look at `git status --short` before running anything else
and put back anything the abandoned proof left behind.

Then run both proofs directly, because the sweep reports a suite only by exit
code:

```
node tools/thread-search-redproof.js
node tools/search-results-redproof.js
git status --short
```

Expected: both proofs exit 0 with no holes, and `git status --short` lists only
the files this plan created or edited, with no source file left modified by a
proof.

- [x] **Step 5: Commit**

```
git add -- specs/2026-12-04-search-results-window-design.md specs/2026-12-04-search-results-window-plan.md README.md HANDOFF-betterbeeper.md package.json
```

Message file `.commit-msg.txt`:

```
docs(search): the results window, what proves it, and the refinements

The spec now says what the plan decided: one push channel to the dialog, the
state report as a request from the main window, the theme and isSelf
enrichment, and what happens when a search finds nothing.
```

```
git commit -F .commit-msg.txt
```

Then remove `.commit-msg.txt` with `rm -- "<absolute path>"` as the only command in that call.

- [x] **Step 6: Stop**

Do not push. Report: the commits made, the suite counts, both red-proof
verdicts, and the git state as it actually is: `main` is ahead of
`origin/main` by the design spec commit `f33962e` with no release behind it,
and this plan's commits sit on the branch `feature/search-results-window`, so
`npm run check:released` will be red until Scott asks for a release. Do not
run `check:released` to find that out: a release is his call.

---

### The fix wave after the whole-branch review

The review of the whole branch found seven things. This is what changed, and
what it now says. The code listings above are the plan as it was written; the
files that changed after it are the ones named here.

**The message shape between the two processes was not pinned.** The main
process builds the state push (`kind: 'state'`, `currentID`, `failedID`) and
gates the window on `resultsPayload.hits`, and every `kind` in the check was a
hand-made fixture driving the page directly. Renaming the channel in
`src/main/main.js` left `check:searchresults` green while the dialog ignored
every push. `tools/search-results-check.js` now reads the state push out of
the main process's own source and asserts four things about it: the `kind`
discriminator, the current id, the failed id, and the `resultsPayload.hits`
gate. `tools/search-results-redproof.js` carries a mutation for each of the
four.

**The spec documented a wire format that does not exist.** `search:results:goto`
carries the hit id as a string, not `{ id }`: the preload sends
`String(id ?? '')` and the main process relays `{ chatID, id }`. The channel
table in the spec, and in Task 6 above, now says so.

**The documents said things that were not true.**

- The scroll-anchor proof has 22 mutations, not 24. The 24 was the number of
  cases in its check.
- The thread red proof did not stand still: it gained eight mutations, a
  baseline gate and a `--dry-run`, and `check:threadsearch` gained fourteen
  cases. The handoff and the spec said "unchanged"; they now say what changed.
- The handoff said `main` is not left ahead of its own tag. It is: one commit
  past `v1.36.3`, the design spec, neither pushed nor released.
- The README said the results window "never counts, sorts or remembers
  anything". It counts the hits in the payload to write the summary; the
  sentence now says that it keeps no count of its own.

**The current row was nearly invisible.** It was drawn with `--accent-soft`,
the same wash as a marked word in the thread, while the thread marks its
current hit with solid `--accent`. It now carries a solid accent edge down its
side, drawn with an inset shadow so the row does not change width, on the same
tokens in both themes.

**A killed proof left the files alone.** Both proofs restored in a `finally`,
which does not run when the process is killed, and this branch already paid
for that: a timed-out suite left an orphaned proof rewriting a source file for
about 25 minutes. Both now hold the files as they were and put them back on a
SIGINT or a SIGTERM, then exit non-zero.

**The check decided its exit code early.** `tools/search-results-check.js`
called `app.exit(0)` before the verdict was computed. It was harmless, but it
read as though the exit code was decided there. It is gone, and the exit code
is the verdict.

The counts after this wave: `check:searchresults` prints `45/45 checks passed`
(26 from Task 2 plus 19 source cases), the results red proof reports `14/14
mutations caught` and `1/1 neutral rewrites tolerated`, and the thread red
proof is unchanged at `18/18` and `2/2`.
