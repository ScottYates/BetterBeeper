/**
 * Dev check: editing a message you have already sent.
 *
 * The rules that decide what can be edited live in one module with no
 * Electron and no thread import, so they can be driven directly here. A rule
 * that is wrong fails in this file rather than in a chat nobody opened.
 *
 * Every case has a control that reproduces the behaviour it replaced,
 * because a suite that has been green over a feature nobody exercised is
 * worse than no suite at all.
 *
 * The DOM is generated from the real index.html, so the check cannot drift
 * from the app, and the API boundary is stubbed so no account and no network
 * are needed.
 *
 * Run with `npm run check:composeredit`.
 */
const fs = require('fs');
const path = require('path');
const { pathToFileURL } = require('url');
const harnessGuard = require('./harness-guard');

const ROOT = path.join(__dirname, '..');
const js = (name) => pathToFileURL(path.join(ROOT, 'src', 'renderer', 'js', name)).href;
const INDEX_HTML = path.join(ROOT, 'src', 'renderer', 'index.html');
const HARNESS = path.join(__dirname, '.composer-edit-harness.html');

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
  app.setPath('userData', path.join(os.tmpdir(), 'bb-composer-edit-profile'));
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
        const CE = await import(${JSON.stringify(js('composer-edit.js'))});

        // --- the session, driven through the app ---------------------------

        // The rules that decide what can be edited are checked in their own
        // suite, check:composereditrules, which runs them under plain Node
        // with no window at all. What is left here is the app: the session,
        // the banner, the thread, the menu and the store.
        const NOW = Date.parse('2026-11-08T12:00:00Z');

        // The messages the chat holds are timestamped against the real clock.
        //
        // The chat's edit window is twenty-four hours, so a fixed timestamp
        // stops being editable the moment the clock passes it - and then
        // nothing in the chat can be edited at all, and the suite stops being
        // about editing while every case that needs an edit still passes the
        // ones that do not. It failed that way on 2026-11-09, a day after it
        // was written, with nothing in the app having changed.
        const LIVE = Date.now();


        const editCalls = [];
        const storeCalls = [];

        const envelope = (data) => ({ ok: true, data });
        const bubble = (id, ts, text, over) => Object.assign({
          id, chatID: 'c-edit', accountID: 'a1', senderID: 'a1', senderName: 'Me',
          text, timestamp: ts, isSender: true, type: 'TEXT', attachments: [],
        }, over || {});

        // A chat where nothing of yours can be edited any more.
        //
        // This is the measured case: Corinne's Signal chat, where every one
        // of your messages is older than the twenty-four hours Signal allows.
        // The up arrow did nothing at all there, and an arrow that does
        // nothing is the same thing as a broken key.
        const staleMessages = [
          bubble('stale-old', new Date(LIVE - 96 * 3600 * 1000).toISOString(), 'four days ago', { chatID: 'c-stale' }),
          bubble('stale-new', new Date(LIVE - 94 * 3600 * 1000).toISOString(), 'four days ago, a little newer', { chatID: 'c-stale' }),
        ];

        window.beeper = {
          on: () => {},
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
            search: async () => envelope({ items: [] }),
            get: async () => envelope(null),
            edit: async (chatID, messageID, text) => {
              editCalls.push({ chatID, messageID, text });
              return envelope({ id: messageID, chatID, text });
            },
          },
          assets: {
            resolve: async () => envelope(null),
            download: async () => envelope(null),
            reupload: async () => envelope(null),
            saveAs: async () => envelope(null),
            pick: async () => envelope([]),
            upload: async () => envelope(null),
            uploadBytes: async () => envelope(null),
          },
          history: {
            // Five messages, and the two in the middle cannot be edited:
            // one is not mine and one has a picture. With only two eligible
            // messages the step could never be caught skipping anything, so
            // the skipping would be untested.
            open: async (chatID) => envelope({
              messages: chatID === 'c-stale' ? staleMessages : [
                bubble('oldest', new Date(LIVE - 5000).toISOString(), 'the oldest one'),
                bubble('theirs', new Date(LIVE - 4000).toISOString(), 'not mine', { isSender: false }),
                bubble('pictures', new Date(LIVE - 3000).toISOString(), 'with a picture', { attachments: [{ mimeType: 'image/png' }] }),
                bubble('middle', new Date(LIVE - 2000).toISOString(), 'the middle one'),
                bubble('newest', new Date(LIVE - 1000).toISOString(), 'the newest one'),
              ],
              complete: true,
              hasMore: false,
            }),
            page: async () => envelope({ messages: [], hasMore: false, complete: true }),
            upsert: async (chatID, message) => {
              storeCalls.push({ chatID, id: message.id, text: message.text });
              return envelope({ written: 1 });
            },
            search: async () => envelope([]),
            searchInChat: async () => envelope([]),
            status: async () => envelope({ messages: 0, chats: 0, bytes: 0 }),
            refresh: async () => envelope({ queued: true }),
            jobs: async () => envelope({ jobs: [] }),
          },
        };

        const S = await import(${JSON.stringify(js('state.js'))});
        const T = await import(${JSON.stringify(js('thread.js'))});

        // What the waits look at.
        //
        // Every wait is for the thing the case is about to assert, so the
        // condition is false before the work and true once the work has
        // finished. A case whose expected behaviour is that nothing
        // happened keeps its sleep: there is nothing to wait for, and only
        // a timeout can catch a late wrong change.
        const bubbleText = (id) => {
          const node = document.querySelector('[data-message-id="' + id + '"] .bubble-text');
          return node ? node.textContent : '';
        };
        const threadDrawn = () => document.querySelectorAll('#message-list [data-message-id]').length > 0;
        const chatOpen = (chatID, ms) => until(() => (
          S.state.activeChatID === chatID && threadDrawn()
        ), ms);

        T.initThread();
        S.state.chats.set('c-edit', {
          id: 'c-edit',
          title: 'A conversation',
          type: 'single',
          participants: { items: [{ isSelf: true }, { isSelf: false }] },
          capabilities: { edit: 2, editMaxCount: 10, editMaxAge: 86400 },
        });
        await T.openChat('c-edit');
        await chatOpen('c-edit', 150);

        const composer = document.getElementById('composer');
        const banner = document.getElementById('edit-preview');
        const press = (key, extra) => composer.dispatchEvent(
          new KeyboardEvent('keydown', Object.assign({ key, bubbles: true }, extra || {})),
        );

        await add('the banner exists and is hidden to begin with', () =>
          (banner !== null && banner.hidden === true) || 'there is no banner');

        await add('the up arrow on an empty composer opens an edit', () => {
          press('ArrowUp');
          return CE.isEditing() === true || 'no edit was opened';
        });

        await add('the composer holds the text of the message being edited', () =>
          composer.value === 'the newest one' || ('it holds ' + composer.value));

        await add('the cursor is at the end of the text being edited', () => {
          // The end of the text is where the cursor belongs when a message is
          // loaded into the composer: the text that was loaded is the whole
          // message, and the cursor at its end is where the next edit starts.
          //
          // The browser puts the cursor at the end when a value is assigned,
          // and the focus helper puts it there for every other path into the
          // composer, so this case guards the behaviour rather than one line
          // of code.
          press('ArrowUp');
          const at = composer.selectionStart;
          const end = composer.value.length;
          // Put the session back where the next case expects it: an edit on
          // the newest message, with the composer holding its text.
          CE.cancelEdit();
          press('ArrowUp');
          return (at === end) || ('the cursor is at ' + at + ' of ' + end);
        });

        await add('the composer is made big enough for the text being edited', () => {
          press('ArrowUp');
          const style = window.getComputedStyle(composer);
          // The text has to wrap, or a long message is one line that scrolls
          // sideways and the end of it - and the cursor with it - is off the
          // screen.
          const wrapping = style.whiteSpace === 'pre-wrap';
          // And the box has to be sized by what is in it, rather than pinned
          // to one line.
          const sized = style.fieldSizing === 'content';
          // And it has to stop somewhere, or a long message eats the thread.
          const capped = parseFloat(style.maxHeight) > 0;
          CE.cancelEdit();
          press('ArrowUp');
          return (wrapping && sized && capped)
            || ('white-space ' + style.whiteSpace
              + ', field-sizing ' + style.fieldSizing
              + ', max-height ' + style.maxHeight);
        });

        await add('CONTROL: the composer is one line when it is not editing', () => {
          CE.cancelEdit();
          const style = window.getComputedStyle(composer);
          const oneLine = style.whiteSpace === 'pre' && style.fieldSizing !== 'content';
          press('ArrowUp');
          return oneLine
            || ('white-space ' + style.whiteSpace + ', field-sizing ' + style.fieldSizing);
        });

        await add('the banner says what is being edited', () =>
          /Editing message/.test(document.getElementById('edit-preview-text').textContent)
          || 'the banner says nothing');

        await add('the message being edited is marked in the thread', () => {
          // The bubble is marked, not replaced: the text being changed is in
          // the composer, and the bubble keeps showing what it says. The
          // marker is on the wrap the thread draws, and the wrap is what the
          // stylesheet outlines.
          const session = CE.editSession();
          const node = document.querySelector('[data-message-id="' + session.messageID + '"]');
          const wrap = node && node.querySelector('.msg-bubble-wrap');
          return (wrap && wrap.classList.contains('is-editing'))
            || 'the bubble of the message being edited is not marked';
        });

        await add('the composer placeholder says an edit is in progress', () =>
          /edit/i.test(composer.placeholder) || ('it reads ' + composer.placeholder));

        await add('the up arrow again steps to the older message', () => {
          press('ArrowUp');
          return composer.value === 'the middle one' || ('it holds ' + composer.value);
        });

        await add('CONTROL: the up arrow steps over another person\'s message and over a picture', () => {
          press('ArrowUp');
          return composer.value === 'the oldest one' || ('it holds ' + composer.value);
        });

        await add('CONTROL: there is nothing older to step to', () => {
          press('ArrowUp');
          return composer.value === 'the oldest one' || ('it holds ' + composer.value);
        });

        await add('the down arrow steps back to the newer message', () => {
          press('ArrowDown');
          press('ArrowDown');
          return composer.value === 'the newest one' || ('it holds ' + composer.value);
        });

        // --- the thread is not drawn again for the marker -------------------

        await add('stepping does not rebuild the thread', () => {
          // Drawing the thread again detaches every image in it, which
          // restarts an animated GIF, and it throws away where the reader
          // was. A rebuilt thread replaces the nodes, so the very same node
          // object has to still be in the document after the step.
          const before = document.querySelector('[data-message-id="newest"]');
          press('ArrowUp');
          press('ArrowUp');
          const after = document.querySelector('[data-message-id="newest"]');
          const kept = before && after && before === after && after.isConnected;
          CE.cancelEdit();
          return kept || 'the thread was drawn again';
        });

        await add('the marker moves to the message being edited', () => {
          press('ArrowUp');
          const first = document.querySelector('[data-message-id="newest"] .msg-bubble-wrap');
          // The marker is on the bubble now. Whether it is still on it
          // afterwards is a different question, because the node is the same
          // node either way - the thread is not drawn again.
          const firstMarked = Boolean(first && first.classList.contains('is-editing'));
          press('ArrowUp');
          const second = document.querySelector('[data-message-id="middle"] .msg-bubble-wrap');
          const firstAfter = document.querySelector('[data-message-id="newest"] .msg-bubble-wrap');
          const ok = (firstMarked
            && second && second.classList.contains('is-editing')
            && firstAfter && !firstAfter.classList.contains('is-editing'));
          CE.cancelEdit();
          return ok || 'the marker did not move';
        });

        await add('an upsert that changes nothing visible does not rebuild the thread', async () => {
          // The marker has moved, so the thread on screen says what the state
          // says. The signature has to say so too, or the next event that
          // changes nothing visible - a typing indicator, a read receipt -
          // rebuilds the whole thread and restarts the GIFs all over again.
          press('ArrowUp');
          const before = document.querySelector('[data-message-id="newest"]');
          const stored = S.state.messages.get('c-edit') || [];
          const message = stored.find((m) => m.id === 'newest');
          S.upsertMessage('c-edit', { ...message });
          // There is nothing here to wait for: the case is that the thread
          // is not drawn again, and only a wait can catch a rebuild that
          // arrives late.
          await settle(200);
          const after = document.querySelector('[data-message-id="newest"]');
          const kept = before && after && before === after;
          CE.cancelEdit();
          return kept || 'the thread was drawn again';
        });

        await add('CONTROL: the up arrow does nothing when the composer has text', () => {
          CE.cancelEdit();
          composer.value = 'a message being written';
          press('ArrowUp');
          const opened = CE.isEditing();
          composer.value = '';
          CE.cancelEdit();
          return opened === false || 'the arrow took over a draft';
        });

        await add('CONTROL: the up arrow does not step once the text has been changed', () => {
          press('ArrowUp');
          const before = composer.value;
          composer.value = before + ' and changed';
          press('ArrowUp');
          const after = composer.value;
          CE.cancelEdit();
          return after === before + ' and changed' || ('it stepped to ' + after);
        });

        await add('the message being edited stays in the thread while the edit is open', async () => {
          press('ArrowUp');
          // The thread is drawn again while the edit is open - another
          // message changed - and the bubble being edited has to come back
          // with it. It is not taken out of the thread while the edit is
          // open.
          S.upsertMessage(
            'c-edit',
            bubble('oldest', new Date(LIVE - 5000).toISOString(), 'the oldest one, again'),
          );
          await until(() => bubbleText('oldest').includes('the oldest one, again'), 250);
          const after = document.querySelector('[data-message-id="newest"]');
          const kept = after && after.textContent.includes('the newest one');
          CE.cancelEdit();
          return kept || 'the bubble went missing';
        });

        await add('the message being edited is still marked after the thread is drawn again', async () => {
          // The marker is drawn with the bubble, so a thread that is drawn
          // again while the edit is open comes back with the marker on it -
          // and not only on the node that happened to be there before.
          press('ArrowUp');
          S.upsertMessage(
            'c-edit',
            bubble('oldest', new Date(LIVE - 5000).toISOString(), 'the oldest one, once more'),
          );
          await until(() => bubbleText('oldest').includes('the oldest one, once more'), 250);
          const node = document.querySelector('[data-message-id="newest"]');
          const wrap = node && node.querySelector('.msg-bubble-wrap');
          const marked = Boolean(wrap && wrap.classList.contains('is-editing'));
          CE.cancelEdit();
          return marked || 'the bubble being edited lost its marker';
        });

        await add('CONTROL: the composer placeholder goes back to the chat after the edit', () => {
          press('ArrowUp');
          const during = composer.placeholder;
          CE.cancelEdit();
          const after = composer.placeholder;
          return (/edit/i.test(during) && after === 'A conversation')
            || ('it says ' + after);
        });

        await add('CONTROL: a reply cancels an open edit', () => {
          press('ArrowUp');
          const opened = CE.isEditing();
          const stored = S.state.messages.get('c-edit') || [];
          const message = stored.find((m) => m.id === 'newest');
          const items = T.messageMenuItems(null, message);
          const reply = items.find((item) => item.label === 'Reply');
          reply.onSelect();
          const closed = CE.isEditing() === false;
          const bannerHidden = banner.hidden === true;
          const replyShown = document.getElementById('reply-preview').hidden === false;
          return (opened && closed && bannerHidden && replyShown)
            || ('the edit and the reply were both up: ' + closed + '/' + bannerHidden + '/' + replyShown);
        });

        await add('CONTROL: an edit that changes nothing is not sent', async () => {
          press('ArrowUp');
          editCalls.length = 0;
          press('Enter');
          // Nothing is expected to happen here, so there is nothing to wait
          // for: only the wait itself can catch a call that arrives late.
          await settle(150);
          const none = editCalls.length === 0;
          const closed = CE.isEditing() === false;
          CE.cancelEdit();
          return (none && closed)
            || (editCalls.length + ' calls were made, still editing: ' + !closed);
        });

        await add('Enter saves the edit', async () => {
          press('ArrowUp');
          composer.value = 'the newest one, corrected';
          editCalls.length = 0;
          press('Enter');
          await until(() => editCalls.length > 0, 200);
          return editCalls.length === 1 || (editCalls.length + ' calls were made');
        });

        await add('the edit goes to the message being edited', () =>
          (editCalls[0] && editCalls[0].messageID === 'newest' && editCalls[0].chatID === 'c-edit')
          || ('it went to ' + JSON.stringify(editCalls[0])));

        await add('the edit carries the new text', () =>
          (editCalls[0] && editCalls[0].text === 'the newest one, corrected')
          || ('it carried ' + JSON.stringify(editCalls[0] && editCalls[0].text)));

        await add('the bubble shows the new text', async () => {
          await until(() => bubbleText('newest').includes('the newest one, corrected'), 200);
          const node = document.querySelector('[data-message-id="newest"]');
          return (node && node.textContent.includes('the newest one, corrected'))
            || 'the bubble still shows the old text';
        });

        await add('the edit is written to the local store', async () => {
          await until(() => storeCalls.some(
            (c) => c.id === 'newest' && c.text === 'the newest one, corrected',
          ), 200);
          const written = storeCalls.find((c) => c.id === 'newest');
          return (written && written.text === 'the newest one, corrected')
            || ('the store was told ' + JSON.stringify(storeCalls));
        });

        await add('an edited character reference is shown once and stored encoded', async () => {
          // A message is stored the way every other message is stored:
          // encoded. The bubble shows the text decoded, once, so the reader
          // sees what was typed - and the copy on disk keeps the reference
          // rather than losing a level of it for good.
          press('ArrowUp');
          composer.value = 'Tom &amp; Jerry';
          editCalls.length = 0;
          storeCalls.length = 0;
          press('Enter');
          // The whole save has to be done before the case can look at it:
          // Beeper has the text, the store has it encoded, and the bubble
          // shows it decoded.
          await until(() => (
            editCalls.length > 0
            && storeCalls.some((c) => c.id === 'newest' && c.text === 'Tom &amp;amp; Jerry')
            && bubbleText('newest') === 'Tom &amp; Jerry'
          ), 250);
          const sent = editCalls[0] && editCalls[0].text;
          const written = storeCalls.find((c) => c.id === 'newest');
          const node = document.querySelector('[data-message-id="newest"] .bubble-text');
          const shown = node && node.textContent;
          const ok = (sent === 'Tom &amp; Jerry'
            && written && written.text === 'Tom &amp;amp; Jerry'
            && shown === 'Tom &amp; Jerry');
          return ok || ('Beeper was told ' + JSON.stringify(sent)
            + ', the store was told ' + JSON.stringify(written && written.text)
            + ', the bubble shows ' + JSON.stringify(shown));
        });

        await add('CONTROL: the banner is hidden once the edit is saved', () =>
          banner.hidden === true || 'the banner stayed open');

        await add('CONTROL: Escape cancels the edit', () => {
          press('ArrowUp');
          const opened = CE.isEditing();
          press('Escape');
          return (opened === true && CE.isEditing() === false) || 'the edit survived';
        });

        await add('CONTROL: a cancelled edit makes no call', async () => {
          editCalls.length = 0;
          press('ArrowUp');
          press('Escape');
          // Nothing is expected to happen here, so there is nothing to wait
          // for: only the wait itself can catch a call that arrives late.
          await settle(150);
          return editCalls.length === 0 || (editCalls.length + ' calls were made');
        });

        await add('CONTROL: a cancelled edit empties the composer', () => {
          press('ArrowUp');
          press('Escape');
          return composer.value === '' || ('it holds ' + composer.value);
        });

        await add('CONTROL: an empty edit is not sent', async () => {
          press('ArrowUp');
          composer.value = '   ';
          editCalls.length = 0;
          press('Enter');
          // Nothing is expected to happen here, so there is nothing to wait
          // for: only the wait itself can catch a call that arrives late.
          await settle(150);
          const none = editCalls.length === 0;
          CE.cancelEdit();
          return none || (editCalls.length + ' calls were made');
        });

        await add('CONTROL: a read-only chat does not open an edit', () => {
          const chat = S.state.chats.get('c-edit');
          const was = chat.isReadOnly;
          chat.isReadOnly = true;
          press('ArrowUp');
          const opened = CE.isEditing();
          chat.isReadOnly = was;
          CE.cancelEdit();
          return opened === false || 'the edit opened in a read-only chat';
        });

        await add('the session says which message is being edited', () => {
          press('ArrowUp');
          const session = CE.editSession();
          const ok = (session.messageID === 'newest' && session.total === 3 && session.index === 2);
          CE.cancelEdit();
          return ok || ('it says ' + JSON.stringify(session));
        });

        await add('CONTROL: opening another conversation cancels the edit', async () => {
          press('ArrowUp');
          const opened = CE.isEditing();
          S.state.chats.set('c-other', {
            id: 'c-other', title: 'Another conversation', type: 'single',
            participants: { items: [{ isSelf: true }, { isSelf: false }] },
          });
          await T.openChat('c-other');
          await until(() => !CE.isEditing() && S.state.messages.has('c-other'), 200);
          return (opened === true && CE.isEditing() === false) || 'the edit survived the switch';
        });

        // --- one edit mode -------------------------------------------------

        // The conversation is opened again first, so the menu is asked about
        // the chat that advertises editing rather than the one the switch
        // left behind.
        await T.openChat('c-edit');
        await chatOpen('c-edit', 200);

        await add('the menu offers Edit on an editable message', () => {
          const message = S.state.messages.get('c-edit').find((m) => m.id === 'newest');
          const items = T.messageMenuItems(document.body, message);
          return items.some((i) => i.label === 'Edit') || 'there is no Edit item';
        });

        await add('CONTROL: the menu does not offer Edit on a message that cannot be edited', () => {
          const message = S.state.messages.get('c-edit').find((m) => m.id === 'pictures');
          const items = T.messageMenuItems(document.body, message);
          return items.some((i) => i.label === 'Edit') === false || 'Edit was offered';
        });

        await add('CONTROL: the menu still offers Delete for everyone on a message that cannot be edited', () => {
          const message = S.state.messages.get('c-edit').find((m) => m.id === 'pictures');
          const items = T.messageMenuItems(document.body, message);
          return items.some((i) => i.label === 'Delete for everyone')
            || 'the delete item was taken away';
        });

        await add('CONTROL: the menu Edit opens the composer session', () => {
          const message = S.state.messages.get('c-edit').find((m) => m.id === 'newest');
          const items = T.messageMenuItems(document.body, message);
          const edit = items.find((i) => i.label === 'Edit');
          if (!edit) return 'there is no Edit item';
          edit.onSelect();
          const opened = CE.isEditing();
          CE.cancelEdit();
          return opened === true || 'the session did not open';
        });

        await add('CONTROL: there is no editor in the bubble any more', async () => {
          press('ArrowUp');
          // The thread is drawn again while the edit is open, which is when
          // the old bubble editor would have put its textarea on screen.
          S.upsertMessage(
            'c-edit',
            bubble('newest', new Date(LIVE - 1000).toISOString(), 'the newest one, corrected'),
          );
          await until(() => bubbleText('newest').includes('the newest one, corrected'), 250);
          const textareas = document.querySelectorAll('#message-list textarea').length;
          CE.cancelEdit();
          return textareas === 0 || (textareas + ' textareas are in the thread');
        });

        await add('the up arrow steps over a message that never reached Beeper', () => {
          // The optimistic bubble the app puts on screen before the send
          // round trip comes back, and the bubble a send that failed leaves
          // behind. It is one of our own messages and it is the newest thing
          // in the chat, so without a rule of its own the arrow would land
          // on it and Enter would ask Beeper to edit an id it has never
          // heard of.
          S.upsertMessage('c-edit', {
            id: '~txn:local:1700000000000:1',
            chatID: 'c-edit',
            accountID: 'a1',
            senderID: 'a1',
            senderName: 'Me',
            text: 'never sent',
            timestamp: new Date(LIVE + 1000).toISOString(),
            isSender: true,
            sendStatus: 'failed',
            type: 'TEXT',
            attachments: [],
          });
          press('ArrowUp');
          const session = CE.editSession();
          const opened = session.messageID;
          CE.cancelEdit();
          return opened === 'newest' || ('it opened on ' + opened);
        });

        // --- the arrow explains itself -------------------------------------

        // The measured case: Corinne's Signal chat, where every message of
        // yours is older than the twenty-four hours Signal allows. The up
        // arrow used to do nothing at all there, and a key that does nothing
        // is indistinguishable from a broken one.
        S.state.chats.set('c-stale', {
          id: 'c-stale',
          title: 'An old conversation',
          type: 'single',
          participants: { items: [{ isSelf: true }, { isSelf: false }] },
          capabilities: { edit: 2, editMaxCount: 10, editMaxAge: 86400 },
        });

        const toastRoot = document.getElementById('toast-root');
        const clearToasts = () => { if (toastRoot) toastRoot.innerHTML = ''; };

        await add('the up arrow does not open an edit when nothing can be edited', async () => {
          await T.openChat('c-stale');
          await chatOpen('c-stale', 250);
          composer.value = '';
          CE.cancelEdit();
          clearToasts();
          press('ArrowUp');
          const opened = CE.isEditing();
          CE.cancelEdit();
          return opened === false || 'the arrow opened an edit on an old message';
        });

        await add('the up arrow says why it cannot edit anything', async () => {
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const said = toastRoot ? toastRoot.textContent : '';
          // The window is the chat's own: Signal allows twenty-four hours.
          const ok = /can only be edited for 24 hours/.test(said) && /3d ago/.test(said);
          CE.cancelEdit();
          return ok || ('the toast said: ' + said);
        });

        await add('the message it could not edit is marked in the thread', async () => {
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const node = document.querySelector('[data-message-id="stale-new"]');
          const wrap = node && node.querySelector('.msg-bubble-wrap');
          const marked = Boolean(wrap && wrap.classList.contains('is-not-editable'));
          // It is pointed at, not edited: the two marks must not be confused.
          const notEditing = Boolean(wrap && !wrap.classList.contains('is-editing'));
          CE.cancelEdit();
          return (marked && notEditing)
            || ('the message is marked: ' + marked + ', it is marked as being edited: ' + !notEditing);
        });

        await add('the mark is on the newest message that failed, not on the oldest one', async () => {
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const newer = document.querySelector('[data-message-id="stale-new"] .msg-bubble-wrap');
          const older = document.querySelector('[data-message-id="stale-old"] .msg-bubble-wrap');
          const ok = Boolean(newer && newer.classList.contains('is-not-editable'))
            && Boolean(older && !older.classList.contains('is-not-editable'));
          CE.cancelEdit();
          return ok || 'the mark was on the wrong message';
        });

        await add('the thread is scrolled to the message it could not edit', async () => {
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          // The window is hidden, so the browser never paints and the frame
          // the scroll waits for never arrives on its own. The frames are
          // held back here and run by hand, so the call can be seen at all.
          //
          // What this cannot show is where the message ends up on screen:
          // there is no layout in a hidden window, so a position would be a
          // measurement of nothing. What it shows is that the thread asked
          // to bring that message into view.
          const frames = [];
          const originalRaf = window.requestAnimationFrame;
          window.requestAnimationFrame = (fn) => { frames.push(fn); return frames.length; };
          const scrolled = [];
          const original = Element.prototype.scrollIntoView;
          Element.prototype.scrollIntoView = function () { scrolled.push(this); };
          press('ArrowUp');
          for (let i = 0; i < frames.length; i += 1) {
            try { frames[i](Date.now()); } catch (e) { /* a frame that cannot run */ }
          }
          Element.prototype.scrollIntoView = original;
          window.requestAnimationFrame = originalRaf;
          CE.cancelEdit();
          return scrolled.some((node) => node && node.dataset && node.dataset.messageId === 'stale-new')
            || ('the thread scrolled to ' + scrolled.map((n) => n && n.dataset && n.dataset.messageId).join(','));
        });

        await add('CONTROL: a message that can be edited opens without an explanation', async () => {
          await T.openChat('c-edit');
          await chatOpen('c-edit', 250);
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const opened = CE.isEditing();
          const said = toastRoot ? toastRoot.textContent : '';
          CE.cancelEdit();
          return (opened === true && !/can only be edited/.test(said))
            || ('the edit opened: ' + opened + ', the toast said: ' + said);
        });

        await add('CONTROL: the mark goes when the chat is opened again', async () => {
          await T.openChat('c-stale');
          await chatOpen('c-stale', 250);
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          await T.openChat('c-edit');
          await chatOpen('c-edit', 250);
          const node = document.querySelector('[data-message-id="stale-new"]');
          const wrap = node && node.querySelector('.msg-bubble-wrap');
          const stillMarked = Boolean(wrap && wrap.classList.contains('is-not-editable'));
          return stillMarked === false || 'the mark survived the chat switch';
        });

        await add('the state says which message could not be edited', async () => {
          await T.openChat('c-stale');
          await chatOpen('c-stale', 250);
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const said = S.state.notEditable;
          CE.cancelEdit();
          return said === 'stale-new' || ('the state says ' + JSON.stringify(said));
        });

        await add('the mark survives the thread being drawn again', async () => {
          await T.openChat('c-stale');
          await chatOpen('c-stale', 250);
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          // The thread is drawn again because the message changed. The mark
          // is part of what is drawn, so it has to come back with it.
          S.upsertMessage('c-stale', bubble(
            'stale-new',
            new Date(LIVE - 94 * 3600 * 1000).toISOString(),
            'four days ago, a little newer, and said again',
            { chatID: 'c-stale' },
          ));
          await until(() => bubbleText('stale-new').includes('and said again'), 250);
          const node = document.querySelector('[data-message-id="stale-new"]');
          const wrap = node && node.querySelector('.msg-bubble-wrap');
          const marked = Boolean(wrap && wrap.classList.contains('is-not-editable'));
          CE.cancelEdit();
          return marked || 'the mark was lost when the thread was drawn again';
        });

        // A chat that cannot edit at all - Google Voice, for one - has no
        // message to point at, so the explanation is about the chat.
        await add('a chat that cannot edit at all says so', async () => {
          S.state.chats.set('c-voice', {
            id: 'c-voice',
            title: 'A voice chat',
            type: 'single',
            participants: { items: [{ isSelf: true }, { isSelf: false }] },
            capabilities: { attachments: {} },
          });
          await T.openChat('c-voice');
          await chatOpen('c-voice', 250);
          clearToasts();
          composer.value = '';
          CE.cancelEdit();
          press('ArrowUp');
          const opened = CE.isEditing();
          const said = toastRoot ? toastRoot.textContent : '';
          CE.cancelEdit();
          return (opened === false && /does not support editing/.test(said))
            || ('the edit opened: ' + opened + ', the toast said: ' + said);
        });
      }
    })()
  `;

  await app.whenReady();
  harnessGuard(app, { label: 'check:composeredit' });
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

  // The wiring across the processes is checked against the source: the edit
  // has to reach Beeper, and a break in any of the three lists leaves the
  // button doing nothing at all, with nothing on screen to say so.
  //
  // The channel name is a string on both sides of the bridge, and a typo on
  // one side only leaves both source checks green while the feature does
  // nothing. So the two names are read out of the source and compared.
  const preloadSrc = fs.readFileSync(path.join(ROOT, 'src', 'preload', 'preload.js'), 'utf8');
  const ipcSrc = fs.readFileSync(path.join(ROOT, 'src', 'main', 'ipc.js'), 'utf8');
  const apiSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'api.js'), 'utf8');
  const mainSrc = fs.readFileSync(path.join(ROOT, 'src', 'renderer', 'js', 'main.js'), 'utf8');

  const preloadChannel = (preloadSrc.match(/edit: \(chatID, messageID, text\) => invoke\('([^']+)'/) || [])[1];
  const ipcChannel = (ipcSrc.match(/ipcMain\.handle\('([^']+)', handle\(\(chatID, messageID, text\)/) || [])[1];

  const sourceCases = [
    ['the renderer can ask for an edit',
      /edit: \(chatID, messageID, text\) => window\.beeper\.messages\.edit\(/.test(apiSrc)],
    ['the preload can send one',
      /edit: \(chatID, messageID, text\) => invoke\('messages:edit'/.test(preloadSrc)],
    ['the main process has a handler for it',
      /ipcMain\.handle\('messages:edit'/.test(ipcSrc)],
    ['and the two sides are talking about the same channel',
      Boolean(preloadChannel) && preloadChannel === ipcChannel,
      `the preload listens on "${preloadChannel}", the main process handles "${ipcChannel}"`],
    // The global Escape handler runs in the capture phase, so it sees the key
    // before the composer's own handler does. Without this guard one Escape
    // would cancel the edit and close the conversation behind it, and
    // nothing in the harness could catch it, because the harness does not
    // load main.js.
    ['the global Escape handler leaves an edit alone',
      /if \(state\.editing\) return;/.test(mainSrc)],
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
