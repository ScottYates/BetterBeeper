/**
 * Dev check: which rows of a conversation are drawn.
 *
 * The rule is pure, so it is driven here without a thread, a store or a
 * window. The cases that need a real thread are added by the tasks that
 * change it.
 *
 * The second half drives the real thread against the real markup, so a
 * window the thread draws wrongly fails here rather than in a conversation
 * nobody opened. The DOM is generated from the real index.html, so the check
 * cannot drift from the app, and the API boundary is stubbed so no account
 * and no network are needed.
 *
 * Run with `npm run check:threadwindow`.
 */
const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { pathToFileURL } = require('url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const HARNESS = path.join(__dirname, '.thread-window-harness.html');
const PRELOAD = path.join(ROOT, 'src', 'preload', 'preload.js');
const { openMessageStore } = require(path.join(ROOT, 'src', 'main', 'message-store.js'));

/**
 * The conversation the renderer does not hold.
 *
 * The renderer keeps the newest of these rows; the hit is far behind them, so
 * the only way it can be drawn is the bounded read around its timestamp. The
 * rows are built once, here, so the store and the renderer are holding the
 * same rows and neither can be the copy the other one is compared against.
 */
function farMessages() {
  const bubble = (i) => ({
    id: 'm' + i, chatID: 'c-big', accountID: 'a1', senderID: 'a2',
    senderName: 'Them', text: 'message ' + i, timestamp: 1000 + i,
    isSender: false, type: 'TEXT',
  });
  return {
    head: Array.from({ length: 150 }, (_, i) => ({
      ...bubble(i), id: 'f' + i, chatID: 'c-far',
    })),
    tail: Array.from({ length: 300 }, (_, i) => ({
      ...bubble(i), id: 'f' + (700 + i), chatID: 'c-far', timestamp: 1000 + 700 + i,
    })),
  };
}

/**
 * Remove a folder once this process has ended.
 *
 * The folder is the browser's profile as well as the store's, and the
 * browser holds its own files open until the process ends. Windows will not
 * unlink a file that is open, so the folder cannot be removed by the process
 * that is holding it open - not even on the way out. A child process waits
 * for this one to end and removes the folder then, which is the only way the
 * temp folder the check made is not left behind by every run.
 */
function removeWhenTheProcessEnds(dir) {
  const script = [
    "const fs = require('fs');",
    `const pid = ${process.pid};`,
    'const deadline = Date.now() + 60000;',
    'while (Date.now() < deadline) {',
    '  try { process.kill(pid, 0); } catch { break; }',
    '  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);',
    '}',
    `fs.rmSync(${JSON.stringify(dir)}, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });`,
  ].join('\n');
  try {
    const child = spawn(process.execPath, ['-e', script], {
      detached: true,
      stdio: 'ignore',
      env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' },
      windowsHide: true,
    });
    child.unref();
  } catch {
    /* the folder is left for the operating system to clean up */
  }
}

/**
 * The text the store holds for the hit.
 *
 * It is not the text the stub answers the search with, so a row drawn from
 * the stub's answer cannot pass for a row the store gave.
 */
const FAR_HIT_TEXT = 'far hit in the store';

/** Real markup, real stylesheet, no app scripts. */
function buildHarness() {
  const html = fs.readFileSync(INDEX_HTML, 'utf8');
  const stripped = html
    .replace(/<script\b[\s\S]*?<\/script>/gi, '')
    .replace(/href="styles\.css"/g, 'href="../src/renderer/styles.css"')
    .replace(/(href|src)="\.\//g, '$1="../src/renderer/');
  fs.writeFileSync(HARNESS, stripped);
}

/**
 * The rule on its own, with no thread and no window.
 *
 * These cases cannot tell whether the thread draws the window, only whether
 * the rule the thread asks for is the rule that was asked for.
 */
async function pureCases() {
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

  return cases;
}

/**
 * The thread itself: what it draws, and what it does when the reader moves.
 *
 * A conversation of ten thousand messages is the case that matters, because
 * that is the one where drawing everything costs everything.
 */
async function harnessCases(dir, far) {
  const { app, BrowserWindow, ipcMain } = require('electron');
  // The store the real handler reads is opened under this folder, so the
  // folder is the one the check made for it.
  app.setPath('userData', dir);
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
      const settle = (ms) => new Promise((r) => setTimeout(r, ms || 60));
      // Wait for the thing that is about to be asserted rather than for a
      // fixed time. The condition is false before the work and true once
      // the work has finished, and the timeout is the wait that was there
      // before, so a behaviour that never arrives still fails the same way.
      const until = async (condition, ms) => {
        const end = Date.now() + ms;
        for (;;) {
          if (condition()) return true;
          if (Date.now() >= end) return false;
          await new Promise((r) => setTimeout(r, 15));
        }
      };

      // A throw anywhere in the body must not take the cases collected so
      // far with it: a harness that dies reports one failure and hides the
      // rest, which is how a broken check looks like a passing one.
      try {
        await body();
      } catch (e) {
        cases.push(['the harness ran to the end', false, e && (e.stack || e.message)]);
      }
      return JSON.stringify(cases);

      async function body() {
        const W = await import(${JSON.stringify(js('thread-window.js'))});
        const S = await import(${JSON.stringify(js('state.js'))});
        const T = await import(${JSON.stringify(js('thread.js'))});
        const A = await import(${JSON.stringify(js('api.js'))});
        const api = A.api;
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
        // The newest messages of the conversation whose hit is far behind what
        // the renderer holds. They are the rows the store holds too, so the
        // two are not different conversations.
        const FAR_TAIL = ${JSON.stringify(far.tail)};
        // The text the store holds for the hit the renderer has to go and read.
        const FAR_HIT_TEXT = ${JSON.stringify(FAR_HIT_TEXT)};
        let pageCalls = 0;
        // The order the app asked for things in. A search hands its list of
        // matches over before it moves the thread onto one of them: moving
        // the thread reads from the store, and on a long conversation the
        // reader should not wait for that to see what was found.
        const order = [];
        const shown = [];
        // The case that reads through the real bridge waits for the search to
        // land rather than for a fixed time. The results window is told where
        // the search is once the thread has been moved onto the hit, which is
        // after the row has been drawn.
        let land = () => {};

        // The stubs are installed on the renderer's own mirror of the bridge.
        //
        // The window carries the real preload, so window.beeper is the real
        // bridge: it is exposed read-only and frozen, and cannot be replaced
        // from the page. The mirror is the renderer's own object, so the one
        // read that has to be real can be, and every other call keeps the
        // stub it has always had.
        const stub = {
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
          assets: {
            // A file dialog is a window on the desktop, and an upload is a
            // write to the account. The harness answers both itself.
            pick: async () => envelope({ canceled: true, filePaths: [], harness: 'stub' }),
            saveAs: async () => envelope({ canceled: true, filePaths: [], harness: 'stub' }),
            upload: async () => envelope({ url: '', harness: 'stub' }),
            uploadBytes: async () => envelope({ url: '', harness: 'stub' }),
            download: async () => envelope({ path: '', harness: 'stub' }),
            reupload: async () => envelope({ url: '', harness: 'stub' }),
            resolve: async () => envelope({ url: '', harness: 'stub' }),
          },
          shell: {
            // A browser, or a file explorer. Both are windows.
            openExternal: async () => envelope({ harness: 'stub' }),
            showItemInFolder: async () => envelope({ harness: 'stub' }),
          },
          search: {
            resultsShow: async (payload) => { order.push('show'); shown.push(payload); return envelope(true); },
            resultsState: async (payload) => {
              // The search says where it landed, for the conversation it was
              // run in. The case that reads through the real bridge waits for
              // that, so it knows the row has been drawn.
              if (payload?.chatID === 'c-far') land();
              return envelope(true);
            },
            resultsClose: async () => envelope(true),
          },
          history: {
            open: async () => envelope({ messages: [], hasMore: true, complete: false }),
            page: async () => {
              pageCalls += 1;
              return envelope({ messages: [], hasMore: false, complete: true });
            },
            around: async (chatID, ts, opts) => {
              order.push('around');
              // The conversation the renderer does not hold is read from the
              // store itself: the real preload entry, the real handler in the
              // main process, and the store the check opened. Every other
              // conversation keeps the stub, because the store says nothing
              // about them.
              if (chatID === 'c-far') {
                return window.beeper.history.around(chatID, ts, opts);
              }
              const before = opts?.before ?? 100;
              const after = opts?.after ?? 100;
              return envelope({
                messages: BIG.filter((m) => m.timestamp >= ts - before && m.timestamp <= ts + after),
                hasBefore: true,
                hasAfter: true,
              });
            },
            upsert: async () => envelope({ written: 1 }),
            search: async () => envelope([]),
            searchInChat: async (chatID) => envelope(
              chatID === 'c-far'
                ? [{ chatID: 'c-far', id: 'f100', text: 'far hit', ts: 1100, senderID: 'a2', senderName: 'Them' }]
                : [{ chatID: 'c-big', id: 'm100', text: 'message 100', ts: 1100, senderID: 'a2', senderName: 'Them' }],
            ),
            status: async () => envelope({ messages: 0, chats: 0, bytes: 0 }),
            refresh: async () => envelope({ queued: true }),
            jobs: async () => envelope({ jobs: [] }),
          },
        };
        for (const [group, entries] of Object.entries(stub)) {
          for (const [name, fn] of Object.entries(entries)) api[group][name] = fn;
        }
        // The badge is the app's own overlay on the taskbar. A check has no
        // business changing the desktop, so the harness answers it itself.
        api.setBadge = async () => envelope({ applied: false, count: 0, harness: 'stub' });

        // The app shell is hidden until the app boots, and the harness does
        // not run main.js. Without the shell shown the message list has no
        // height, so nothing in it can be measured and every case about
        // where a row sits would be about a row that is nowhere.
        document.getElementById('app').hidden = false;

        T.initThread();
        S.state.chats.set('c-big', {
          id: 'c-big', accountID: 'a1', title: 'A long conversation', type: 'single',
          participants: { items: [{ isSelf: true }, { isSelf: false }] },
        });
        S.state.accounts.push({ accountID: 'a1', user: { id: 'a1' } });
        S.upsertMessages('c-big', BIG);

        // What the waits look at.
        //
        // Every wait is for the thing the case is about to assert, so the
        // condition is false before the work and true once the work has
        // finished. A case whose expected behaviour is that nothing
        // happened keeps its sleep: there is nothing to wait for, and only
        // a timeout can catch a late wrong change.
        const rowDrawn = (id) => document.querySelector('[data-message-id="' + id + '"]') !== null;
        const replyQuote = () => document.querySelector('#message-list .reply-quote');
        const markCount = () => document.querySelectorAll('#message-list mark.ts-hit').length;

        await T.openChat('c-big');
        // The open draws the conversation, and the cases below read what it
        // drew: the wait is for the newest row to be on the screen.
        await until(() => rowDrawn('m9999'), 200);

        const drawnRows = () => document.querySelectorAll('#message-list [data-message-id]').length;
        const maxRows = W.WINDOW_ABOVE + W.WINDOW_BELOW;
        // The rows the reader can see. The window covers the reader as well
        // as the rows kept above and below, so once the window has moved the
        // drawn rows are the two halves and a screenful, not the two halves
        // on their own.
        const screenful = () => {
          const list = document.getElementById('message-list');
          const box = list.getBoundingClientRect();
          return [...list.querySelectorAll('[data-message-id]')].filter((row) => {
            const rect = row.getBoundingClientRect();
            return rect.bottom > box.top + 1 && rect.top < box.bottom;
          }).length;
        };
        const maxDrawn = () => maxRows + screenful();

        // A reader's scroll comes with the input that caused it. The app
        // ignores the scroll events it caused itself for a moment after it
        // scrolls the list, and real input closes that window at once, so a
        // scroll without it is swallowed and the list is pinned back to the
        // bottom instead of moving.
        const readerScrolls = (list, top) => {
          list.dispatchEvent(new Event('wheel'));
          list.scrollTop = top;
          list.dispatchEvent(new Event('scroll'));
        };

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
          readerScrolls(list, 0);
          // The scroll handler moves the window as it reads the scroll, so
          // the wait is for the window to have moved up, which is what the
          // case reads next.
          await until(() => T.threadWindow().start < before, 250);
          const after = T.threadWindow().start;
          return (after < before && drawnRows() <= maxDrawn())
            || ('before ' + before + ', after ' + after + ', drew ' + drawnRows());
        });

        await add('rows dropped above the reader leave them where they were', async () => {
          // The reader scrolls up until the window drops the rows above them
          // and draws the ones out of reach. The place they were looking at
          // has to survive that: the thread redraws every row it draws, and
          // the reader's row must land back where it was.
          const list = document.getElementById('message-list');
          const top = list.getBoundingClientRect().top;
          const firstVisible = () => [...list.querySelectorAll('[data-message-id]')]
            .find((row) => row.getBoundingClientRect().bottom > top + 1);

          const start = T.threadWindow().start;
          for (let step = 0; step < 100; step += 1) {
            // The reader's place, read before the step that drops the rows
            // above them.
            const row = firstVisible();
            if (!row) return 'there is no row on screen';
            const id = row.dataset.messageId;
            const offset = row.getBoundingClientRect().top - top;

            // How far the reader actually moves. The rows they were looking
            // at move down by this much, and the window that moves with them
            // must not move them any further.
            const delta = Math.min(200, list.scrollTop);
            readerScrolls(list, Math.max(0, list.scrollTop - 200));
            // The window has to reach the reader before it drops anything,
            // and the case goes round again until it has: the wait is for
            // the window to have moved.
            await until(() => T.threadWindow().start !== start, 20);

            // The window has not reached the reader yet, so nothing has been
            // dropped and there is nothing to say about it.
            if (T.threadWindow().start === start) continue;

            const now = document.querySelector('[data-message-id="' + id + '"]');
            if (!now) return 'the message the reader was looking at is no longer drawn';
            const moved = Math.abs((now.getBoundingClientRect().top - top) - (offset + delta));
            return moved < 2 || ('it moved ' + moved.toFixed(1) + 'px');
          }
          return 'the window never moved';
        });

        await add('a message arriving in the conversation draws at most the window', async () => {
          // The other way the thread draws itself. A message that arrives while the
          // reader is further up must not rebuild ten thousand rows either.
          S.upsertMessages('c-big', [bubble(10000)]);
          T.onMessageUpserted();
          // The arriving message is published to the thread by the upsert
          // itself, so the state is where the thread has taken it: the wait
          // is for the message to be in the state, and the case then reads
          // what the thread drew about it.
          await until(() => S.state.messages.get('c-big').length === 10001, 250);
          return (drawnRows() > 0 && drawnRows() <= maxDrawn()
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
          // The chat has to be open and drawn before the reader reaches the
          // top of it: the wait is for the conversation to be on the screen.
          await until(() => S.state.activeChatID === 'c-small' && rowDrawn('s299'), 250);
          const before = pageCalls;
          const list = document.getElementById('message-list');
          readerScrolls(list, 0);
          // The store is asked for more once the reader has reached the top,
          // and the ask is debounced: the wait is for the page to have been
          // asked for.
          await until(() => pageCalls > before, 500);
          return (pageCalls > before && T.threadWindow().start === 0)
            || ('paged ' + (pageCalls - before) + ' times, start is '
              + T.threadWindow().start);
        });

        // The window is named by the messages at its edges, so a message that
        // lands around it moves the window with it instead of pushing a row
        // off the screen.
        await add('a message arriving in front of the window drops none of its rows', async () => {
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          T.drawWindowOn('m5000');
          T.renderAll();
          // The rows the case compares are the ones the window was put on,
          // so the wait is for that window to have been drawn.
          await until(() => rowDrawn('m5000'), 200);
          const before = [...document.querySelectorAll('#message-list [data-message-id]')]
            .map((row) => row.dataset.messageId);
          // An older message lands in front of everything the window covers, so
          // every index after it moves along by one.
          S.upsertMessages('c-big', [{ ...bubble(0), id: 'm-older', timestamp: 900 }]);
          T.onMessageUpserted();
          // The rows are read straight after the upsert, with nothing waited
          // for in between. A scroll the thread did not cause can move the
          // window, and it is delivered on a later turn of the loop: waiting
          // for it would measure the window moving rather than the message
          // arriving in front of it.
          const after = new Set([...document.querySelectorAll('#message-list [data-message-id]')]
            .map((row) => row.dataset.messageId));
          const lost = before.filter((id) => !after.has(id));
          return lost.length === 0 || ('dropped ' + lost.join(','));
        });

        await add('the window still starts on the message it started at', async () => {
          // The rows are kept, but a window that kept its numbers instead of
          // its messages would start one row further back, and the rule for
          // asking the store for more is written in terms of where the
          // window starts.
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          T.drawWindowOn('m5000');
          T.renderAll();
          await until(() => rowDrawn('m5000'), 200);
          const firstRow = () => {
            const row = document.querySelector('#message-list [data-message-id]');
            return row ? row.dataset.messageId : null;
          };
          const before = firstRow();
          const windowStart = T.threadWindow().start;
          S.upsertMessages('c-big', [{ ...bubble(0), id: 'm-earliest', timestamp: 899 }]);
          T.onMessageUpserted();
          // The window is named by the messages at its edges, so a message
          // that lands in front of it moves the window's numbers and not its
          // messages: the wait is for the window to have followed the
          // message it was on.
          await until(() => T.threadWindow().start !== windowStart, 200);
          const after = firstRow();
          return (before !== null && after === before)
            || ('the window started at ' + before + ' and starts at ' + after);
        });

        await add('a message arriving inside the window drops none of its rows', async () => {
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          T.drawWindowOn('m5000');
          T.renderAll();
          await until(() => rowDrawn('m5000'), 200);
          const before = [...document.querySelectorAll('#message-list [data-message-id]')]
            .map((row) => row.dataset.messageId);
          // Between two drawn rows, so the rows after it move along by one.
          S.upsertMessages('c-big', [{ ...bubble(5000), id: 'm-inside', timestamp: 6000.5 }]);
          T.onMessageUpserted();
          // The message lands inside the drawn window, so the thread draws
          // it: the wait is for the row to be there.
          await until(() => rowDrawn('m-inside'), 200);
          const after = new Set([...document.querySelectorAll('#message-list [data-message-id]')]
            .map((row) => row.dataset.messageId));
          const lost = before.filter((id) => !after.has(id));
          return lost.length === 0 || ('dropped ' + lost.join(','));
        });

        await add('a message outside the drawn window can be drawn on', async () => {
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          const reached = T.drawWindowOn('m100');
          T.renderAll();
          // The window was put on a message it was not covering, so the
          // wait is for that message to have been drawn.
          await until(() => rowDrawn('m100'), 200);
          const row = document.querySelector('[data-message-id="m100"]');
          return (reached === true && Boolean(row) && drawnRows() <= maxDrawn())
            || ('reached ' + reached + ', row ' + Boolean(row) + ', drew ' + drawnRows());
        });

        await add('CONTROL: a timestamp after every message is not drawn on', () =>
          T.drawWindowOn(null, Number.MAX_SAFE_INTEGER) === false
          || 'it claimed to reach a message that is not there');

        // --- a search hit re-centres the drawn window ----------------------

        await T.openChat('c-big');
        await until(() => rowDrawn('m9999'), 250);

        await add('a hit further back than the drawn window is reached', async () => {
          order.length = 0;
          // The reader is put on the hit in the next frame, and the thread
          // draws the window again when it is. The scroll is watched so the
          // wait is for the reader to have been put on the hit rather than
          // for a fixed time: a frame that lands later would move the
          // window of a conversation nobody is looking at.
          const scrolled = [];
          const real = Element.prototype.scrollIntoView;
          Element.prototype.scrollIntoView = function (options) {
            scrolled.push(this);
            try { return real.call(this, options); } catch (e) { return undefined; }
          };
          try {
            const field = document.getElementById('thread-search-input');
            document.getElementById('btn-thread-search').click();
            field.value = 'message 100';
            field.dispatchEvent(new Event('input', { bubbles: true }));
            // The search is debounced and the thread is moved onto the hit
            // after it, so the wait is for the row to be drawn and marked
            // and for the reader to have been put on it.
            //
            // The frame that puts the reader on the hit arrives about half a
            // second after the search, so the wait is longer here than the
            // wait it replaces: a frame that lands later would move the
            // window of a conversation nobody is looking at, and the case
            // after this one reads that window.
            await until(() => rowDrawn('m100') && markCount() > 0 && scrolled.length > 0, 1500);
          } finally {
            Element.prototype.scrollIntoView = real;
          }
          const row = document.querySelector('[data-message-id="m100"]');
          const marks = document.querySelectorAll('#message-list mark.ts-hit').length;
          return (Boolean(row) && marks > 0) || ('row ' + Boolean(row) + ', marks ' + marks);
        });

        await add('the results window is asked for before the thread is moved', () =>
          (order[0] === 'show' && order.includes('around'))
          || ('order was ' + order.join(',')));

        await add('CONTROL: reaching it did not draw the whole conversation', () =>
          drawnRows() <= maxDrawn() || ('drew ' + drawnRows()));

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
          // The conversation the renderer holds has to be drawn before the
          // search lands on a hit it does not hold.
          await until(() => rowDrawn('f999'), 250);
          order.length = 0;
          // The read is a real round trip into the main process and back, so
          // the case waits for the search to land rather than for a fixed
          // time. The wait is bounded: a search that never lands is a failure
          // the case reports, not a suite that hangs.
          const landed = new Promise((resolve) => { land = resolve; });
          const field = document.getElementById('thread-search-input');
          document.getElementById('btn-thread-search').click();
          field.value = 'far hit';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          const arrived = await Promise.race([
            landed.then(() => true),
            settle(5000).then(() => false),
          ]);
          land = () => {};
          const row = document.querySelector('[data-message-id="f100"]');
          const held = S.state.messages.get('c-far').some((m) => m.id === 'f100');
          const drawn = row ? row.textContent : '';
          // The row has to carry the text the store holds for the hit. The
          // stub answers the search with another text, so a row drawn from
          // the stub's answer cannot pass for one the store gave.
          return (arrived && Boolean(row) && held && order.includes('around')
            && drawn.includes(FAR_HIT_TEXT))
            || ('row ' + Boolean(row) + ', in state ' + held + ', order ' + order.join(',')
              + ', text ' + JSON.stringify(drawn.slice(0, 60)));
        });

        await add('a change outside the drawn window does not redraw', async () => {
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          const before = document.querySelector('#message-list [data-message-id]');
          // A message far above the window, edited where it lies. The rows on
          // screen are the same rows, so nothing has to be drawn again.
          const far = S.state.messages.get('c-big')[0];
          far.text = 'edited far above the window';
          T.onMessageUpserted();
          // The expected behaviour here is that nothing happens: the thread
          // must not draw a change nobody can see. There is nothing to wait
          // for, so the wait stays a timeout - it is the only thing that can
          // catch a redraw that comes late.
          await settle(150);
          const after = document.querySelector('#message-list [data-message-id]');
          return (before !== null && before === after)
            || 'the thread redrew for a change nobody can see';
        });

        await add('a quoted message edited outside the window redraws the quote', async () => {
          await T.openChat('c-big');
          await until(() => rowDrawn('m9999'), 250);
          const list = S.state.messages.get('c-big');
          const rows = [...document.querySelectorAll('#message-list [data-message-id]')];
          if (!rows.length) return 'the thread drew no row to reply from';
          const reply = list.find((m) => m.id === rows[rows.length - 1].dataset.messageId);
          // The message the reply quotes is the oldest one, so it is older
          // than the window.
          const quoted = list[0];
          if (!reply || !quoted) return 'the conversation does not hold the rows the case needs';
          if (document.querySelector('[data-message-id="' + quoted.id + '"]')) {
            return 'the quoted message is inside the drawn window, so the case proves nothing';
          }
          // The quote on a reply is built from the message it names, looked up
          // by the chat the reply belongs to.
          reply.chatID = 'c-big';
          reply.linkedMessageID = quoted.id;
          T.onMessageUpserted();
          // The quote is part of the row it is on, so the thread has to draw
          // that row again: the wait is for the quote to be there.
          await until(() => replyQuote() !== null, 150);
          const quote = document.querySelector('#message-list .reply-quote');
          if (!quote || !quote.textContent.includes(quoted.text)) {
            return 'the reply does not show the message it quotes';
          }
          // The quoted message is edited where it lies, outside the window.
          // The quote on screen is built from it, so the quote has to be
          // drawn again.
          quoted.text = 'edited while it was quoted';
          T.onMessageUpserted();
          // A redraw builds the row again, so the quote on screen is a new
          // one: the wait is for the quote to have been drawn again.
          await until(() => replyQuote() !== quote, 150);
          const after = document.querySelector('#message-list .reply-quote');
          return (after && after.textContent.includes('edited while it was quoted'))
            || 'the quote still shows the text the quoted message had before it was edited';
        });

        // The window the harness draws in is not the only window there can
        // be: a link in a message is a <a target="_blank">, and util.js is
        // loaded here, so activating one asks for a child window. The main
        // process denies those requests, and this is what says the denial
        // is there: without it, this opens a window and the case fails.
        await add('the harness cannot open a window', () => {
          const opened = window.open('about:blank');
          const denied = opened === null;
          if (opened && !opened.closed) opened.close();
          return denied || 'the harness opened a window';
        });

        // The guard runs last, so it cannot change the timing of the cases
        // above it.
        await add('the harness cannot open a dialog or a browser', async () => {
          // The window carries the real preload, so window.beeper is the real
          // bridge. The entries that can open something - a file dialog, a
          // browser, a file explorer - have to be the harness's own, or a
          // renderer path that reaches them opens a window on the desktop.
          const entries = [
            ['assets', 'pick'],
            ['assets', 'saveAs'],
            ['shell', 'openExternal'],
            ['shell', 'showItemInFolder'],
          ];
          // The mirror has to carry the harness's own stub for each of them,
          // not the bridge's entry: the bridge's entries are live.
          const missing = entries.filter(([group, name]) => {
            const mine = stub[group] && stub[group][name];
            return !mine || api[group][name] !== mine;
          });
          // Nothing is asked until this says so. A missing stub would leave
          // the mirror pointing at the bridge, and asking it then is the
          // thing this case exists to prevent.
          if (missing.length) {
            return 'the mirror does not carry the harness stub for '
              + missing.map(([g, n]) => g + '.' + n).join(',');
          }
          // The stub answers with a mark of its own, so an answer from the
          // bridge cannot pass for one from the harness.
          const answers = await Promise.all([
            api.assets.pick(),
            api.assets.saveAs(),
            api.shell.openExternal('https://example.invalid/'),
            api.shell.showItemInFolder('C:\\'),
          ]);
          if (!answers.every((r) => r && r.ok && r.data && r.data.harness === 'stub')) {
            return 'the mirror did not answer with the harness stub';
          }
          // And the handler behind the bridge is the harness's fake: it
          // records the call and opens nothing. The main process says which
          // channels it has faked, so a channel it has not faked is never
          // asked.
          //
          // Every channel that can open something has to be faked, not
          // some of them: a check that only asks whether any channel was
          // faked passes a fake list of three.
          const faked = (window.__harness && window.__harness.faked) || [];
          const opening = (window.__harness && window.__harness.opening) || [];
          if (!opening.length) {
            return 'the main process did not say which channels open something';
          }
          const unfaked = opening.filter((channel) => !faked.includes(channel));
          if (unfaked.length) {
            return 'the main process is not faking ' + unfaked.join(',');
          }
          const answer = await window.beeper.assets.pick();
          const recorded = (answer && answer.data && answer.data.opened) || [];
          return (answer && answer.ok && answer.data && answer.data.harness === 'fake'
            && recorded.includes('dialog:pickAttachment'))
            || ('the handler behind the bridge answered ' + JSON.stringify(answer));
        });
      }
    })()
  `;

  await app.whenReady();
  harnessGuard(app, { label: 'check:threadwindow', ms: 120000 });

  // The real main process, so the read can travel the real bridge.
  //
  // The handler is the one in src/main/ipc.js, and it reads the store under
  // the folder above: the same database the check opened and seeded.
  const { register } = require(path.join(ROOT, 'src', 'main', 'ipc.js'));
  // The channels whose handlers can put something on the desktop: a native
  // file dialog, a browser, a file explorer, the sign-in window and the
  // image viewer. The harness answers them itself.
  const OPENING_CHANNELS = [
    'dialog:pickAttachment',
    'assets:saveAs',
    'shell:openExternal',
    'shell:showItemInFolder',
    'auth:connect',
    'images:openViewer',
  ];
  // What the main process was asked to open, and which channels it has
  // faked. The page is told the second through the window, so it only asks
  // a channel the harness has answered itself.
  const faked = [];
  const opened = [];
  const services = register({
    getWindow: () => null,
    openImageViewer: () => {},
    applyTextScale: () => {},
    searchResults: {
      show: () => {},
      state: () => {},
      close: () => {},
      current: () => {},
      goto: () => {},
    },
  });

  // Every handler the app registers is taken out of the table except the
  // read around a timestamp, which is the one the harness needs.
  //
  // The list comes from the app's own source, so a handler added later
  // cannot slip past unnoticed. A renderer path nobody thought of therefore
  // reaches no handler at all: no dialog, no browser, and nothing that
  // talks to Beeper.
  const ipcSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'ipc.js'), 'utf8');
  const removed = [];
  for (const match of ipcSrc.matchAll(/ipcMain\.handle\('([^']+)'/g)) {
    if (match[1] === 'history:around') continue;
    ipcMain.removeHandler(match[1]);
    removed.push(match[1]);
  }
  // The removal above is a regex, and it only matches a handler written with
  // a single quote straight after the bracket. A handler written with double
  // quotes, with a space or with a template literal would stay live - and a
  // live handler is a channel the harness believes it took out, so the two
  // counts have to agree: every handler the app registers, less the one the
  // harness keeps.
  const registered = (ipcSrc.match(/ipcMain\.handle\(/g) || []).length;
  const mainCases = [
    ['every handler the app registers was taken out of the table',
      removed.length === registered - 1,
      'the app registers ' + registered + ' handlers and the removal took out ' + removed.length],
  ];

  // And the fakes that go in the place of the ones that would open
  // something: they record the call and open nothing.
  for (const channel of OPENING_CHANNELS) {
    ipcMain.handle(channel, async () => {
      opened.push(channel);
      return {
        ok: true,
        data: { canceled: true, filePaths: [], harness: 'fake', opened: [...opened] },
      };
    });
    faked.push(channel);
  }

  // The real preload, with the same preferences the app's own window uses,
  // so window.beeper is the real bridge and the read goes through it.
  const win = new BrowserWindow({
    show: false,
    webPreferences: {
      preload: PRELOAD,
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false, // the preload needs require
    },
  });
  // util.js renders the links in a message as <a target="_blank">, and the
  // harness loads util.js: a link that was activated would open a child
  // window, and that window would show. Nothing the harness does may open
  // a window, so every request is denied.
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  // And the net for the day the handler above is not there: the window is
  // destroyed at once rather than left on the desktop.
  win.webContents.on('did-create-window', (created) => {
    created.destroy();
  });
  await win.loadFile(HARNESS);
  // What the main process has faked, and which channels can open something
  // at all, so the page only asks a channel the harness has answered itself
  // and can say so when one of them was not faked.
  await win.webContents.executeJavaScript(
    `window.__harness = ${JSON.stringify({ faked: [...faked], opening: [...OPENING_CHANNELS] })}`,
    true,
  );
  let cases;
  try {
    const result = await win.webContents.executeJavaScript(harness, true);
    cases = JSON.parse(result);
  } catch (err) {
    cases = [['the browser harness ran to the end', false, err.message]];
  }
  try {
    services.closeHistory();
  } catch {
    /* the store is closed with the process anyway */
  }
  // The exit is not here: the results are printed by the caller, and a
  // check that ends the process before it has printed anything is a check
  // that says nothing at all.
  return mainCases.concat(cases);
}

/**
 * The wiring: the read has to be reachable from the renderer.
 *
 * The bridge is three files agreeing on one channel name, and a name spelled
 * differently on one side fails when it is used rather than when it is
 * written, so the two sides are compared here.
 */
function sourceCases() {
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

  return sourceCases;
}

/**
 * The store read itself, against a real database in a temp folder.
 *
 * The wiring above only proves the three sides agree on a name. This proves
 * the read answers the question it is asked, which is the part that can be
 * right in the source and wrong in the database.
 *
 * The store is the one the check opened for the harness, so the rows the
 * renderer reads through the real bridge and the rows these cases read are
 * in the same database.
 */
function storeCases(store) {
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

  return storeCases;
}

async function main() {
  const os = require('os');
  const { app } = require('electron');
  // One store, in a folder of its own, for the whole check: the harness reads
  // from it through the real bridge and the store cases read from it directly.
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bb-window-store-'));
  const store = openMessageStore(dir);
  const far = farMessages();
  // The hit is in the store and not in the renderer, and the store holds it
  // with a text of its own: a row drawn from anything else cannot pass for it.
  const head = far.head.map((m) => (m.id === 'f100' ? { ...m, text: FAR_HIT_TEXT } : m));
  store.upsertMessages('c-far', head);
  store.upsertMessages('c-far', far.tail);

  let cases = [];
  try {
    cases = (await pureCases())
      .concat(await harnessCases(dir, far), sourceCases(), storeCases(store));
  } finally {
    // The folder is the check's own, and it goes with it: a temp folder
    // left behind by every run is a temp folder the machine has to clean
    // up by hand. The store has to be closed before the folder is removed,
    // and the browser's own files are still open until this process ends.
    store.close();
    removeWhenTheProcessEnds(dir);
  }

  let failed = 0;
  for (const [name, ok, detail] of cases) {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${ok || !detail ? '' : `  [${detail}]`}`);
  }
  console.log(`\n${cases.length - failed}/${cases.length} checks passed`);
  // The exit is here, after the results are printed: ending the process
  // before it has printed anything is a check that says nothing at all.
  //
  // The code carries the failure. app.exit() ends the process as soon as the
  // window is gone, so a process.exit() after it would never run, and a red
  // check would read as a green one - the one failure a release gate cannot
  // have. So the code goes to app.exit(), the way the badge and the app icon
  // checks give it.
  app.exit(failed ? 1 : 0);
}

main().catch((err) => {
  console.error('failed:', err.message);
  process.exit(1);
});
