/** App bootstrap and cross-module wiring. */

import { $, el } from './util.js';
import { api, call, callOk, FAILED, onApiError } from './api.js';
import { state, bus, upsertChat, chatList, loadPins, loadArchived, loadHiddenMessages, loadDeletedMessages, CHAT_PAGE, noteChatPage } from './state.js';
import { toast, closePopover, initTooltips, openPopover } from './ui.js';
import {
  initSidebar, renderChats, renderAccountBadges, setLiveStatus, focusSearch, avatarNode,
  setView, currentView, renderViewChrome, VIEWS,
  startChatFilter, clearChatFilter, hasChatFilter, hasSearch, cancelSearch,
} from './sidebar.js';
import { initThread, openChat, refreshActiveChat, applyMessageEvent, closeThread, markReadOnReturn } from './thread.js';
import { initJobs } from './jobs.js';
import { openNewChat, openSettings, showToolsCatalog, applyTheme } from './modals.js';
import { initLayout } from './layout.js';
import { isFilterableKey } from './chat-filter.js';
import { checkForUpdatesOnLaunch, reportInstallOutcome } from './updates.js';
import { newestPreviewEntry, mergeChatSummary } from './chat-preview.js';
import { markAllTargets, inBatches } from './mark-all-read.js';
import { newChats, refreshOutcome } from './chat-list-refresh.js';
import { focusComposerOnWindowFocus, wireNotificationClicks } from './notification-click.js';
import { runFind } from './find-shortcut.js';
import { isThreadSearchOpen, closeThreadSearch } from './thread-search.js';

let bootstrapped = false;

// ---------------------------------------------------------------------------
// Connect screen
// ---------------------------------------------------------------------------

function setConnectState(stateName, label) {
  const pill = $('#connect-status');
  pill.dataset.state = stateName;
  pill.querySelector('.label').textContent = label;
}

function showConnectScreen() {
  $('#connect-screen').hidden = false;
  $('#app').hidden = true;
  refreshConnectionStatus();
}

function showApp() {
  $('#connect-screen').hidden = true;
  $('#app').hidden = false;
  $('#version-label').textContent = `v${state.appVersion || '1.0.0'}`;
}

async function refreshConnectionStatus() {
  const res = await call(() => api.refreshDiscovery(), { context: 'discovery' });
  if (!res) {
    setConnectState('bad', 'Could not reach Beeper Desktop');
    return;
  }
  if (res.reachable) {
    const version = res.info?.app?.version;
    const mcp = res.info?.server?.mcp_enabled ? ' · MCP on' : '';
    setConnectState('ok', `Beeper ${version} detected${mcp}`);
    $('#btn-connect').disabled = false;
  } else {
    setConnectState('bad', res.error || 'Beeper Desktop is not reachable');
    $('#btn-connect').disabled = false;
  }
}

function wireConnectScreen() {
  $('#btn-connect').addEventListener('click', async () => {
    const btn = $('#btn-connect');
    const original = btn.textContent;
    btn.disabled = true;
    btn.textContent = 'Waiting for approval in Beeper…';
    setConnectState('busy', 'Approve this app inside Beeper Desktop');

    const res = await call(() => api.connect(), { context: 'connect' });

    btn.disabled = false;
    btn.textContent = original;
    setConnectState(res ? 'ok' : 'bad', res ? 'Connected' : 'Connection failed');

    if (res) {
      await enterApp();
    } else {
      showError('Could not complete the connection. Check that Beeper is running and try again.');
    }
  });

  $('#btn-manual-toggle').addEventListener('click', () => {
    const box = $('#manual-token-box');
    box.hidden = !box.hidden;
    if (!box.hidden) $('#manual-token').focus();
  });

  $('#btn-manual').addEventListener('click', async () => {
    const token = $('#manual-token').value.trim();
    if (!token) {
      showError('Paste a token first.');
      return;
    }
    const btn = $('#btn-manual');
    btn.disabled = true;
    btn.textContent = 'Verifying…';
    const res = await call(() => api.manualConnect(token), { context: 'manual connect' });
    btn.disabled = false;
    btn.textContent = 'Use this token';

    if (res) {
      $('#manual-token').value = '';
      await enterApp();
    } else {
      showError('Beeper rejected that token.');
    }
  });
}

function showError(message) {
  const box = $('#connect-error');
  box.textContent = message;
  box.hidden = false;
}

// ---------------------------------------------------------------------------
// Entering the app
// ---------------------------------------------------------------------------

async function enterApp() {
  showApp();

  const accounts = (await call(() => api.accounts(), { context: 'accounts', fallback: [] })) || [];
  state.accounts = accounts;
  renderAccountBadges();

  await loadChats();

  // Deliberately no chat is opened here.
  //
  // This used to open the first unread chat, or the most recent one if there
  // was nothing unread. That put a conversation on screen every time the app
  // started - including a scrollback the user had not chosen and did not need
  // to see, and a walk of its history started on their behalf before they had
  // touched anything.
  //
  // Starting on "Select a chat" is the honest resting state: nothing is open
  // because the user has not opened anything. An incoming message still marks
  // its chat unread in the list, so nothing is missed by not being pre-selected.
}

/**
 * How many chats one page of the list holds.
 *
 * The list is read a page at a time, and the sidebar shows everything the
 * app has. A hundred is a page Beeper answers quickly.
 */
async function loadChats() {
  const res = await call(() => api.chats.list({ limit: CHAT_PAGE }), { context: 'chats', fallback: null });
  if (!res) {
    renderChats();
    return;
  }
  for (const chat of res.items || []) upsertChat(chat);
  // Where the list paging got to, so the share picker can ask for the chats
  // after this one when the user scrolls to the end of its list.
  noteChatPage(res.oldestCursor, res.hasMore);

  // Pull a second page so the sidebar has real history depth.
  if (res.hasMore && res.oldestCursor) {
    call(() => api.chats.list({ limit: CHAT_PAGE, cursor: res.oldestCursor, direction: 'before' }), {
      context: 'chats page 2',
    }).then((page2) => {
      if (!page2) return;
      for (const chat of page2.items || []) upsertChat(chat);
      noteChatPage(page2.oldestCursor, page2.hasMore);
      renderChats();
      subscribeVisibleChats();
    });
  }

  renderChats();
  subscribeVisibleChats();
}

/**
 * The live socket only streams chats we explicitly subscribe to, and there is
 * a server-side cost to large subscription sets. We therefore track the most
 * recent chats plus whatever is currently open - the open chat is never
 * guaranteed to be recent, so it must be added on every switch.
 */
function subscribeVisibleChats() {
  const ids = chatList().slice(0, 50).map((c) => c.id);
  if (state.activeChatID && !ids.includes(state.activeChatID)) ids.unshift(state.activeChatID);
  call(() => api.events.subscribe(ids), { context: 'subscribe' });
}

// ---------------------------------------------------------------------------
// Live events
// ---------------------------------------------------------------------------

function wireEvents() {
  window.beeper.on.eventsStatus(({ status }) => {
    setLiveStatus(status);
    state.liveStatus = status;
  });

  window.beeper.on.eventsReady(() => {
    setLiveStatus('ready');
    // A reconnect may have missed messages, so the open chat is read again -
    // in place. It is not opened: opening means "show me its newest message",
    // and a socket coming back up is not the user asking for that. Re-opening
    // here threw a reader back to the bottom of the conversation every time
    // the socket reconnected, and took the caret with it.
    if (state.activeChatID) refreshActiveChat();
    loadChats();
  });

  window.beeper.on.eventsFrame((frame) => {
    switch (frame?.type) {
      case 'message.upserted': {
        applyMessageEvent(frame);
        refreshChatSummary(frame.chatID, newestPreviewEntry(frame));
        break;
      }
      case 'message.deleted': {
        bus.emit('messages:changed', { chatID: frame.chatID });
        break;
      }
      case 'chat.upserted':
      case 'chat.deleted': {
        refreshChatSummary(frame.chatID);
        break;
      }
      default:
        break;
    }
  });
}

/**
 * Re-read one chat after something changed in it.
 *
 * The preview is the newest message from the frame that triggered this, and it
 * is not optional in practice. See chat-preview.js for the measurement behind
 * why getChat cannot be trusted to bring one.
 */
async function refreshChatSummary(chatID, previewEntry) {
  if (!chatID) return;
  const fresh = await call(() => api.chats.get(chatID), { context: 'chat refresh', fallback: null });
  if (!fresh) return;
  const merged = mergeChatSummary(state.chats.get(chatID), fresh, previewEntry, chatID);
  upsertChat(merged);
  if (state.activeChatID === chatID) {
    bus.emit('chat:updated', fresh);
  }
  renderChats();
  subscribeVisibleChats();
}

// How long the inbox may sit on stale summaries before focusing the window
// goes and fetches the list again.
const INBOX_REFRESH_AGE = 60_000;
let lastInboxRefresh = 0;

/**
 * Re-read the chat list when the window comes back to the front.
 *
 * A contact's name is only refreshed when something happens in that chat, so a
 * rename that landed while the window was in the background - or in another
 * app entirely - left the inbox showing the old name until an unrelated event
 * happened to touch that row. One list call covers the whole visible inbox,
 * which is cheap enough to do whenever the user comes back.
 */
function refreshInboxOnFocus() {
  if (Date.now() - lastInboxRefresh < INBOX_REFRESH_AGE) return;
  lastInboxRefresh = Date.now();

  call(() => api.chats.list({ limit: CHAT_PAGE }), { context: 'inbox refresh', fallback: null }).then((res) => {
    if (!res || state.searchQuery) return;
    for (const chat of res.items || []) upsertChat(chat);
    renderChats();
  });
}

/**
 * Whether a manual refresh is already running.
 *
 * The button is not disabled while it runs - the arrow spinning is the
 * signal, the same way the thread's own refresh button works - so a second
 * click can land while the first call is still in flight. Two calls would
 * race each other's answer about which chats are new.
 */
let chatListRefreshing = false;

/**
 * Re-read the chat list and say what turned up.
 *
 * The app already re-reads the list when the window comes back to the front,
 * but that is a background nicety: at most once a minute, silently, and only
 * when the window regains focus. A chat that arrived while the app was
 * sitting in the background with the window already focused is not noticed
 * at all. This is the version the user asks for, so it ignores the focus
 * timer and always says what it found - silence after a deliberate click is
 * indistinguishable from a button that does nothing.
 *
 * Only the first page is read. A new chat arrives at the top of the list, so
 * it is in the first page by definition, and the deeper history already in
 * the state is not what the user is asking about.
 */
async function refreshChatList() {
  if (chatListRefreshing) return;
  chatListRefreshing = true;

  const button = $('#btn-refresh-chats');
  setChatListRefreshBusy(button, true);

  // The ids that were on screen before the call. A chat in the response that
  // is not among them did not exist when the list was last read.
  const known = new Set(state.chats.keys());
  const hadChats = known.size > 0;

  try {
    const res = await call(() => api.chats.list({ limit: CHAT_PAGE }), {
      context: 'chat list refresh',
      fallback: null,
      throwOnError: true,
    });

    const items = res?.items || [];
    const fresh = newChats(known, items);
    for (const chat of items) upsertChat(chat);

    renderChats();
    // A chat that just arrived has to be subscribed to, or its messages
    // never arrive over the live socket.
    subscribeVisibleChats();

    const outcome = refreshOutcome(fresh, hadChats, items.length);
    toast(outcome.message, outcome.kind, outcome.kind === 'success' ? 2600 : 1800);
  } catch (err) {
    toast(err?.message || 'Could not refresh the chat list', 'error', 4000);
  } finally {
    chatListRefreshing = false;
    setChatListRefreshBusy(button, false);
  }
}

/**
 * The refresh button's busy state.
 *
 * The arrow spins while the call is in flight and the tooltip says so, which
 * is the same pair of signals the thread's own refresh button uses. The
 * button is not disabled: a disabled button loses focus, and the tooltip
 * would stop appearing over it at exactly the moment it matters.
 */
function setChatListRefreshBusy(button, busy) {
  const btn = button || $('#btn-refresh-chats');
  if (!btn) return;
  btn.classList.toggle('is-busy', busy);
  btn.setAttribute('aria-busy', busy ? 'true' : 'false');
  btn.dataset.tip = busy ? 'Checking for new chats' : 'Check for new chats';
}

// ---------------------------------------------------------------------------
// Keyboard & menus
// ---------------------------------------------------------------------------

/**
 * How many chats are marked read at a time.
 *
 * One user action becomes one write per unread chat, and one account here had
 * 89 of those. Firing them all at the local bridge at once only moves the queue
 * somewhere less visible, so they go a few at a time.
 */
const MARK_ALL_BATCH = 4;

/**
 * Mark every chat with unread messages as read.
 *
 * `POST /v1/chats/{chatID}/read` takes an optional message ID, and omitting it
 * marks the whole chat. That is the only correct call here: the app has not
 * necessarily loaded the last message of a chat it has never opened, so there
 * would be no ID to mark through, and a read receipt is a position in the
 * conversation rather than a flag on it.
 */
async function markAllChatsRead() {
  const targets = markAllTargets(chatList());
  if (!targets.length) return;

  // Optimistic, so the inbox settles on the click rather than on the last of
  // however many round trips this turns into.
  for (const chat of targets) {
    state.chats.set(chat.id, { ...state.chats.get(chat.id), unreadCount: 0 });
  }
  renderChats();

  const results = await inBatches(targets, MARK_ALL_BATCH, (chat) => callOk(
    () => api.chats.markRead(chat.id),
    // Every individual call is silent; the outcome is reported once below.
    // Eighty toasts is not a report.
    { context: 'mark all read', silent: true },
  ));

  const failed = results.filter((result) => result === FAILED).length;
  const marked = results.length - failed;
  if (!failed) {
    toast(`Marked ${marked} chat${marked === 1 ? '' : 's'} as read`, 'success', 1800);
    return;
  }

  toast(
    marked
      ? `Marked ${marked} read, ${failed} failed`
      : `Could not mark ${failed} chat${failed === 1 ? '' : 's'} read`,
    'error',
    5000,
  );
  // A chat whose write failed still claims to be read on screen, which is a lie
  // the user would have to notice themselves. Put the truth back.
  lastInboxRefresh = 0;
  refreshInboxOnFocus();
}

function closeActiveChat() {
  if (!state.activeChatID) return;
  closeThread();
  renderChats();
}

function wireKeyboard() {
  // Escape runs in the capture phase on purpose. ui.js closes modals, popovers
  // and the image viewer on their own bubble-phase handlers, so by the time a
  // bubble listener looked, the modal was already gone and a single Escape
  // would close the modal *and* the chat behind it. Reading the state up front
  // keeps one Escape to one thing.
  document.addEventListener(
    'keydown',
    (event) => {
      if (event.key !== 'Escape') return;
      if (!$('#modal-root').hidden) return;
      if (state.editing) return;
      // Escape in the search box cancels the search; it must not close the
      // chat. The box's own handler does the cancelling.
      if (event.target?.id === 'search-input') return;
      // Escape in the conversation's own search closes that row and nothing
      // else. This handler runs in the capture phase, so it sees the key
      // before the search row's own handler does: without this guard, one
      // Escape would close the row and the conversation behind it.
      if (event.target?.id === 'thread-search-input') return;
      // The quick filter's own box clears it, the same way.
      if (event.target?.id === 'chat-filter-input') return;
      // A search is undone before anything else, wherever the cursor is. The
      // two boxes are left to their own handlers above; this covers the cursor
      // being anywhere else, where Escape used to close the chat instead of
      // taking the search back.
      if (isThreadSearchOpen()) {
        event.preventDefault();
        closeThreadSearch();
        return;
      }
      if (hasSearch()) {
        event.preventDefault();
        cancelSearch();
        return;
      }
      // A filter is undone before anything else. Escape means "take this
      // back", and the filter is the last thing the user asked for.
      if (hasChatFilter()) {
        event.preventDefault();
        clearChatFilter();
        return;
      }
      if (!state.activeChatID) return;

      event.preventDefault();
      closeActiveChat();
    },
    true,
  );

  document.addEventListener('keydown', (event) => {
    closePopover();

    const inField = /^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName);

    if (event.key === 'Escape' && inField && event.target.id === 'search-input') {
      event.target.value = '';
      state.searchQuery = '';
      event.target.dispatchEvent(new Event('input'));
      return;
    }

    // Ctrl-F searches what is on screen: the open conversation, or the list
    // when no conversation is open. The menu accelerator can answer the same
    // key, and running the rule twice changes nothing.
    if ((event.metaKey || event.ctrlKey) && event.key === 'f') {
      event.preventDefault();
      runFind();
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key === 'k') {
      event.preventDefault();
      focusSearch();
    }
  });

  // Typing with no chat open narrows the chat list.
  //
  // The keystroke is taken by the filter rather than by a search: the list on
  // screen is what the user is looking at, and the list on screen is what
  // gets narrower. The search behind the magnifier is a different thing - it
  // asks Beeper about chats and messages this window has never seen - and it
  // keeps its own box.
  //
  // With a chat open the composer has the keyboard, so this is the resting
  // state: nothing is open, and the only thing the keys can sensibly do is
  // narrow the list.
  document.addEventListener('keydown', (event) => {
    if (!isFilterableKey(event)) return;
    if (state.activeChatID) return;
    if (state.searchQuery) return; // the search owns the pane
    if ($('#app').hidden) return; // the connect screen is up
    if (!$('#modal-root').hidden) return;
    startChatFilter(event.key);
    event.preventDefault();
  });

  window.beeper.on.menuNewChat(() => openNewChat());
  window.beeper.on.menuFocusSearch(() => focusSearch());
  window.beeper.on.menuFind(() => runFind());

  // A click on a desktop notification opens that conversation and puts the
  // cursor in its composer. A toast is a request to reply, not merely to
  // bring the window up.
  wireNotificationClicks();

  bus.on('chat:open', (chatID, opts) => openChat(chatID, opts));
  bus.on('chat:activated', () => subscribeVisibleChats());
  bus.on('chat:close', () => closeActiveChat());
  window.addEventListener('open-settings', () => openSettings());
}

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------

async function boot() {
  if (bootstrapped) return;
  bootstrapped = true;

  onApiError(({ context, message }) => {
    toast(message || `Error during ${context}`, 'error', 4200);
  });

  wireConnectScreen();
  initTooltips();
  initSidebar({
    onSelectChat: (chatID, opts) => {
      // A search result carries the time its message was sent, which is what
      // the thread pages back to when the hit is further back than the page
      // the chat opens with.
      if (opts?.focusMessageID) {
        openChat(chatID, {
          focusMessageID: opts.focusMessageID,
          focusMessageTs: opts.focusMessageTs,
        });
      } else {
        openChat(chatID);
      }
    },
    onSelectView: () => closeThread(),
  });
  initThread();
  // Before the first paint of the chat list, so the panel is never briefly
  // blank while the queue is already working.
  initJobs();
  wireEvents();
  wireKeyboard();

  // Both, not just focus: switching away from the window often does not fire
  // it, and coming back does not always. Together they cover the ways a
  // desktop window actually comes back to the foreground.
  //
  // Each also marks the open chat read. A message that arrived while the window
  // was in the background was rendered with no focus and deliberately not
  // marked, and nothing re-renders on return, so without this it stayed unread
  // until you happened to switch chats.
  window.addEventListener('focus', () => {
    refreshInboxOnFocus();
    markReadOnReturn();
    // A notification click asked for the cursor, and the window was not the
    // foreground window when the click arrived.
    focusComposerOnWindowFocus();
  });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    refreshInboxOnFocus();
    markReadOnReturn();
    // The same pending cursor as above. Switching away from the window often
    // does not fire the focus event, and coming back does not always, which
    // is why both are wired to everything the app does on its return. The
    // request is one-shot, so whichever arrives first takes it.
    focusComposerOnWindowFocus();
  });

  $('#btn-new-chat').addEventListener('click', () => openNewChat());
  $('#btn-settings').addEventListener('click', () => openSettings());
  $('#btn-mark-all-read').addEventListener('click', () => markAllChatsRead());
  $('#btn-refresh-chats').addEventListener('click', () => refreshChatList());

  // Beeper keeps search hidden until the magnifier is clicked.
  $('#btn-focus-search').addEventListener('click', () => {
    const row = $('#search-row');
    const open = row.classList.toggle('is-open');
    if (open) focusSearch();
    else {
      const input = $('#search-input');
      input.value = '';
      state.searchQuery = '';
      input.dispatchEvent(new Event('input'));
    }
  });

  $('#btn-filters').addEventListener('click', () => {
    const row = $('#filter-row');
    const open = row.classList.toggle('is-open');
    $('#btn-filters').classList.toggle('is-on', open);
    if (!open) return;
    // Cycling a filter only makes sense once the row is visible.
    const order = ['all', 'unread', 'primary', 'archive'];
    const next = order[(order.indexOf(state.filter) + 1) % order.length];
    const chip = document.querySelector(`#filter-row .chip[data-filter="${next}"]`);
    chip?.click();
  });

  // The "Inbox" header control, with its caret. It was a label and a
  // decorative caret for months, so it looked clickable and did nothing;
  // it is now a real menu.
  const viewSwitch = $('#view-switch');
  viewSwitch.addEventListener('click', () => {
    const active = currentView();
    openPopover(
      viewSwitch,
      VIEWS.map((v) => ({
        label: v.label,
        checked: v.id === active,
        onSelect: () => {
          setView(v.id);
          viewSwitch.setAttribute('aria-expanded', 'false');
          viewSwitch.classList.remove('is-on');
        },
      })),
      { width: 180 },
    );
    viewSwitch.setAttribute('aria-expanded', 'true');
    viewSwitch.classList.add('is-on');
  });
  renderViewChrome();

  const info = await call(() => api.bootstrap(), { context: 'startup', fallback: null });
  if (!info) {
    showConnectScreen();
    return;
  }

  state.discovery = info.discovery;
  state.settings = info.settings || {};
  state.appVersion = info.versions?.app;
  applyTheme(state.settings.theme);
  loadPins(state.settings.pinnedChats);
  loadArchived(state.settings.archivedChats);
  loadHiddenMessages(state.settings.hiddenMessages);
  loadDeletedMessages(state.settings.deletedMessages);

  // Restores the remembered conversation-list width; runs after settings load.
  initLayout();

  // Seed connection indicators from the main process; pushes only cover
  // changes that happen after the renderer starts listening.
  if (info.live?.events) {
    setLiveStatus(info.live.events);
    state.liveStatus = info.live.events;
  }
  if (info.live?.mcp) {
    bus.emit('mcp:status', { status: info.live.mcp });
  }

  if (info.authenticated) {
    const status = await call(() => api.authStatus(), { context: 'auth status', fallback: null });
    if (status?.valid) {
      await enterApp();
    } else {
      // A rejected or unreachable token should send the user back to the
      // connect screen with the reason, not into an empty app shell.
      showConnectScreen();
      if (status?.error) showError(`Beeper rejected the stored connection: ${status.error}`);
    }
  } else {
    showConnectScreen();
  }

  // Keep the connect screen honest if Beeper starts later.
  setInterval(() => {
    if (!$('#connect-screen').hidden) refreshConnectionStatus();
  }, 8000);

  // Check for a new release well after startup, so it never competes with the
  // first paint or with Beeper's own discovery call. Deliberately not awaited:
  // the check is slow and network-dependent, and boot has already done its job.
  setTimeout(() => {
    checkForUpdatesOnLaunch().catch(() => {});
  }, 12000);

  // Say so, sooner, if the last update did not take. This does not wait for
  // the check above and does not care whether automatic updates are on: an
  // update that failed is a fact about this machine, not about new releases.
  setTimeout(() => {
    reportInstallOutcome().catch(() => {});
  }, 2500);
}

boot();
