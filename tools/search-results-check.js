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

  // The state push the main process sends to the dialog, read as one block.
  // The shape of that message is the contract between the two processes: the
  // dialog matches on its kind and reads the two ids out of it, so a rename
  // on this side leaves the dialog ignoring every push while the page itself
  // is still driven green by hand-made fixtures.
  const statePush = (resultsSrc.match(/return pushResultsUpdate\(\{[\s\S]*?\}\);/) || [''])[0];

  const dialogChannels = [...preloadSrc.matchAll(/invoke\('([^']+)'/g)].map((m) => m[1]).sort();
  const handledChannels = ['search:results:current', 'search:results:goto']
    .filter((channel) => ipcSrc.includes("ipcMain.handle('" + channel + "'"))
    .sort();

  return [
    ['the results window is a real second window',
      /new BrowserWindow\(\{[\s\S]*?frame: true[\s\S]*?movable: true[\s\S]*?resizable: true[\s\S]*?alwaysOnTop: true[\s\S]*?skipTaskbar: true[\s\S]*?show: false/.test(resultsSrc)],
    ['a search with no hits opens no window',
      /if \(!\(resultsPayload\.hits \|\| \[\]\)\.length\) return false;/.test(resultsSrc),
      'the slice reads ' + ((resultsSrc.match(/if \(!\(resultsPayload\.hits[^\n]*/) || [])[0] || 'no hits gate at all')],
    ['it belongs to the main window and has a preload of its own',
      /parent: mainWindow/.test(resultsSrc)
        && /preload: path\.join\(__dirname, '\.\.', 'preload', 'search-results\.js'\)/.test(resultsSrc)
        && /contextIsolation: true/.test(resultsSrc)
        && /nodeIntegration: false/.test(resultsSrc)],
    ['it has a minimum size of its own',
      /const RESULTS_MIN_WIDTH = 320;/.test(resultsSrc)
        && /const RESULTS_MIN_HEIGHT = 240;/.test(resultsSrc)
        && /new BrowserWindow\(\{[\s\S]*?minWidth: RESULTS_MIN_WIDTH,\s*minHeight: RESULTS_MIN_HEIGHT,[\s\S]*?title: 'Matches',/.test(resultsSrc)],
    ['it never takes the focus when it opens',
      /showInactive\(\)/.test(resultsSrc) && !/\.show\(\)/.test(resultsSrc) && !/\.focus\(\)/.test(resultsSrc)],
    ['the bounds are remembered under a key of their own',
      /settings\?\.read\(\)\.searchResultsBounds/.test(resultsSrc)
        && /searchResultsBounds: \{/.test(resultsSrc)
        && !/\bwindowBounds\b/.test(resultsSrc)],
    ['and the geometry rule is the app\'s own',
      /resolveWindowBounds\(saved, displayList\(\), \{[^}]*?minWidth: RESULTS_MIN_WIDTH[^}]*?minHeight: RESULTS_MIN_HEIGHT/.test(resultsSrc)],
    ['the relay reaches the main window',
      /webContents\.send\('search:results:reveal',/.test(resultsSrc)],
    ['and the pushes reach the dialog',
      /webContents\.send\('search:results:update',/.test(resultsSrc)],
    ['the state push says what kind of push it is',
      /kind: 'state',/.test(statePush),
      'the state push reads ' + ((statePush.match(/kind: '[a-z0-9]+'/) || [])[0] || 'no kind at all')],
    ['the state push carries the current hit',
      /currentID: payload\.currentID \?\? null,/.test(statePush),
      'the state push reads ' + ((statePush.match(/currentID: [^\n,]*/) || [])[0] || 'no currentID at all')],
    ['the state push carries the failed hit',
      /failedID: payload\.failedID \?\? null,/.test(statePush),
      'the state push reads ' + ((statePush.match(/failedID: [^\n,]*/) || [])[0] || 'no failedID at all')],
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
      /exposeInMainWorld\('searchResults'/.test(preloadSrc) && !/exposeInMainWorld\('beeper/.test(preloadSrc)],
    ['the bounds key is a setting',
      /searchResultsBounds: null/.test(settingsSrc)],
  ].map(([name, ok, detail]) => [name, ok === true, detail || '']);
}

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

  for (const [name, ok, detail] of sourceCases()) cases.push([name, ok, detail]);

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
