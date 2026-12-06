/**
 * Dev check: the rules behind searching inside a conversation.
 *
 * The matching rule, the merge of the two sources, the step order and the
 * highlighter all live in one module with no Electron and no thread import,
 * so they can be driven directly here. A rule that is wrong fails in this
 * file rather than in a thread nobody opened.
 *
 * Every case has a control that reproduces the behaviour it replaced,
 * because a suite that has been green over a feature nobody exercised is
 * worse than no suite at all.
 *
 * The DOM is generated from the real index.html, so the check cannot drift
 * from the app, and the API boundary is stubbed so no account and no network
 * are needed.
 *
 * Run with `npm run check:threadsearch`.
 */
const fs = require('fs');
const path = require('path');
const { pathToFileURL } = require('url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const HARNESS = path.join(__dirname, '.thread-search-harness.html');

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
  const os = require('os');
  app.setPath('userData', path.join(os.tmpdir(), 'bb-thread-search-profile'));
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
        const TS = await import(${JSON.stringify(js('thread-search.js'))});

        // --- the matching rule -------------------------------------------

        await add('a fragment of a word matches', () =>
          TS.matchesQuery('the battery is flat', 'batt') === true || 'the fragment did not match');

        await add('the whole word matches too', () =>
          TS.matchesQuery('the battery is flat', 'battery') === true || 'the word did not match');

        await add('a word that is not there does not match', () =>
          TS.matchesQuery('the battery is flat', 'batteryx') === false || 'it matched anyway');

        await add('the match ignores case', () =>
          TS.matchesQuery('The Battery Is Flat', 'BATTERY') === true || 'the case mattered');

        await add('every term of a multi-word query must be found', () =>
          (TS.matchesQuery('the battery is flat', 'flat batt') === true
            && TS.matchesQuery('the battery is flat', 'flat missing') === false)
          || 'the terms were not all required');

        await add('an empty query matches nothing', () =>
          TS.matchesQuery('anything', '') === false || 'an empty query matched');

        await add('a single word query is one word', () =>
          (TS.isSingleWord('battery') === true && TS.isSingleWord('flat battery') === false)
          || 'the word count was wrong');

        await add('CONTROL: an empty query is not a single word', () =>
          TS.isSingleWord('') === false || 'an empty query counted as a word');

        // --- the merge ----------------------------------------------------

        await add('two sources are merged into one list', () => {
          const merged = TS.mergeHits(
            [{ chatID: 'c1', id: 'a', text: 'x', ts: 1000 }],
            [{ chatID: 'c1', id: 'b', text: 'y', timestamp: 2000 }],
          );
          return (merged.length === 2 && merged[0].id === 'a' && merged[1].id === 'b')
            || ('got ' + JSON.stringify(merged.map((h) => h.id)));
        });

        await add('a message both sides know about appears once', () => {
          const merged = TS.mergeHits(
            [{ chatID: 'c1', id: 'a', text: 'x', ts: 1000 }],
            [{ chatID: 'c1', id: 'a', text: 'x', timestamp: 1000 }],
          );
          return merged.length === 1 || ('got ' + merged.length);
        });

        await add('the local copy wins, so a known message is not fetched again', () => {
          const merged = TS.mergeHits(
            [{ chatID: 'c1', id: 'a', text: 'x', ts: 1000 }],
            [{ chatID: 'c1', id: 'a', text: 'x', timestamp: 1000 }],
          );
          return merged[0].source === 'local' || ('the source is ' + merged[0].source);
        });

        await add('hits are ordered oldest first, so stepping forward walks down the thread', () => {
          // The two timestamps are far apart on purpose: the local hit is in
          // epoch millis and Beeper's is a date string, and the order has to
          // come out right whichever shape each side used.
          const merged = TS.mergeHits(
            [{ chatID: 'c1', id: 'new', text: 'x', ts: 1800000000000 }],
            [{ chatID: 'c1', id: 'old', text: 'y', timestamp: '2024-01-01T00:00:00Z' }],
          );
          return merged[0].id === 'old' || ('the first is ' + merged[0].id);
        });

        await add('CONTROL: a hit with no id is dropped rather than drawn', () => {
          const merged = TS.mergeHits([{ chatID: 'c1', text: 'x', ts: 1000 }], []);
          return merged.length === 0 || ('got ' + merged.length);
        });

        // --- the step order -----------------------------------------------

        await add('stepping forward from nothing lands on the first hit', () =>
          TS.nextIndex(-1, 5, 1) === 0 || ('got ' + TS.nextIndex(-1, 5, 1)));

        await add('stepping forward advances', () =>
          TS.nextIndex(0, 5, 1) === 1 || ('got ' + TS.nextIndex(0, 5, 1)));

        await add('stepping back from nothing lands on the last hit', () =>
          TS.nextIndex(-1, 5, -1) === 4 || ('got ' + TS.nextIndex(-1, 5, -1)));

        await add('stepping past the end wraps to the first', () =>
          TS.nextIndex(4, 5, 1) === 0 || ('got ' + TS.nextIndex(4, 5, 1)));

        await add('stepping back past the start wraps to the last', () =>
          TS.nextIndex(0, 5, -1) === 4 || ('got ' + TS.nextIndex(0, 5, -1)));

        await add('CONTROL: with no hits there is nowhere to step to', () =>
          TS.nextIndex(-1, 0, 1) === -1 || ('got ' + TS.nextIndex(-1, 0, 1)));

        // --- the highlighter, against real markup --------------------------

        await add('a match in the thread is marked', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">the battery is flat</div></div>';
          const count = TS.highlightIn(root, 'batt');
          return (count === 1 && root.querySelectorAll('mark.ts-hit').length === 1)
            || ('marked ' + count);
        });

        await add('the mark holds the matched text', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">the battery is flat</div></div>';
          TS.highlightIn(root, 'batt');
          return root.querySelector('mark.ts-hit').textContent === 'batt'
            || ('the mark reads ' + root.querySelector('mark.ts-hit').textContent);
        });

        await add('a match inside markup is still found', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">a <strong>batt</strong>ery here</div></div>';
          const count = TS.highlightIn(root, 'batt');
          return count === 1 || ('marked ' + count);
        });

        await add('CONTROL: words that are not there are not marked', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">plain words</div></div>';
          const count = TS.highlightIn(root, 'strong');
          return count === 0 || ('marked ' + count);
        });

        await add('every match is marked, not only the first', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">batt and batt and batt</div></div>';
          const count = TS.highlightIn(root, 'batt');
          return count === 3 || ('marked ' + count);
        });

        await add('the text around a match is left exactly as it was', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">the battery is flat</div></div>';
          TS.highlightIn(root, 'batt');
          return root.textContent === 'the battery is flat'
            || ('the text reads ' + root.textContent);
        });

        await add('clearing removes every mark and keeps the text', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">the battery is flat</div></div>';
          TS.highlightIn(root, 'batt');
          const cleared = TS.clearHighlights(root);
          return (cleared === 1
            && root.querySelectorAll('mark.ts-hit').length === 0
            && root.textContent.includes('the battery is flat'))
            || ('cleared ' + cleared);
        });

        await add('CONTROL: a mark that was not ours is left alone', () => {
          const root = document.getElementById('message-list');
          root.innerHTML = '<div class="msg"><div class="msg-text">a <mark>real</mark> mark</div></div>';
          TS.clearHighlights(root);
          return root.querySelectorAll('mark').length === 1 || 'it removed a mark it did not make';
        });

        // --- the interface, driven through the wiring the app installs -----

        const envelope = (data) => ({ ok: true, data });
        const bubble = (id, ts, text, sender, chatID) => ({
          id, chatID: chatID || 'c-note', accountID: 'a1', senderID: sender,
          senderName: sender === 'a1' ? 'Me' : 'Them', text,
          timestamp: ts, isSender: sender === 'a1', type: 'TEXT',
        });

        const searchCalls = [];
        const refreshCalls = [];
        const shown = [];
        const states = [];
        let closes = 0;
        let reveal = null;

        // What the waits look at.
        //
        // The search runs on a debounce and then asks two sources, so the
        // wait is for the search to have happened rather than for a fixed
        // time: the counter only reaches its final value once the hits
        // have been counted, and "Searching..." is not that value.
        const countText = () => document.getElementById('thread-search-count').textContent;
        const noteText = () => document.getElementById('thread-search-note').textContent;
        const rowHidden = () => document.getElementById('thread-search-row').hidden === true;
        const drawn = (id) => document.querySelector('[data-message-id="' + id + '"]') !== null;
        const searched = (before, ms) => until(() => (
          searchCalls.length > before && /of\s*\d+/.test(countText())
        ), ms);
        const searchedNothing = (before, ms) => until(() => (
          searchCalls.length > before && countText() === 'No matches'
        ), ms);
        window.beeper = {
          on: { searchResultsReveal: (fn) => { reveal = fn; } },
          chats: {
            list: async () => envelope([]),
            get: async () => envelope(null),
            patch: async () => envelope({}),
            markRead: async () => envelope(true),
            markUnread: async () => envelope(true),
            archive: async () => envelope(true),
            create: async () => envelope({}),
          },
          messages: {
            list: async () => envelope({ items: [], hasMore: false }),
            // One hit this machine has never stored, and the newest of the
            // lot, so no existing step lands on it by accident and the
            // reveal of it is the only thing that fetches it.
            search: async () => envelope({
              items: [{
                chatID: 'c-note', id: 'remote-2', text: 'a battery only Beeper has',
                timestamp: 9500, senderID: 'a2', senderName: 'Them',
              }],
            }),
            get: async (chatID, messageID) => envelope({
              id: messageID, chatID, accountID: 'a2', senderID: 'a2', senderName: 'Them',
              text: 'a message only Beeper had', timestamp: 1500,
              isSender: false, type: 'TEXT',
            }),
          },
          search: {
            resultsShow: async (payload) => { shown.push(payload); return envelope(true); },
            resultsState: async (payload) => { states.push(payload); return envelope(true); },
            resultsClose: async () => { closes += 1; return envelope(true); },
          },
          history: {
            open: async (chatID) => envelope({
              messages: chatID === 'c-other'
                ? [bubble('o1', 1000, 'a different conversation', 'a2', 'c-other')]
                : [
                    bubble('m1', 1000, 'the battery is flat', 'a2'),
                    bubble('m2', 2000, 'a battery in the bag', 'a2'),
                    bubble('m3', 3000, 'batt batt batt', 'a1'),
                  ],
              complete: true,
              hasMore: false,
            }),
            page: async () => envelope({
              messages: [bubble('m0', 500, 'the oldest battery', 'a2')],
              hasMore: false,
              complete: true,
            }),
            // The rows either side of a timestamp. A read of the store that is
            // bounded, rather than a walk back through every older page.
            around: async (chatID, ts, opts) => {
              const before = opts?.before ?? 100;
              const after = opts?.after ?? 100;
              const known = [
                bubble('m0', 500, 'the oldest battery', 'a2'),
                bubble('m1', 1000, 'the battery is flat', 'a2'),
                bubble('m2', 2000, 'a battery in the bag', 'a2'),
                bubble('m3', 3000, 'batt batt batt', 'a1'),
              ];
              return envelope({
                messages: known.filter(
                  (m) => m.timestamp >= ts - before && m.timestamp <= ts + after,
                ),
                hasBefore: true,
                hasAfter: true,
              });
            },
            upsert: async () => envelope({ written: 1 }),
            search: async () => envelope([]),
            searchInChat: async (chatID, query) => {
              searchCalls.push({ chatID, query });
              // Three hits, not two: with two of them, forward and backward
              // land on the same one, and an arrow that stepped the wrong
              // way could not be told apart from one that stepped right.
              const found = [
                { chatID: 'c-note', id: 'm1', text: 'the battery is flat', ts: 1000, senderID: 'a2', senderName: 'Them' },
                { chatID: 'c-note', id: 'm2', text: 'a battery in the bag', ts: 2000, senderID: 'a2', senderName: 'Them' },
                { chatID: 'c-note', id: 'm3', text: 'batt batt batt', ts: 3000, senderID: 'a1', senderName: 'Me' },
                // Never drawn by the thread and never paged to, so a reveal of
                // it is the one that has to be said so rather than answered
                // with a move somewhere else.
                { chatID: 'c-note', id: 'm9', text: 'a battery nobody has', ts: 9000, senderID: 'a2', senderName: 'Them' },
              ];
              // The store answers with what it found, so a query that matches
              // none of them comes back empty, as it would there.
              const needle = String(query || '').toLowerCase();
              return envelope(found.filter((hit) => hit.text.toLowerCase().includes(needle)));
            },
            status: async () => envelope({ messages: 0, chats: 0, bytes: 0 }),
            refresh: async (chatID) => {
              refreshCalls.push(chatID);
              return envelope({ queued: true });
            },
            jobs: async () => envelope({ jobs: [] }),
          },
        };

        const S = await import(${JSON.stringify(js('state.js'))});
        const T = await import(${JSON.stringify(js('thread.js'))});
        T.initThread();
        S.state.chats.set('c-note', {
          id: 'c-note', accountID: 'a1', title: 'A conversation', type: 'single',
          participants: { items: [{ isSelf: true }, { isSelf: false }] },
        });
        // The account the reader is signed in as, so a hit they wrote can be
        // told apart from one somebody else wrote. A hit carries a senderID
        // and no isSender.
        S.state.accounts.push({ accountID: 'a1', user: { id: 'a1' } });
        await T.openChat('c-note');
        // The open draws the conversation, and the rest of the suite needs
        // it drawn: the search marks go on these rows.
        await until(() => drawn('m3'), 150);

        await add('the header has a search button', () =>
          Boolean(document.getElementById('btn-thread-search')) || 'there is no button');

        await add('the search row is hidden until the button is used', () =>
          document.getElementById('thread-search-row').hidden === true || 'the row was already open');

        await add('the button opens the row', () => {
          document.getElementById('btn-thread-search').click();
          return document.getElementById('thread-search-row').hidden === false || 'the row stayed shut';
        });

        await add('typing in the row searches the open chat', async () => {
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          return TS.threadSearchState().query === 'batt' || 'the query never arrived';
        });

        await add('and it asked the store about the chat that is open', () =>
          (searchCalls.length > 0 && searchCalls[0].chatID === 'c-note')
          || ('the store was asked ' + JSON.stringify(searchCalls)));

        await add('and the counter says how many there are', () =>
          /of\s*\d+/.test(document.getElementById('thread-search-count').textContent)
          || ('the counter reads ' + document.getElementById('thread-search-count').textContent));

        await add('and the matches are marked in the thread', () =>
          document.querySelectorAll('#message-list mark.ts-hit').length > 0 || 'nothing was marked');

        await add('the current match is marked apart from the others', () =>
          document.querySelectorAll('#message-list mark.ts-hit.is-current').length === 1
          || ('there are ' + document.querySelectorAll('#message-list mark.ts-hit.is-current').length));

        await add('Enter steps to the next match', async () => {
          const before = TS.threadSearchState().index;
          document.getElementById('thread-search-input')
            .dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
          await until(() => TS.threadSearchState().index !== before, 150);
          const after = TS.threadSearchState().index;
          return (after !== before) || ('the index stayed at ' + after);
        });

        await add('Shift+Enter steps back', async () => {
          const before = TS.threadSearchState().index;
          document.getElementById('thread-search-input')
            .dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', shiftKey: true, bubbles: true }));
          await until(() => TS.threadSearchState().index !== before, 150);
          const after = TS.threadSearchState().index;
          return (after !== before) || ('the index stayed at ' + after);
        });

        // The arrows do the same thing as the keys, and they are what the
        // row is read as being for. Until now only the keys were checked, so
        // the two buttons on screen were never driven by anything.
        await add('the next button steps to the next match', async () => {
          const before = TS.threadSearchState();
          const total = before.hits.length;
          document.getElementById('thread-search-next').click();
          await until(() => TS.threadSearchState().index !== before.index, 150);
          const after = TS.threadSearchState().index;
          const expected = (before.index + 1) % total;
          return after === expected || ('the index went to ' + after + ', not ' + expected);
        });

        await add('the previous button steps back', async () => {
          const before = TS.threadSearchState();
          const total = before.hits.length;
          document.getElementById('thread-search-prev').click();
          await until(() => TS.threadSearchState().index !== before.index, 150);
          const after = TS.threadSearchState().index;
          const expected = (before.index - 1 + total) % total;
          return after === expected || ('the index went to ' + after + ', not ' + expected);
        });

        await add('the mark on screen follows the button', async () => {
          const before = TS.threadSearchState().index;
          document.getElementById('thread-search-next').click();
          await until(() => TS.threadSearchState().index !== before, 150);
          const state = TS.threadSearchState();
          const marked = document.querySelector('#message-list mark.ts-hit.is-current');
          const hit = state.hits[state.index];
          if (!marked || !hit) return 'nothing is marked as current';
          const id = marked.closest('[data-message-id]')?.getAttribute('data-message-id');
          return id === hit.id || ('the mark is on ' + id + ', not ' + hit.id);
        });

        // Stepping to a match the user cannot see is the same as not stepping
        // at all, so the arrow has to bring it into view.
        //
        // The window is hidden, so it has no layout and nothing in it can be
        // measured - a rectangle of zero is inside every pane, and an
        // assertion about where the match sits would pass with the scrolling
        // taken out. So the call is watched instead: the app asking the
        // browser to scroll the match into view is the part that belongs to
        // the app.
        await add('the arrow brings the match into view', async () => {
          const scrolled = [];
          const real = Element.prototype.scrollIntoView;
          Element.prototype.scrollIntoView = function (options) {
            scrolled.push(this);
            try { return real.call(this, options); } catch (e) { return undefined; }
          };
          try {
            document.getElementById('thread-search-next').click();
            // The scroll is asked for in the next frame, so the wait is for
            // the scroll rather than for a fixed time.
            await until(() => scrolled.length > 0, 150);
          } finally {
            Element.prototype.scrollIntoView = real;
          }
          const state = TS.threadSearchState();
          const hit = state.hits[state.index];
          if (!hit) return 'there is no current match';
          const found = scrolled.some(
            (el) => el.closest('[data-message-id]')?.getAttribute('data-message-id') === hit.id,
          );
          return found === true
            || ('the match ' + hit.id + ' was not brought into view; '
              + (scrolled.length ? 'something else was' : 'nothing was'));
        });

        await add('clearing the query removes every mark', async () => {
          const field = document.getElementById('thread-search-input');
          field.value = '';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          // The empty query is searched for on the same debounce, and that
          // search is what takes the marks out.
          await until(() => TS.threadSearchState().query === '', 400);
          return document.querySelectorAll('#message-list mark.ts-hit').length === 0
            || 'a mark was left behind';
        });

        await add('CONTROL: with no matches there is nowhere for the arrow to go', async () => {
          document.getElementById('thread-search-next').click();
          await settle(150);
          const state = TS.threadSearchState();
          return state.index === -1 && state.hits.length === 0
            || ('the index went to ' + state.index + ' with ' + state.hits.length + ' hits');
        });

        await add('Escape closes the row', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
          await until(rowHidden, 150);
          return document.getElementById('thread-search-row').hidden === true || 'the row stayed open';
        });

        await add('CONTROL: the sidebar search is not this search', () =>
          document.getElementById('search-input') !== document.getElementById('thread-search-input')
          || 'the two searches share an input');

        // --- reaching the rest of the conversation -------------------------

        await add('a hit only Beeper knows about is fetched and drawn', async () => {
          const fetched = await TS.fetchRemoteHit({
            chatID: 'c-note', id: 'remote-1', ts: 1500, source: 'remote',
          });
          if (fetched !== true) return 'the hit was not fetched';
          await until(() => drawn('remote-1'), 200);
          const list = document.getElementById('message-list');
          return list.querySelector('[data-message-id="remote-1"]') !== null
            || 'the message was not drawn';
        });

        await add('CONTROL: a hit the store already holds is not fetched again', async () => {
          const fetched = await TS.fetchRemoteHit({
            chatID: 'c-note', id: 'm1', ts: 1000, source: 'local',
          });
          return fetched === false || 'a known hit was fetched anyway';
        });

        await add('a refresh of the chat is queued', async () => {
          refreshCalls.length = 0;
          await TS.queueHistoryRefresh('c-note');
          await until(() => refreshCalls.includes('c-note'), 150);
          return refreshCalls.includes('c-note')
            || ('the refresh was not queued for ' + JSON.stringify(refreshCalls));
        });

        await add('a hit older than the drawn window is reached', async () => {
          const reached = await T.centreOn(500);
          await until(() => drawn('m0'), 200);
          const list = document.getElementById('message-list');
          return (reached === true && list.querySelector('[data-message-id="m0"]') !== null)
            || ('reached ' + reached + ', drawn '
              + Boolean(list.querySelector('[data-message-id="m0"]')));
        });

        await add('CONTROL: a timestamp the conversation does not hold is not reached', async () => {
          const reached = await T.centreOn(9000);
          return reached === false || ('reached ' + reached);
        });

        // --- the results window -------------------------------------------

        await add('the search hands its hits to the results window', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          const sent = shown.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await until(() => searchCalls.length > calls && shown.length > sent, 400);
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
          await until(() => TS.threadSearchState().index === 2, 250);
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
          await until(() => states.length > 0, 250);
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
            await until(() => noteText().length > 0, 300);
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
            // The scroll is asked for in the next frame, so the wait is for
            // the scroll rather than for a fixed time.
            await until(() => scrolled.some(
              (el) => el.closest('[data-message-id]')?.getAttribute('data-message-id') === 'remote-2',
            ), 300);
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

        // Clearing the query ends the search, and the list of hits that
        // belonged to it goes with it. Nothing is sent in its place: the
        // empty-query branch returns before the hits are handed over, so a
        // window that is still open would be showing a search that no longer
        // exists.
        await add('clearing the query closes the results window', async () => {
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          const before = closes;
          const shownBefore = shown.length;
          field.value = '';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await until(() => TS.threadSearchState().query === '', 400);
          return (closes === before + 1 && shown.length === shownBefore)
            || ('closes went from ' + before + ' to ' + closes
              + ', shown went from ' + shownBefore + ' to ' + shown.length);
        });

        // A search that finds nothing still says so. The main process will
        // not open a window for an empty list, but one that is already open
        // has to be told, or it keeps showing the hits of a query that is no
        // longer the one being asked.
        await add('a search that finds nothing still tells the results window', async () => {
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'kettle';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searchedNothing(calls, 400);
          const last = shown[shown.length - 1];
          if (!last) return 'nothing was sent';
          return (Array.isArray(last.hits) && last.hits.length === 0 && last.query === 'kettle')
            || ('sent ' + JSON.stringify({ query: last.query, hits: last.hits }));
        });

        await add('closing the search closes the results window', async () => {
          const before = closes;
          document.getElementById('thread-search-input')
            .dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
          await until(() => closes === before + 1, 200);
          return closes === before + 1 || ('closes went from ' + before + ' to ' + closes);
        });

        await add('a message arriving during a search does not wipe the marks', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          const before = document.querySelectorAll('#message-list mark.ts-hit').length;

          // A new message makes the thread rebuild itself, which is exactly
          // when the marks would be lost if they were not put back.
          //
          // The message has to land inside the drawn window. One that lands
          // after the last drawn row is not drawn, so the thread does not
          // rebuild, and the marks were never at risk - the case would pass
          // without the rule being observed at all.
          S.upsertMessages('c-note', [bubble('m4', 2500, 'a new message', 'a2')]);
          // The rebuild draws the new message, so the row being there is
          // what says the rebuild has happened.
          await until(() => drawn('m4'), 250);

          const after = document.querySelectorAll('#message-list mark.ts-hit').length;
          return (before > 0 && after === before)
            || ('before ' + before + ', after ' + after);
        });

        await add('re-opening the same conversation keeps the marks', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          const before = document.querySelectorAll('#message-list mark.ts-hit').length;

          // The same conversation, so the search stays open while the thread
          // is rebuilt from scratch underneath it.
          //
          // The rebuild puts new rows and new marks in place, so the mark
          // that was there is a different one afterwards: that is what says
          // the rebuild has happened, and the marks are read after it.
          const mark = document.querySelector('#message-list mark.ts-hit');
          await T.openChat('c-note');
          await until(() => document.querySelector('#message-list mark.ts-hit') !== mark, 250);

          const after = document.querySelectorAll('#message-list mark.ts-hit').length;
          return (before > 0 && after === before)
            || ('before ' + before + ', after ' + after);
        });

        // --- the marks belong to one conversation --------------------------

        await add('CONTROL: opening another conversation clears the marks', async () => {
          document.getElementById('btn-thread-search').click();
          const field = document.getElementById('thread-search-input');
          const calls = searchCalls.length;
          field.value = 'batt';
          field.dispatchEvent(new Event('input', { bubbles: true }));
          await searched(calls, 400);
          const marked = document.querySelectorAll('#message-list mark.ts-hit').length;

          S.state.chats.set('c-other', {
            id: 'c-other', title: 'Another conversation', type: 'single',
            participants: { items: [{ isSelf: true }, { isSelf: false }] },
          });
          await T.openChat('c-other');
          // Changing the conversation closes the search, so the row being
          // shut is what says the search is over.
          await until(rowHidden, 200);

          return (marked > 0
            && document.querySelectorAll('#message-list mark.ts-hit').length === 0
            && document.getElementById('thread-search-row').hidden === true)
            || ('marked ' + marked
              + ', left ' + document.querySelectorAll('#message-list mark.ts-hit').length
              + ', row hidden ' + document.getElementById('thread-search-row').hidden);
        });
      }
    })()
  `;

  await app.whenReady();
  harnessGuard(app, { label: 'check:threadsearch' });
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

  // The wiring across the processes is checked against the source: a hit
  // that only Beeper knows about has to be fetched by id, and a break in any
  // of the three lists leaves the fetch doing nothing at all, with nothing
  // on screen to say so.
  //
  // The channel name is a string on both sides of the bridge, and a typo on
  // one side only leaves both source checks green while the feature does
  // nothing. So the two names are read out of the source and compared.
  const preloadSrc = fs.readFileSync(path.join(ROOT, 'src', 'preload', 'preload.js'), 'utf8');
  const ipcSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'ipc.js'), 'utf8');
  const apiSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'api.js'), 'utf8');
  const mainSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'main.js'), 'utf8');
  const mainProcessSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'main.js'), 'utf8');

  const preloadChannel = (preloadSrc.match(/get: \(chatID, messageID\) => invoke\('([^']+)'/) || [])[1];
  const ipcChannel = (ipcSrc.match(/ipcMain\.handle\('([^']+)', handle\(async \(chatID, messageID\)/) || [])[1];

  const sourceCases = [
    ['the preload can ask for one message',
      /get: \(chatID, messageID\) => invoke\('messages:get'/.test(preloadSrc)],
    ['the main process has a handler for it',
      /ipcMain\.handle\('messages:get'/.test(ipcSrc)],
    ['and the two sides are talking about the same channel',
      Boolean(preloadChannel) && preloadChannel === ipcChannel,
      `the preload listens on "${preloadChannel}", the main process handles "${ipcChannel}"`],
    ['the renderer can ask for one message',
      /get: \(chatID, messageID\) => window\.beeper\.messages\.get\(/.test(apiSrc)],
    // The global Escape handler runs in the capture phase, so it sees the key
    // before the search row's own handler does. Without this guard one Escape
    // would close the row and the conversation behind it, and nothing in the
    // harness could catch it, because the harness does not load main.js.
    ['the global Escape handler leaves the conversation search alone',
      /if \(event\.target\?\.id === 'thread-search-input'\) return;/.test(mainSrc)],
    ['the main window can ask for the results window',
      /resultsShow: \(payload\) => invoke\('search:results:show', payload\)/.test(preloadSrc)],
    ['and the main process handles it',
      /ipcMain\.handle\('search:results:show'/.test(ipcSrc)],
    ['the renderer mirror has it too',
      /resultsShow: \(payload\) => window\.beeper\.search\.resultsShow\(payload\)/.test(apiSrc)],
    ['the reveal push is the same channel on both sides',
      /searchResultsReveal: \(fn\) => on\('search:results:reveal', fn\)/.test(preloadSrc)
      && /webContents\.send\('search:results:reveal'/.test(mainProcessSrc)],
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
