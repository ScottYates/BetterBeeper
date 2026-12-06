/**
 * check:scrollanchor - the reader's place in a conversation is theirs.
 *
 * Three things used to take the viewport away from somebody who was reading
 * further up, and all three are the same mistake: "I could not put you where
 * you asked" was answered with "here is the newest message".
 *
 *   1. The live socket reconnecting re-opened the chat, which pins the view
 *      to the newest message and takes the caret with it.
 *   2. Paging back restored the scroll position with arithmetic that assumed
 *      the reader was at the very top, and the scroll-up hint was drawn by
 *      one render path and not the other - so the conversation shifted under
 *      them every time a page landed.
 *   3. Scrolling to a message that was not drawn fell back to the bottom, so
 *      a search hit further back than the app had loaded looked like the
 *      search had gone to the newest message instead of to the match.
 *
 * The rules are measured, not reasoned about: a named row's offset in the
 * viewport is read before and after, because "the scroll position did not
 * change" and "the reader is looking at the same message" are different
 * claims and only the second one matters.
 *
 * One case takes the frames away from the clock. A jump to a search hit has
 * to land while the chat is still settling after it opens, and the re-pin
 * that would undo it only runs on a frame - and a window that is never shown
 * draws frames slowly, so that case pumps them by hand and says so if the
 * re-pin was not running when the jump landed.
 *
 * The wiring in main.js cannot be loaded here - it boots the app - so it is
 * read out of the source, the same way check:chatfilter does it.
 *
 * Run with `npm run check:scrollanchor`.
 */
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const MAIN_JS = path.join(ROOT, 'src', 'renderer', 'js', 'main.js');
const HARNESS = path.join(__dirname, '.scroll-anchor-harness.html');

/** Real markup, real stylesheet, no app scripts. */
function buildHarness() {
  const html = fs.readFileSync(INDEX_HTML, 'utf8');
  const stripped = html
    .replace(/<script\b[\s\S]*?<\/script>/gi, '')
    .replace(/href="styles\.css"/g, 'href="../src/renderer/styles.css"')
    .replace(/(href|src)="\.\//g, '$1="../src/renderer/');
  fs.writeFileSync(HARNESS, stripped);
}

/** The reconnect handler in main.js, as source text. */
function reconnectHandler() {
  const src = fs.readFileSync(MAIN_JS, 'utf8');
  const start = src.indexOf('on.eventsReady(');
  const end = start < 0 ? -1 : src.indexOf('on.eventsFrame(', start);
  return {
    src,
    handler: start >= 0 && end > start ? src.slice(start, end) : '',
  };
}

/**
 * How a search result reaches the thread, as source text. The sidebar and the
 * message-search modal hand the hit over and main.js passes it on; none of
 * them can be loaded here, so the statements are read rather than run.
 */
function searchResultWiring() {
  const read = (name) => fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', name), 'utf8');
  const between = (src, from, to) => {
    const start = src.indexOf(from);
    const end = start < 0 ? -1 : src.indexOf(to, start);
    return start >= 0 && end > start ? src.slice(start, end) : '';
  };
  const sidebar = between(read('sidebar.js'), 'function messageHit(', '\nfunction ');
  const modal = between(read('modals.js'), 'export async function openMessageSearch(', '\n}');
  const main = between(read('main.js'), 'onSelectChat:', '\n    },');
  // The timestamp is what the thread pages back to, so it has to be the
  // message's own: the store calls it ts and Beeper calls it timestamp.
  const hitTime = (text) => text.includes('focusMessageTs')
    && (text.includes('message.ts') || text.includes('message.timestamp'));
  return {
    sidebar: hitTime(sidebar),
    modal: hitTime(modal),
    main: main.includes('focusMessageTs'),
  };
}

async function main() {
  const { app, BrowserWindow } = require('electron');
  app.setPath('userData', path.join(os.tmpdir(), 'bb-scroll-anchor-profile'));
  buildHarness();

  const harness = String.raw`
  (async () => {
    const cases = [];
    const settle = (ms) => new Promise((r) => setTimeout(r, ms));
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
    const add = (name, ok, detail) => cases.push([name, ok === true, ok === true ? '' : String(detail || '')]);
    const waitFor = async (fn, ms = 10000) => {
      const end = Date.now() + ms;
      for (;;) {
        if (fn()) return true;
        if (Date.now() >= end) return false;
        await settle(40);
      }
    };

    try {
      const S = await import(${JSON.stringify(js('state.js'))});
      const T = await import(${JSON.stringify(js('thread.js'))});
      const TS = await import(${JSON.stringify(js('thread-search.js'))});
      const envelope = (data) => ({ ok: true, data });
      const mk = (n, chatID = 'c1') => ({
        id: 'm' + n, chatID, timestamp: 1000 + n, text: 'message ' + n,
        senderID: 's', senderName: 'Someone', type: 'TEXT', attachments: [],
      });

      // A deep store: the drawn window is the 20 newest of 3000, so a search
      // hit can sit far behind it.
      const TOTAL = 3000;
      const all = [];
      for (let i = 0; i < TOTAL; i += 1) {
        all.push({ ...mk(i), text: 'message ' + i + (i % 500 === 0 ? ' batt' : '') });
      }
      // The history the store only learns about when the socket comes back.
      //
      // A backfill that finished while the reader was looking at the newest
      // messages leaves the store holding messages older than anything the
      // reader has seen, and the reader is on the oldest message the store
      // had - so this is behind them. The store has to be able to hand it
      // over: a store that says there is more behind it on one read and
      // nothing behind it on the next is not a store, it is a contradiction,
      // and the thread is right to believe the second answer.
      const EARLIER = Array.from({ length: 120 }, (_, i) => mk(i - 120, 'c1'));
      let earlierKnown = false;
      const opening = all.slice(-20);
      // A small chat for the case that has to land inside the settle window:
      // every message is drawn, so a jump needs no paging, and the list stays
      // small. Its ids are its own so nothing here can be confused with c1.
      const small = [];
      for (let i = 0; i < 40; i += 1) small.push({ ...mk(i, 'c4'), id: 's' + i });
      // Two more chats for opening from a search result: a deep one whose
      // store pages back, and a small one whose store has nothing older, so
      // only Beeper can supply a hit.
      const deep2 = opening.map((m) => ({ ...m, chatID: 'c5' }));
      const lone = small.map((m) => ({ ...m, chatID: 'c6' }));
      // A long conversation, for the cases that need a real drawn window:
      // the window is the newest 400 of the 500, so a reader can be parked
      // inside it and the window can move under them. The times are spread
      // out, so a message can be put between two of them without landing on
      // either.
      const many = [];
      for (let i = 0; i < 500; i += 1) {
        many.push({ ...mk(i, 'c7'), id: 'q' + i, timestamp: 1000 + i * 10 });
      }

      // What the store says when a chat is read. Mutable, because a reconnect
      // brings a message the window missed, and because the store can learn
      // that there is more history behind what the reader has.
      const openPages = {
        c1: { messages: opening, complete: false, hasMore: true },
        c2: { messages: [mk(1, 'c2')], complete: false, hasMore: true },
        c3: { messages: opening.map((m) => ({ ...m, chatID: 'c3' })), complete: false, hasMore: true },
        c4: { messages: small, complete: true, hasMore: false },
        c5: { messages: deep2, complete: false, hasMore: true },
        c6: { messages: lone, complete: true, hasMore: false },
        c7: { messages: many, complete: true, hasMore: false },
      };
      let searchImpl = (chatID, query) => all
        .filter((m) => m.text.includes(query))
        .map((m) => ({ chatID, id: m.id, text: m.text, ts: m.timestamp }));
      // What Beeper answers when a message the store does not hold is asked
      // for. Null is the honest answer for one that cannot be had at all.
      let getMessageImpl = (chatID, messageID) => ({ ...mk(0, chatID), id: messageID });
      let pageCalls = 0;

      window.beeper = {
        on: () => {},
        assets: { resolve: async () => envelope({ url: null }) },
        images: {},
        shell: { openExternal: async () => envelope(true) },
        chats: {
          list: async () => envelope([]),
          get: async (chatID) => envelope({ id: chatID, title: 'A chat' }),
          markRead: async () => envelope(true),
        },
        messages: {
          list: async () => envelope({ items: [], hasMore: false }),
          search: async () => envelope({ items: [] }),
          get: async (chatID, messageID) => envelope(getMessageImpl(chatID, messageID)),
        },
        settings: { get: async () => envelope({}), set: async () => envelope({}) },
        events: { subscribe: async () => envelope({ subscribed: 0 }) },
        history: {
          open: async (chatID) => envelope(openPages[chatID] || { messages: [], complete: false, hasMore: false }),
          page: async (chatID) => {
            pageCalls += 1;
            if (chatID === 'c2') return envelope({ messages: [], hasMore: false, complete: true });
            // What the store holds for this chat: the conversation it had,
            // plus the earlier history it learned about when the socket came
            // back. The two reads have to agree - the opening page says
            // there is more behind this chat, and the page read says
            // whether there is more behind what it hands over.
            const held = chatID === 'c1' && earlierKnown ? [...EARLIER, ...all] : all;
            const oldest = S.state.messages.get(chatID)?.[0];
            const at = held.findIndex((m) => m.id === oldest?.id);
            if (at <= 0) return envelope({ messages: [], hasMore: false, complete: true });
            const start = Math.max(0, at - 50);
            return envelope({
              messages: held.slice(start, at).map((m) => ({ ...m, chatID })),
              hasMore: start > 0,
              complete: false,
            });
          },
          upsert: async () => envelope({ written: 1 }),
          around: async (chatID, ts, opts) => {
            const before = opts?.before ?? 100;
            const after = opts?.after ?? 100;
            const source = chatID === 'c4' || chatID === 'c6' ? small : (chatID === 'c7' ? many : all);
            return envelope({
              messages: source
                .filter((m) => m.timestamp >= ts - before && m.timestamp <= ts + after)
                .map((m) => ({ ...m, chatID })),
              hasBefore: true,
              hasAfter: true,
            });
          },
          search: async () => envelope([]),
          searchInChat: async (chatID, query) => envelope(searchImpl(chatID, query)),
          status: async () => envelope({ messages: 0, chats: 0, bytes: 0 }),
          refresh: async () => envelope({ queued: true }),
          jobs: async () => envelope({ jobs: [] }),
        },
      };

      // The app shell starts hidden and nothing lays out, so a list with no
      // height cannot scroll and every measurement would be zero.
      document.getElementById('app').hidden = false;
      for (const id of ['c1', 'c2', 'c3', 'c4', 'c5', 'c6', 'c7']) {
        S.state.chats.set(id, {
          id, title: 'Chat ' + id, type: 'single',
          participants: { items: [{ isSelf: true }, { isSelf: false }] },
        });
      }

      T.initThread();
      await T.openChat('c1');
      // The settle window after scrollToBottom: the app holds the view at
      // the bottom for a moment and ignores the scroll events it caused
      // itself. That is the app's own timer, and nothing on the page says
      // when it has passed, so the wait stays as it is.
      await settle(1800); // the settle window after scrollToBottom

      const listEl = document.getElementById('message-list');
      const noteEl = document.getElementById('thread-search-note');
      const field = document.getElementById('thread-search-input');
      const offsetOf = (id) => {
        const node = listEl.querySelector('[data-message-id="' + id + '"]');
        if (!node) return null;
        return node.getBoundingClientRect().top - listEl.getBoundingClientRect().top;
      };
      // A row can only be put back to within half a device pixel: the browser
      // snaps scroll positions. So the rule is "within a pixel", which is far
      // tighter than the drift that breaks it - a redraw that reads the
      // screen again instead of remembering the place measured 2.71px over the
      // sixty counted redraws of a deep search, where the place that is
      // remembered measured 0.33px over the same redraws.
      const samePlace = (before, after) =>
        before !== null && after !== null && Math.abs(after - before) <= 1;
      const fmt = (value) => (value === null ? 'gone' : value.toFixed(2) + 'px');
      // The row the reader is actually looking at: the first one whose bottom
      // is still below the top of the viewport.
      const firstVisible = () => {
        const top = listEl.getBoundingClientRect().top;
        for (const node of listEl.querySelectorAll('[data-message-id]')) {
          if (node.getBoundingClientRect().bottom > top + 1) return node.dataset.messageId;
        }
        return null;
      };
      const scrollTop = () => Math.round(listEl.scrollTop);
      const atBottomNow = () => listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;
      const hint = () => listEl.querySelector('.search-loading');
      const currentHitRow = () => {
        const mark = listEl.querySelector('mark.ts-hit.is-current');
        return mark ? mark.closest('[data-message-id]') : null;
      };
      const onScreen = (node) => {
        if (!node) return false;
        const box = node.getBoundingClientRect();
        const pane = listEl.getBoundingClientRect();
        return box.bottom > pane.top && box.top < pane.bottom;
      };
      // The rows the thread is drawing. It replaces them when it
      // redraws, so a row is looked up again every time it is asked
      // about rather than held from before the redraw.
      const drawn = (id) => Boolean(listEl.querySelector('[data-message-id="' + id + '"]'));
      const rowOnScreen = (id) => drawn(id) && onScreen(listEl.querySelector('[data-message-id="' + id + '"]'));

      add('the chat opens at its newest message', atBottomNow(), 'scrollTop ' + scrollTop());

      // --- paging back keeps the reader's message where it was --------------
      // Not the very top: the old arithmetic cancelled out there, because the
      // row under the hint is the one the hint's own height displaces. A
      // reader who has scrolled up a little is the case that moved.
      listEl.scrollTop = 120;
      listEl.dispatchEvent(new Event('scroll'));
      const pageRow = firstVisible();
      const before = offsetOf(pageRow);
      // The page that lands brings the fifty messages before the window,
      // and the oldest of them is on the screen when it has. The wait is
      // for that, so the place the reader was on is measured after the
      // redraw the page caused rather than before it.
      await until(() => drawn('m2930'), 900);
      const after = offsetOf(pageRow);
      add('paging back keeps the message the reader was on in the same place',
        pageRow !== null && samePlace(before, after),
        'the row ' + pageRow + ' moved from ' + fmt(before) + ' to ' + fmt(after));

      add('the scroll-up hint is still there after a page loads',
        Boolean(hint()),
        'the hint went, so the content above the reader shifted');

      add('paging back does not put the reader at the newest message',
        !atBottomNow(),
        'scrollTop ' + scrollTop() + ' of ' + Math.round(listEl.scrollHeight));

      // --- a reconnect does not move the reader ------------------------------
      listEl.scrollTop = Math.round(listEl.scrollHeight / 2);
      listEl.dispatchEvent(new Event('scroll'));
      // The scroll is delivered to the app as it is dispatched, and what
      // the app does with it - remembering where the reader is - is not
      // on the page to be waited for. The wait stays as it is.
      await settle(400);
      const midRow = firstVisible();
      const midOffset = offsetOf(midRow);
      const midTop = scrollTop();
      // The socket came back up, and the store has a message this window
      // missed while it was down.
      openPages.c1 = {
        messages: [...opening, { ...mk(9000), id: 'missed-1', text: 'a message that arrived while the socket was down' }],
        complete: false,
        hasMore: true,
      };
      await T.refreshActiveChat();
      // The refresh brings a message the window missed, and the thread
      // redraws it. The wait is for that message to be on the screen, so
      // the reader's place is measured after the redraw and not before it.
      await until(() => drawn('missed-1'), 700);
      add('a reconnect leaves the reader where they were',
        samePlace(offsetOf(midRow), midOffset) && scrollTop() === midTop && !atBottomNow(),
        'the row ' + midRow + ' moved from ' + fmt(midOffset) + ' to ' + fmt(offsetOf(midRow)) + ', scrollTop ' + midTop + ' -> ' + scrollTop());

      // --- a reconnect does not take the caret -------------------------------
      TS.openThreadSearch();
      field.focus();
      const focusedBefore = document.activeElement === field;
      await T.refreshActiveChat();
      // The expected behaviour here is that nothing happened: the caret is
      // not taken. There is nothing to wait for, and only a timeout can
      // catch a late wrong change, so the wait stays as it is.
      await settle(500);
      add('a reconnect does not take the caret',
        focusedBefore && document.activeElement === field,
        'focus was on ' + (document.activeElement ? (document.activeElement.id || document.activeElement.tagName) : 'nothing'));

      // --- a message arriving while scrolled up ------------------------------
      const liveRow = firstVisible();
      const liveOffset = offsetOf(liveRow);
      S.upsertMessage('c1', { ...mk(9100), id: 'live-1', text: 'a message that just arrived' });
      S.bus.emit('messages:changed', { chatID: 'c1' });
      // The message that arrives is drawn by the redraw it causes. The wait
      // is for that row, so the reader's place is measured after the
      // redraw and not before it.
      await until(() => drawn('live-1'), 500);
      add('a message arriving while scrolled up leaves the reader where they were',
        samePlace(offsetOf(liveRow), liveOffset) && !atBottomNow(),
        'the row ' + liveRow + ' moved from ' + fmt(liveOffset) + ' to ' + fmt(offsetOf(liveRow)));

      // --- the search reaches a hit far behind the drawn window --------------
      field.value = 'batt';
      field.dispatchEvent(new Event('input', { bubbles: true }));
      const landed = await waitFor(() => {
        const row = currentHitRow();
        return Boolean(row) && row.dataset.messageId === 'm0' && onScreen(row);
      });
      add('the search lands on the first hit even when it is far behind the window',
        landed && TS.threadSearchState().index === 0,
        'index ' + TS.threadSearchState().index + ', pages asked ' + pageCalls);

      const expected = ['m500', 'm1000', 'm1500'];
      const reached = [];
      for (let i = 0; i < expected.length; i += 1) {
        field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
        await waitFor(() => {
          const row = currentHitRow();
          return Boolean(row) && row.dataset.messageId === expected[i] && onScreen(row);
        }, 8000);
        const row = currentHitRow();
        reached.push({
          want: expected[i],
          got: row ? row.dataset.messageId : null,
          index: TS.threadSearchState().index,
          onScreen: onScreen(row),
        });
      }
      add('Enter steps to the next hit and puts it on screen',
        reached.every((r, i) => r.got === expected[i] && r.index === i + 1 && r.onScreen),
        JSON.stringify(reached));

      add('stepping never drops the reader at the newest message',
        !atBottomNow(),
        'scrollTop ' + scrollTop() + ' of ' + Math.round(listEl.scrollHeight));

      // --- a hit the store does not hold -------------------------------------
      // The search pages back to the beginning of the conversation and still
      // cannot draw it, so the list grows above the reader and the answer is
      // a sentence rather than a move.
      await T.openChat('c3');
      // The settle window after the chat opened: the app's own timer, and
      // nothing on the page says when it has passed. The wait stays.
      await settle(1800);
      // The reader has to be genuinely scrolled up. The middle of a window of
      // twenty messages is not: it is still inside the distance the thread
      // treats as "at the bottom", and a redraw then pins the view on purpose.
      listEl.scrollTop = 150;
      listEl.dispatchEvent(new Event('scroll'));
      // A page lands, and the reader is well clear of the bottom. The wait
      // is for that page: the oldest message it brings is on the screen
      // when it has, and the reader's place is measured after the redraw
      // the page caused.
      await until(() => drawn('m2930'), 900);
      const ghostRow = firstVisible();
      const ghostOffset = offsetOf(ghostRow);
      const ghostAway = !atBottomNow();
      searchImpl = () => [{ chatID: 'c3', id: 'ghost', text: 'batt in a message this app has never seen', ts: 1 }];
      TS.openThreadSearch();
      field.value = 'batt';
      field.dispatchEvent(new Event('input', { bubbles: true }));
      const said = await waitFor(() => /further back/.test(noteEl.textContent || ''));
      add('a hit that cannot be reached says so rather than moving the reader',
        ghostAway && said && samePlace(offsetOf(ghostRow), ghostOffset) && !atBottomNow(),
        'scrolled up to begin with ' + ghostAway + ', note ' + JSON.stringify(noteEl.textContent || '') + ', the row ' + ghostRow + ' moved from ' + fmt(ghostOffset) + ' to ' + fmt(offsetOf(ghostRow)));

      // --- a reconnect that brings earlier history back ----------------------
      // The reader is at the beginning of what the store held, so there is no
      // hint. The socket comes back and the store now knows there is more
      // behind it: the hint reappears above the reader, and that must not
      // shift the conversation under them.
      //
      // The thread draws a window of the conversation, so the hint is drawn
      // whenever the window does not start at the beginning of it. The chat
      // is opened on its oldest message, so the window starts at the
      // beginning of the conversation and the hint is absent until the store
      // says there is more behind what it holds.
      openPages.c1 = {
        messages: opening,
        complete: true,
        hasMore: false,
      };
      await T.openChat('c1', { focusMessageID: 'm0', focusMessageTs: 1000 });
      // The reader is put on the message they came from search for, and
      // the scroll to it happens on a frame - a window that is never
      // shown draws frames slowly. The wait is for the reader to be on
      // the row, which is the thing the case measures next.
      await until(() => {
        const node = listEl.querySelector('[data-message-id="m0"]');
        return Boolean(node) && onScreen(node);
      }, 1800);
      const backRow = firstVisible();
      const backOffset = offsetOf(backRow);
      const hintWasGone = !hint();
      const backWindow = JSON.stringify(T.threadWindow());
      const backTop = scrollTop();
      const backHeight = Math.round(listEl.scrollHeight);
      // The backfill finished while the socket was down, so the store holds
      // the earlier history now - and it has to hold it, not just say it
      // holds it. The thread asks the store for the rows behind the reader
      // as soon as the hint is up, and the store's answer is what decides
      // whether the hint stays: a store that says there is more behind this
      // chat on one read and nothing behind it on the next would take the
      // hint away again, and the case would be measuring the store's
      // contradiction rather than the thread.
      earlierKnown = true;
      openPages.c1 = {
        messages: [...opening, { ...mk(9000), id: 'missed-3', text: 'a message that arrived while the socket was down' }],
        complete: false,
        hasMore: true,
      };
      // The oldest message the chat holds. The earlier history comes
      // back as messages older than this one.
      const oldestHeld = Number((S.state.messages.get('c1') || [])[0]?.timestamp);
      await T.refreshActiveChat();
      // The earlier history is paged back in - the store says there is
      // more behind what the reader is on, and the thread asks for it -
      // and the redraw that follows has to leave the reader where they
      // were. The wait is for that page to have landed.
      await until(() => (S.state.messages.get('c1') || [])
        .some((m) => Number(m.timestamp) < oldestHeld), 600);
      add('a reconnect that brings earlier history back leaves the reader where they were',
        hintWasGone && Boolean(hint()) && samePlace(offsetOf(backRow), backOffset) && !atBottomNow(),
        'hint gone first ' + hintWasGone + ', hint back ' + Boolean(hint()) + ', the row ' + backRow + ' moved from ' + fmt(backOffset) + ' to ' + fmt(offsetOf(backRow))
        + ', window ' + backWindow + ' -> ' + JSON.stringify(T.threadWindow())
        + ', scrollTop ' + backTop + ' -> ' + scrollTop()
        + ', height ' + backHeight + ' -> ' + Math.round(listEl.scrollHeight));

      // --- a jump to a hit while the chat is still settling ------------------
      // scrollToBottom leaves a window in which the thread ignores scroll
      // events it did not cause. A jump to a hit inside that window is the
      // app moving the viewport on purpose, and a message arriving
      // afterwards must not find the thread still believing it is at the
      // bottom.
      searchImpl = () => [{ chatID: 'c1', id: 'm1500', text: 'batt in the middle of the conversation', ts: 2500 }];
      await T.openChat('c1');
      TS.openThreadSearch();
      field.value = 'batt';
      field.dispatchEvent(new Event('input', { bubbles: true }));
      const jumped = await waitFor(() => {
        const row = currentHitRow();
        return Boolean(row) && row.dataset.messageId === 'm1500' && onScreen(row) && !atBottomNow();
      }, 3000);
      const windowBeforeJump = JSON.stringify(T.threadWindow());
      S.upsertMessage('c1', { ...mk(9400), id: 'live-2', text: 'a message that arrived right after the jump' });
      S.bus.emit('messages:changed', { chatID: 'c1' });
      // The message arriving redraws the thread, and the window moves as
      // it does. The wait is for that redraw, so the reader is measured
      // on the hit after it and not before it.
      await until(() => JSON.stringify(T.threadWindow()) !== windowBeforeJump, 500);
      const still = currentHitRow();
      add('a message arriving right after a jump to a hit keeps the reader on the hit',
        jumped && Boolean(still) && still.dataset.messageId === 'm1500' && onScreen(still) && !atBottomNow(),
        'jumped ' + jumped + ', on the hit ' + (still ? still.dataset.messageId : 'nothing') + ', at the bottom ' + atBottomNow());

      // --- a jump while the chat is still settling and the list is growing ----
      // scrollToBottom re-pins to the bottom on every frame while the list is
      // still growing - images decoding do exactly that. A jump to a hit
      // inside that window has to stop the re-pin, or the next frame puts the
      // reader back at the newest message.
      //
      // Frames are taken away from the clock here. The re-pin only runs on a
      // frame, and a window that is never shown draws them slowly - measured:
      // about one a second while the app's own loops run, and none at all in
      // a second with 3000 rows drawn - so a case that waits in milliseconds
      // cannot tell a jump that held from a jump that was undone and then
      // left alone. Pumping them by hand puts the jump, and the frames that
      // follow it, inside the 1.5s window. The case also says so if the
      // re-pin was not running when the jump landed, so it cannot quietly
      // stop proving anything.
      searchImpl = (chatID, query) => small
        .filter((m) => m.text.includes(query))
        .map((m) => ({ chatID, id: m.id, text: m.text, ts: m.timestamp }));
      const realFrames = window.requestAnimationFrame;
      const queued = [];
      window.requestAnimationFrame = (cb) => { queued.push(cb); return queued.length; };
      const pump = (n) => {
        for (let i = 0; i < n; i += 1) {
          const batch = queued.splice(0, queued.length);
          for (const cb of batch) cb(performance.now());
        }
      };
      // The list grows by a spacer before every frame, the way decoding
      // images make it grow: that is what keeps the re-pin loop running. A
      // plain div is not enough - the list is a flex column, so an empty one
      // shrinks to nothing and only its gap is left.
      const pumpGrowing = (n) => {
        for (let i = 0; i < n; i += 1) {
          const spacer = document.createElement('div');
          spacer.style.cssText = 'flex: 0 0 40px; height: 40px;';
          listEl.append(spacer);
          pump(1);
        }
      };
      const pinnedNow = () => scrollTop() >= Math.round(listEl.scrollHeight - listEl.clientHeight) - 1;

      let repinLive = false;
      let answeredMs = -1;
      let held = null;
      try {
        const openedAt = performance.now();
        await T.openChat('c4');
        // Is the re-pin really running? Grow the list a lot and see whether
        // the next frames follow it to the bottom.
        const tall = document.createElement('div');
        tall.style.cssText = 'flex: 0 0 300px; height: 300px;';
        listEl.append(tall);
        pumpGrowing(3);
        repinLive = pinnedNow();

        TS.openThreadSearch();
        field.value = '20';
        field.dispatchEvent(new Event('input', { bubbles: true }));
        await waitFor(() => TS.threadSearchState().hits.length > 0, 3000);
        answeredMs = Math.round(performance.now() - openedAt);
        pump(2); // the frame the jump asked for
        pumpGrowing(10); // and the frames after it, the list still growing
        held = currentHitRow();
      } finally {
        window.requestAnimationFrame = realFrames;
      }
      add('a jump to a hit while the chat is still settling is not undone by the re-pin',
        repinLive && answeredMs >= 0 && answeredMs < 1200
          && Boolean(held) && held.dataset.messageId === 's20' && onScreen(held) && !atBottomNow(),
        'the re-pin was running ' + repinLive + ', the jump landed ' + answeredMs
          + 'ms into a 1500ms window, on the hit ' + (held ? held.dataset.messageId : 'nothing')
          + ', at the bottom ' + atBottomNow());

      // --- a page load asked for in one chat does not happen in the next -----
      // The scroll handler debounces the page load by 140ms, and a debounce
      // outlives a chat switch: a reader who scrolls up and then opens another
      // chat would have the chat they just opened paged behind their back.
      // Measured here: that page load is what used to take the scroll-up hint
      // away from the chat whose last message is deleted below.
      await T.openChat('c5');
      // The settle window after the chat opened: the app's own timer, and
      // nothing on the page says when it has passed. The wait stays.
      await settle(1800);
      const pagesBeforeSwitch = pageCalls;
      listEl.scrollTop = 0;
      listEl.dispatchEvent(new Event('scroll'));
      await T.openChat('c2');
      // The page load is debounced, and the expected behaviour here is
      // that it does not happen: there is nothing to wait for, and only a
      // timeout can catch a late wrong change, so the wait stays.
      await settle(600);
      add('a page load asked for in one chat does not happen in the chat just opened',
        pageCalls === pagesBeforeSwitch,
        'pages asked ' + (pageCalls - pagesBeforeSwitch));

      // --- a chat whose last drawn message is deleted ------------------------
      // Older history is still in the store, so the scroll-up hint is drawn
      // - and the thread is still empty, which has to be said.
      await T.openChat('c2');
      // The settle window after the chat opened: the app's own timer, and
      // nothing on the page says when it has passed. The wait stays.
      await settle(1800);
      S.setMessageDeleted('m1', true);
      S.bus.emit('messages:changed', { chatID: 'c2' });
      // The last message going leaves the chat empty, and the thread says
      // so by drawing the note. The wait is for that note, so the case
      // measures the thread as it is after the redraw.
      await until(() => Boolean(listEl.querySelector('.empty-note')), 400);
      add('a chat whose last drawn message is deleted still says it is empty',
        Boolean(listEl.querySelector('.empty-note')) && Boolean(hint()),
        'note ' + Boolean(listEl.querySelector('.empty-note')) + ', hint ' + Boolean(hint()));

      // --- opening a chat from a search result -------------------------------
      // A result is usually further back than the page a chat opens with, so
      // the thread has to page back for it - and say so when it cannot.
      const toastText = () => {
        const node = document.querySelector('#toast-root .toast');
        return node ? node.textContent : '';
      };
      document.getElementById('toast-root').replaceChildren();

      // Already on the opening page: nothing to page for, only the jump.
      await T.openChat('c5', { focusMessageID: 'm2985', focusMessageTs: 3985 });
      const onPage = await waitFor(() => rowOnScreen('m2985'), 8000);
      add('a search result on the opening page opens the chat on that message',
        onPage && !atBottomNow(),
        'on the row ' + onPage + ', at the bottom ' + atBottomNow());

      // Deeper than the opening page: the thread pages back, so the messages
      // around the hit are drawn too. Fetching the one message would leave a
      // hit with no conversation around it.
      await T.openChat('c5', { focusMessageID: 'm1500', focusMessageTs: 2500 });
      const deep = await waitFor(() => rowOnScreen('m1500'), 10000);
      const around = drawn('m1499') && drawn('m1501');
      add('a search result deeper than the opening page opens the chat on that message, with the conversation around it',
        deep && around && !atBottomNow(),
        'on the row ' + deep + ', the messages around it ' + around + ', at the bottom ' + atBottomNow());

      // Only Beeper knows it, and the store has nothing older to page: the
      // message itself is fetched and drawn.
      await T.openChat('c6', { focusMessageID: 'remote-9' });
      const fetched = await waitFor(() => rowOnScreen('remote-9'), 8000);
      add('a search result the store does not hold is fetched and drawn',
        fetched,
        'on the row ' + fetched);

      // Nothing can draw it. The reader is told, and left where the chat
      // opened rather than moved somewhere else.
      document.getElementById('toast-root').replaceChildren();
      getMessageImpl = () => null;
      await T.openChat('c6', { focusMessageID: 'ghost-9' });
      // The hit cannot be drawn, so the app says so. The wait is for that
      // sentence, which is the thing the case reads next.
      await until(() => /further back/.test(toastText()), 400);
      const saidSo = /further back/.test(toastText());
      add('a search result that cannot be reached says so rather than moving the reader',
        saidSo && !drawn('ghost-9') && atBottomNow(),
        'said ' + JSON.stringify(toastText()) + ', at the bottom ' + atBottomNow());

      // --- the reader's place is remembered, not read from the screen ------
      // A redraw that changes what is above the reader has to put them back
      // where they were. The place is remembered: it is where the reader was
      // last left, not where the last redraw happened to leave the screen.
      //
      // Reading it back from the screen each time walks the reader a
      // fraction of a pixel at a time: the browser snaps a scroll position to
      // whole device pixels, so putting a row back lands short of where it
      // was asked to go, and the next redraw starts from there. Measured here
      // over sixty redraws.
      await T.openChat('c7');
      // The settle window after the chat opened: the app's own timer, and
      // nothing on the page says when it has passed. The wait stays.
      await settle(1800);
      // Park the reader well inside the drawn window, so there is room above
      // them for the messages that arrive.
      listEl.scrollTop = 8000;
      listEl.dispatchEvent(new Event('scroll'));
      // The scroll is delivered to the app as it is dispatched, and what
      // the app does with it - remembering where the reader is - is not
      // on the page to be waited for. The wait stays as it is.
      await settle(600);
      const rememberedRow = firstVisible();
      const rememberedOffset = offsetOf(rememberedRow);
      const heldRow = (S.state.messages.get('c7') || [])
        .find((m) => m.id === rememberedRow);
      const rememberedTs = heldRow ? Number(heldRow.timestamp) : 0;
      // A message that sorts above the reader and inside the drawn window.
      // Each one is drawn, so each one is a redraw that changed what is
      // above the reader - and the case says so if one of them was not, so
      // it cannot pass by not redrawing at all.
      const REDRAWS = 60;
      let drawnAbove = 0;
      for (let i = 0; i < REDRAWS; i += 1) {
        S.upsertMessage('c7', {
          id: 'above-' + i,
          chatID: 'c7',
          timestamp: rememberedTs - 5 - i,
          text: 'a message that arrived above the reader',
          senderID: 's',
          senderName: 'Someone',
          type: 'TEXT',
          attachments: [],
        });
        S.bus.emit('messages:changed', { chatID: 'c7' });
        // Each message is drawn by the redraw it causes. The wait is for
        // that row, so the case counts the redraws that actually
        // happened rather than the ones that had time to.
        await until(() => drawn('above-' + i), 80);
        if (listEl.querySelector('[data-message-id="above-' + i + '"]')) drawnAbove += 1;
      }
      add('the reader\'s place is remembered across many redraws',
        rememberedRow !== null && drawnAbove === REDRAWS
          && samePlace(offsetOf(rememberedRow), rememberedOffset),
        'the row ' + rememberedRow + ' moved from ' + fmt(rememberedOffset)
          + ' to ' + fmt(offsetOf(rememberedRow)) + ' over ' + REDRAWS
          + ' redraws, ' + drawnAbove + ' of them drawn');

      // --- a full redraw puts the reader back where they were -------------
      // The thread draws a window of the conversation, and the window moves
      // when the reader reaches its edge. When it moves, everything it adds
      // is above the reader, and the redraw that follows has to put them back
      // where they were. That is the whole redraw, not only the rebuild a
      // message arriving causes.
      await T.openChat('c7');
      // The settle window after the chat opened: the app's own timer, and
      // nothing on the page says when it has passed. The wait stays.
      await settle(1800);
      const beforeWindow = JSON.stringify(T.threadWindow());
      // A row inside the drawn window and close enough to its top edge that
      // the window moves when the reader is there. It is measured before the
      // scroll event that moves it, so the place is the one the reader had.
      const edgeRow = listEl.querySelectorAll('[data-message-id]')[30];
      listEl.scrollTop += offsetOf(edgeRow.dataset.messageId);
      const movedRow = firstVisible();
      const movedOffset = offsetOf(movedRow);
      listEl.dispatchEvent(new Event('scroll'));
      // The window moves and the thread is drawn again. The wait is for
      // that, so the reader's place is measured after the redraw and not
      // before it.
      await until(() => JSON.stringify(T.threadWindow()) !== beforeWindow, 1200);
      const afterWindow = JSON.stringify(T.threadWindow());
      add('a full redraw puts the reader back where they were',
        movedRow !== null && beforeWindow !== afterWindow
          && samePlace(offsetOf(movedRow), movedOffset),
        'the row ' + movedRow + ' moved from ' + fmt(movedOffset) + ' to '
          + fmt(offsetOf(movedRow)) + ', the window ' + beforeWindow
          + ' -> ' + afterWindow);
    } catch (e) {
      add('the harness ran to completion', false, e && (e.stack || e.message));
    }

    return JSON.stringify(cases);
  })()
  `;

  await app.whenReady();
  // Longer than the default minute: this suite pages back through 1500
  // messages twice - once for the search inside the conversation and once for
  // opening a chat from a search result - and each page redraws the thread.
  harnessGuard(app, { label: 'check:scrollanchor', ms: 240000 });
  const win = new BrowserWindow({ show: false, width: 845, height: 656 });
  win.webContents.setZoomFactor(1.15);
  await win.loadFile(HARNESS);
  const result = await win.webContents.executeJavaScript(harness, true);
  app.exit(0);

  const cases = JSON.parse(result);

  // The wiring, which cannot be loaded here.
  const { src, handler } = reconnectHandler();
  const wired = handler.includes('refreshActiveChat()')
    && !handler.includes('openChat(')
    && /import\s*\{[^}]*\brefreshActiveChat\b[^}]*\}\s*from\s*'\.\/thread\.js'/.test(src);
  cases.push([
    'the reconnect handler refreshes the open chat in place rather than opening it',
    wired,
    'handler: ' + JSON.stringify(handler.slice(0, 200)),
  ]);

  const hits = searchResultWiring();
  cases.push([
    'a search result hands the thread the timestamp it pages back to',
    hits.sidebar && hits.modal && hits.main,
    'sidebar ' + hits.sidebar + ', message search ' + hits.modal + ', main ' + hits.main,
  ]);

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
