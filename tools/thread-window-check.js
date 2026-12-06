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
const { pathToFileURL } = require('url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const HARNESS = path.join(__dirname, '.thread-window-harness.html');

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
async function harnessCases() {
  const { app, BrowserWindow } = require('electron');
  const os = require('os');
  app.setPath('userData', path.join(os.tmpdir(), 'bb-thread-window-profile'));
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
        // The messages only the store holds, and the newest ones the renderer holds,
        // of a conversation whose hit is far behind what the renderer has.
        const FAR_HEAD = Array.from({ length: 150 }, (_, i) => ({
          ...bubble(i), id: 'f' + i, chatID: 'c-far',
        }));
        const FAR_TAIL = Array.from({ length: 300 }, (_, i) => ({
          ...bubble(i), id: 'f' + (700 + i), chatID: 'c-far', timestamp: 1000 + 700 + i,
        }));
        let pageCalls = 0;
        // The order the app asked for things in. A search hands its list of
        // matches over before it moves the thread onto one of them: moving
        // the thread reads from the store, and on a long conversation the
        // reader should not wait for that to see what was found.
        const order = [];
        const shown = [];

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
            resultsShow: async (payload) => { order.push('show'); shown.push(payload); return envelope(true); },
            resultsState: async () => envelope(true),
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
              const before = opts?.before ?? 100;
              const after = opts?.after ?? 100;
              const source = chatID === 'c-far' ? FAR_HEAD : BIG;
              return envelope({
                messages: source.filter((m) => m.timestamp >= ts - before && m.timestamp <= ts + after),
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
        await T.openChat('c-big');
        await settle(200);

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
          await settle(250);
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
            await settle(20);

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
          await settle(250);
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
          await settle(250);
          const before = pageCalls;
          const list = document.getElementById('message-list');
          readerScrolls(list, 0);
          await settle(500);
          return (pageCalls > before && T.threadWindow().start === 0)
            || ('paged ' + (pageCalls - before) + ' times, start is '
              + T.threadWindow().start);
        });

        // The window is named by the messages at its edges, so a message that
        // lands around it moves the window with it instead of pushing a row
        // off the screen.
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
          await settle(250);
          T.drawWindowOn('m5000');
          T.renderAll();
          await settle(200);
          const firstRow = () => {
            const row = document.querySelector('#message-list [data-message-id]');
            return row ? row.dataset.messageId : null;
          };
          const before = firstRow();
          S.upsertMessages('c-big', [{ ...bubble(0), id: 'm-earliest', timestamp: 899 }]);
          T.onMessageUpserted();
          await settle(200);
          const after = firstRow();
          return (before !== null && after === before)
            || ('the window started at ' + before + ' and starts at ' + after);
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
          return (reached === true && Boolean(row) && drawnRows() <= maxDrawn())
            || ('reached ' + reached + ', row ' + Boolean(row) + ', drew ' + drawnRows());
        });

        await add('CONTROL: a timestamp after every message is not drawn on', () =>
          T.drawWindowOn(null, Number.MAX_SAFE_INTEGER) === false
          || 'it claimed to reach a message that is not there');

        // --- a search hit re-centres the drawn window ----------------------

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

        await add('a quoted message edited outside the window redraws the quote', async () => {
          await T.openChat('c-big');
          await settle(250);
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
          await settle(150);
          const quote = document.querySelector('#message-list .reply-quote');
          if (!quote || !quote.textContent.includes(quoted.text)) {
            return 'the reply does not show the message it quotes';
          }
          // The quoted message is edited where it lies, outside the window.
          // The quote on screen is built from it, so the quote has to be
          // drawn again.
          quoted.text = 'edited while it was quoted';
          T.onMessageUpserted();
          await settle(150);
          const after = document.querySelector('#message-list .reply-quote');
          return (after && after.textContent.includes('edited while it was quoted'))
            || 'the quote still shows the text the quoted message had before it was edited';
        });
      }
    })()
  `;

  await app.whenReady();
  harnessGuard(app, { label: 'check:threadwindow', ms: 120000 });
  const win = new BrowserWindow({ show: false });
  await win.loadFile(HARNESS);
  let cases;
  try {
    const result = await win.webContents.executeJavaScript(harness, true);
    cases = JSON.parse(result);
  } catch (err) {
    cases = [['the browser harness ran to the end', false, err.message]];
  }
  app.exit(0);
  return cases;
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
 */
function storeCases() {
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

  return storeCases;
}

async function main() {
  const cases = (await pureCases()).concat(await harnessCases(), sourceCases(), storeCases());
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
