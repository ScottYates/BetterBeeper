/**
 * Dev check: what Ctrl-F searches.
 *
 * The rule is one small module, so it is driven here against the real markup:
 * the conversation's own search row when a conversation is open, the list's
 * search box when none is.
 *
 * The app's own wiring - the menu accelerator, the preload channel and the
 * renderer's keydown - is not loaded by the harness, so it is asserted
 * against the source instead. A channel name is a string on both sides of the
 * bridge, and a typo on one side only leaves both source checks green while
 * the shortcut does nothing at all.
 *
 * Run with `npm run check:findshortcut`.
 */
const fs = require('fs');
const path = require('path');
const os = require('os');
const { pathToFileURL } = require('url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const HARNESS = path.join(__dirname, '.find-shortcut-harness.html');

/** Real markup, real stylesheet, no app scripts. */
function buildHarness() {
  const html = fs.readFileSync(INDEX_HTML, 'utf8');
  const stripped = html
    .replace(/<script\b[\s\S]*?<\/script>/gi, '')
    .replace(/href="styles\.css"/g, 'href="../src/renderer/styles.css"')
    .replace(/(href|src)="\.\//g, '$1="../src/renderer/');
  fs.writeFileSync(HARNESS, stripped);
}

async function main() {
  const { app, BrowserWindow } = require('electron');
  app.setPath('userData', path.join(os.tmpdir(), 'bb-find-shortcut-profile'));
  buildHarness();

  const harness = String.raw`
    (async () => {
      const cases = [];
      const add = async (name, fn) => {
        let ok = false;
        let detail = '';
        try { const r = await fn(); ok = r === true; if (r !== true) detail = String(r); }
        catch (e) { ok = false; detail = e.message; }
        cases.push([name, ok, detail]);
      };

      // A throw anywhere in the body must not take the cases collected so far
      // with it: a harness that dies reports one failure and hides the rest,
      // which is how a broken check looks like a passing one.
      try {
        await body();
      } catch (e) {
        cases.push(['the harness ran to the end', false, e && (e.stack || e.message)]);
      }
      return JSON.stringify(cases);

      async function body() {
        // Nothing here boots the app, so nothing has shown the panes yet. A
        // hidden input cannot take the focus, and the focus is half of what
        // this check is about.
        document.getElementById('connect-screen').hidden = true;
        document.getElementById('app').hidden = false;
        const thread = document.getElementById('thread');
        const row = document.getElementById('thread-search-row');
        const listBox = document.getElementById('search-input');
        const threadBox = document.getElementById('thread-search-input');
        const listRow = document.getElementById('search-row');
        // The list's search row starts collapsed, as it does in the app: only
        // the magnifier has opened it.
        listRow.classList.remove('is-open');
        // Focus alone is not the test. A box inside a collapsed row takes the
        // focus perfectly well and shows the reader nothing at all.
        const settle = (ms) => new Promise((r) => setTimeout(r, ms));
        const onScreen = (node) =>
          node.getBoundingClientRect().height > 0 && getComputedStyle(node).opacity !== '0';

        // The bridge is stubbed so nothing reaches an account or the network.
        const ok = async (data) => ({ ok: true, data });
        window.beeper = {
          on: {},
          search: { resultsShow: () => ok(true), resultsState: () => ok(true), resultsClose: () => ok(true) },
          history: {}, messages: {}, chats: {},
        };

        const F = await import(${JSON.stringify(js('find-shortcut.js'))});
        const S = await import(${JSON.stringify(js('state.js'))});
        const TS = await import(${JSON.stringify(js('thread-search.js'))});
        // The list's own key handling, so Escape is driven through the box
        // rather than through a function nobody presses.
        const SB = await import(${JSON.stringify(js('sidebar.js'))});
        SB.initSidebar({});

        const openConversation = () => { S.state.activeChatID = 'c-note'; thread.hidden = false; };
        const closeConversation = () => { S.state.activeChatID = null; thread.hidden = true; };
        const allSelected = (field) =>
          field.value.length > 0 && field.selectionEnd - field.selectionStart === field.value.length;
        const focusID = () => document.activeElement?.id || 'nothing';

        await add('the rule is a pure function of the conversation that is open', () =>
          (F.findTarget(null) === 'list'
            && F.findTarget('c-note') === 'conversation'
            && F.findTarget('') === 'list')
          || ('null gave ' + F.findTarget(null) + ', an id gave ' + F.findTarget('c-note')
            + ', an empty id gave ' + F.findTarget('')));

        // --- nothing open ---------------------------------------------------

        closeConversation();
        row.hidden = true;
        listBox.value = 'kettle';
        listBox.blur();

        await add('no conversation open: the shortcut means the list search', () => {
          const target = F.runFind();
          return (target === 'list'
            && document.activeElement === listBox
            && row.hidden === true)
            || ('target ' + target + ', focus on ' + focusID() + ', row hidden ' + row.hidden);
        });

        await add('the list search row is on screen, not collapsed', async () => {
          listRow.classList.remove('is-open');
          listBox.blur();
          F.runFind();
          // The row opens with a transition, so it is measured once that has
          // finished rather than at the instant the class landed.
          await settle(250);
          return onScreen(listRow)
            || ('the row is ' + listRow.getBoundingClientRect().height + 'px tall, opacity '
              + getComputedStyle(listRow).opacity);
        });

        await add('the list box has its text selected', () => {
          listBox.blur();
          F.runFind();
          return allSelected(listBox)
            || ('selected ' + listBox.selectionStart + '-' + listBox.selectionEnd
              + ' of ' + listBox.value.length);
        });

        // --- a conversation open --------------------------------------------

        openConversation();
        threadBox.value = 'batt';
        threadBox.blur();

        await add('a conversation open: the shortcut means the conversation search', () => {
          const target = F.runFind();
          return (target === 'conversation'
            && document.activeElement === threadBox
            && row.hidden === false
            && onScreen(row))
            || ('target ' + target + ', focus on ' + focusID() + ', row hidden ' + row.hidden
              + ', row on screen ' + onScreen(row));
        });

        await add('the conversation box has its text selected', () => {
          threadBox.blur();
          F.runFind();
          return allSelected(threadBox)
            || ('selected ' + threadBox.selectionStart + '-' + threadBox.selectionEnd
              + ' of ' + threadBox.value.length);
        });

        await add('pressing it again keeps the row open and keeps the focus there', () => {
          const target = F.runFind();
          return (target === 'conversation'
            && row.hidden === false
            && document.activeElement === threadBox)
            || ('target ' + target + ', focus on ' + focusID() + ', row hidden ' + row.hidden);
        });

        await add('CONTROL: a conversation open leaves the list box alone', () => {
          listBox.blur();
          F.runFind();
          return document.activeElement !== listBox || 'the list box took the focus';
        });

        // --- back to nothing open -------------------------------------------

        await add('closing the conversation sends the shortcut back to the list', async () => {
          TS.closeThreadSearch();
          closeConversation();
          listRow.classList.remove('is-open');
          const target = F.runFind();
          await settle(250);
          return (target === 'list'
            && document.activeElement === listBox
            && row.hidden === true
            && onScreen(listRow))
            || ('target ' + target + ', focus on ' + focusID() + ', row hidden ' + row.hidden
              + ', list row on screen ' + onScreen(listRow));
        });

        // --- Escape takes a search back --------------------------------------

        await add('escape in the list box cancels the search', async () => {
          // A search that is running, with the cursor in the box, which is
          // where Ctrl-K and Ctrl-F leave it.
          S.state.searchQuery = 'kettle';
          listBox.value = 'kettle';
          SB.focusSearch();
          // The row collapses with a transition, and a transition does not
          // advance in a window that is never shown. Turning it off measures
          // the rule rather than the animation.
          listRow.style.transition = 'none';
          try {
            listBox.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
            await settle(60);
            return (SB.hasSearch() === false
              && listBox.value === ''
              && document.activeElement !== listBox
              && !onScreen(listRow))
              || ('hasSearch ' + SB.hasSearch() + ', box "' + listBox.value + '", focus on '
                + focusID() + ', row on screen ' + onScreen(listRow));
          } finally {
            listRow.style.transition = '';
          }
        });
      }
    })()
  `;

  await app.whenReady();
  harnessGuard(app, { label: 'check:findshortcut' });
  const win = new BrowserWindow({ show: false });
  await win.loadFile(HARNESS);
  let harnessCases;
  try {
    const result = await win.webContents.executeJavaScript(harness, true);
    harnessCases = JSON.parse(result);
  } catch (err) {
    harnessCases = [['the browser harness ran to the end', false, err.message]];
  }
  app.exit(0);

  // The wiring across the processes, read out of the source.
  const read = (rel) => fs.readFileSync(path.join(ROOT, rel), 'utf8');
  const mainProcessSrc = read('src/main/main.js');
  const preloadSrc = read('src/preload/preload.js');
  const rendererSrc = read('src/renderer/js/main.js');
  const sidebarSrc = read('src/renderer/js/sidebar.js');

  const menuChannel = (mainProcessSrc.match(/accelerator: 'CmdOrCtrl\+F',\s*click: send\('([^']+)'\)/) || [])[1];
  const preloadChannel = (preloadSrc.match(/menuFind: \(fn\) => on\('([^']+)', fn\)/) || [])[1];

  const sourceCases = [
    ['the Ctrl-F menu item sends the find channel',
      menuChannel === 'menu:find',
      `it sends "${menuChannel}"`],
    ['the preload listens on that same channel',
      Boolean(preloadChannel) && preloadChannel === menuChannel,
      `the preload listens on "${preloadChannel}", the menu sends "${menuChannel}"`],
    ['the renderer answers that channel with the rule',
      /window\.beeper\.on\.menuFind\(\(\) => runFind\(\)\)/.test(rendererSrc)],
    ['the renderer answers Ctrl-F itself',
      /\(event\.metaKey \|\| event\.ctrlKey\) && event\.key === 'f'\)\s*\{\s*event\.preventDefault\(\);\s*runFind\(\);/
        .test(rendererSrc)],
    ['the Ctrl-K menu item still sends the list search channel',
      /accelerator: 'CmdOrCtrl\+K',\s*click: send\('menu:focusSearch'\)/.test(mainProcessSrc)],
    ['the renderer still answers Ctrl-K with the list search',
      /event\.key === 'k'\)\s*\{\s*event\.preventDefault\(\);\s*focusSearch\(\);/.test(rendererSrc)],
    ['the menu label is still Search',
      /label: 'Search',\s*accelerator: 'CmdOrCtrl\+F'/.test(mainProcessSrc)],
    ['the list box cancels its own search on Escape',
      /if \(event\.key === 'Escape'\) \{\s*event\.preventDefault\(\);\s*cancelSearch\(\);/.test(sidebarSrc)],
    ['the global Escape handler cancels an open conversation search',
      /if \(isThreadSearchOpen\(\)\) \{\s*event\.preventDefault\(\);\s*closeThreadSearch\(\);/.test(rendererSrc)],
    ['the global Escape handler cancels a running list search',
      /if \(hasSearch\(\)\) \{\s*event\.preventDefault\(\);\s*cancelSearch\(\);/.test(rendererSrc)],
    ['and it takes the search back before it closes the chat',
      rendererSrc.indexOf('if (hasSearch())') !== -1
        && rendererSrc.indexOf('if (hasSearch())') < rendererSrc.indexOf('closeActiveChat();'),
      'the search is not undone before the chat is closed'],
  ].map(([name, ok, detail]) => [name, ok, detail || '']);

  const cases = harnessCases.concat(sourceCases);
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
