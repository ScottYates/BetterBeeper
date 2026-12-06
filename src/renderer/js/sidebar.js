/** Sidebar: network badges, chat list, filters, and unified search. */

import { $, el, clear, listTime, initials, hueFor, debounce, renderRichText, escapeHtml } from './util.js';
import { decodeEntities } from './entities.js';
import { api, call } from './api.js';
import {
  state,
  bus,
  chatList,
  chatPreviewText,
  chatTitle,
  upsertChat,
  isNoteToSelf,
  noteLabel,
  networkMeta,
  isPinned,
  isArchived,
  localStateVersion,
} from './state.js';
import { toast, openLightbox } from './ui.js';
import { inboxOrder } from './inbox-chats.js';
import { filterChats } from './chat-filter.js';
import { totalUnread, chatIsUnread } from './unread.js';
import { setArchived } from './chat-actions.js';
import { networkIconMarkup, badgeBackground } from './network-icons.js';
import { nextIndex } from './search-nav.js';

let onSelectChat = () => {};
let onSelectView = () => {};
let searchToken = 0;
let searchMode = 'chats'; // 'chats' | 'messages'
let searchResults = { chats: [], messages: [] };
/**
 * The result rows, in the order they are on screen, and which one the arrows
 * are on.
 *
 * The rows are the search's own, not the chat list's: the search owns the
 * pane while it is running, and the arrows step through what it drew.
 */
let searchRows = [];
let searchIndex = -1;
let searching = false;

export function initSidebar(handlers) {
  onSelectChat = handlers.onSelectChat || onSelectChat;
  onSelectView = handlers.onSelectView || onSelectView;

  $('#filter-row').addEventListener('click', (event) => {
    const chip = event.target.closest('.chip');
    if (!chip) return;
    // A chip is a filter, so it always lands you back in a chat list view.
    state.view = 'chat';
    state.filter = chip.dataset.filter;
    onSelectView('chat');
    renderViewChrome();
    renderChats();
  });

  const input = $('#search-input');
  const run = debounce(() => {
    state.searchQuery = input.value.trim();
    runSearch();
  }, 320);
  input.addEventListener('input', run);
  input.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      cancelSearch();
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      // The text in the box is what the user wants searched. If it is not
      // what the results on screen came from, those results are stale, and
      // the search is what Enter means. The box is debounced, so a user who
      // types and presses Enter straight away would otherwise be stepping
      // through the answers to a question they have already changed.
      const typed = input.value.trim();
      if (typed !== state.searchQuery) {
        state.searchQuery = typed;
        runSearch();
        return;
      }
      // Enter steps through the results, the way the conversation's own
      // search does. With nothing to step through yet it asks for the search
      // instead, so the box still answers straight away.
      if (searchRows.length) stepSearchResults(event.shiftKey ? -1 : 1);
      else runSearch();
    }
  });

  // The arrows. They step through the results the search drew, and they wrap
  // at both ends, so the same rule answers for the conversation's search.
  $('#search-prev')?.addEventListener('click', () => stepSearchResults(-1));
  $('#search-next')?.addEventListener('click', () => stepSearchResults(1));

  $('#search-scope').addEventListener('change', (event) => {
    state.searchScope = event.target.value;
    runSearch();
  });

  // The quick filter. It narrows the list on screen, and it disappears when
  // there is nothing left to filter by, because a box that is not filtering
  // anything is a box that says nothing.
  const filterInput = $('#chat-filter-input');
  filterInput?.addEventListener('input', () => {
    const text = filterInput.value;
    if (!text.trim()) {
      clearChatFilter();
      return;
    }
    state.chatFilter = text.trim();
    renderChats();
  });
  filterInput?.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    clearChatFilter();
  });

  document.addEventListener('click', (event) => {
    const link = event.target.closest('a[data-external]');
    if (link) {
      event.preventDefault();
      api.shell.openExternal(link.dataset.external);
    }
  });

  bus.on('chats:changed', () => {
    if (!state.searchQuery) renderChats();
  });
}

export function focusSearch() {
  // The row is collapsed until the magnifier is used, so focusing the box
  // without opening it puts the cursor somewhere nobody can see. Every caller
  // that focuses the search means "show me the search".
  $('#search-row')?.classList.add('is-open');
  const input = $('#search-input');
  input.focus();
  input.select();
}

/** Is the list's search on screen or running right now? */
export function hasSearch() {
  return Boolean(state.searchQuery) || Boolean($('#search-row')?.classList.contains('is-open'));
}

/**
 * Take the search off: no query, no row, no cursor in the box.
 *
 * The cursor matters as much as the row. A box that keeps the focus after the
 * row has gone swallows every keystroke into something nobody can see.
 */
export function cancelSearch() {
  const input = $('#search-input');
  if (input) {
    input.value = '';
    input.blur();
  }
  state.searchQuery = '';
  $('#search-row')?.classList.remove('is-open');
  runSearch();
}

// ---------------------------------------------------------------------------
// The quick filter
//
// Typing with no chat open narrows the chat list. The filter is over the
// list that is already on screen - the same view, the same order - and it
// is not the search: the search asks Beeper about chats and messages this
// window has never seen and takes the pane over, while this leaves the
// conversation list alone and makes it shorter.
//
// The box appears rather than being there already, because a control
// nobody asked for is a control in the way, and it goes away again when
// there is nothing left to filter by.
// ---------------------------------------------------------------------------

/**
 * Show the filter box exactly while there is a filter.
 *
 * The search takes the pane over when it runs, and the two boxes do not sit
 * together: one filter at a time. The filter itself stays - it comes back
 * with the list when the search is cleared.
 */
function syncChatFilterRow() {
  const row = $('#chat-filter-row');
  if (!row) return;
  row.hidden = !state.chatFilter || Boolean(state.searchQuery);
}

/**
 * Start narrowing the list with what has just been typed.
 *
 * The character that started it goes into the box, so the user can see what
 * they typed and change it: a filter whose text cannot be seen is a filter
 * that cannot be corrected.
 */
export function startChatFilter(text) {
  const row = $('#chat-filter-row');
  const input = $('#chat-filter-input');
  if (!row || !input) return;
  input.value = text;
  state.chatFilter = String(text || '').trim();
  // The box is shown before it is focused: a hidden input cannot take the
  // focus, and the keystrokes would go nowhere.
  syncChatFilterRow();
  input.focus();
  input.setSelectionRange(text.length, text.length);
  renderChats();
}

/**
 * Take the filter back off.
 *
 * The list comes back whole, and the box goes away: it exists exactly
 * while there is a filter, and an empty filter box sitting under the list
 * is a box that says nothing.
 */
export function clearChatFilter() {
  const input = $('#chat-filter-input');
  if (input) {
    input.value = '';
    // The box is about to be hidden, and a hidden input that still holds the
    // focus would swallow the next keystroke into a box nobody can see.
    input.blur();
  }
  state.chatFilter = '';
  syncChatFilterRow();
  renderChats();
}

/** Is the list being narrowed right now? */
export function hasChatFilter() {
  return Boolean(state.chatFilter);
}

/**
 * How many of the chats on screen the filter left, and how many there were.
 *
 * The count is there because a filter that found nothing and a filter that
 * has not run yet look the same from outside, and the difference is worth
 * saying.
 */
function updateChatFilterCount(shown, total) {
  const count = $('#chat-filter-count');
  if (!count) return;
  if (!state.chatFilter) {
    count.textContent = '';
    return;
  }
  count.textContent = shown ? `${shown} of ${total}` : 'No matches';
}

// ---------------------------------------------------------------------------
// The "Inbox" view switcher
// ---------------------------------------------------------------------------

/**
 * The views the header menu offers, in the order Beeper lists them.
 *
 * All three are filters over the same chat list. Beeper also lists a "Voice
 * calls" entry above the chats, but Beeper's Desktop API has no calls endpoint.
 * The v1 spec is chats, messages, contacts, assets, search, bridges, login and
 * setup, and nothing call-related, so there is nothing to put behind it.
 */
export const VIEWS = [
  { id: 'inbox', label: 'Inbox', filter: 'all' },
  { id: 'unread', label: 'Unread', filter: 'unread' },
  { id: 'archive', label: 'Archive', filter: 'archive' },
];

/** The view the header should currently be showing. */
export function currentView() {
  if (state.filter === 'unread') return 'unread';
  if (state.filter === 'archive') return 'archive';
  return 'inbox';
}

/** Keeps the header label, the filter chips and the list in agreement. */
export function renderViewChrome() {
  const active = currentView();
  const label = $('#inbox-label');
  if (label) label.textContent = VIEWS.find((v) => v.id === active)?.label || 'Inbox';
  const match = VIEWS.find((v) => v.id === active);
  for (const chip of document.querySelectorAll('#filter-row .chip')) {
    chip.classList.toggle('is-active', Boolean(match) && chip.dataset.filter === match.filter);
  }
}

/** Switch to a view by id. */
export function setView(id) {
  const view = VIEWS.find((v) => v.id === id) || VIEWS[0];
  state.filter = view.filter;
  state.view = 'chat';
  onSelectView('chat');
  renderViewChrome();
}

// ---------------------------------------------------------------------------
// Chat list
// ---------------------------------------------------------------------------

/**
 * chatID -> { node, signature } for the row currently on screen.
 *
 * The list used to be cleared and rebuilt on every render, and that is visible:
 * `clear(list)` destroys every avatar <img>, and avatarNode then repaints each
 * one from initials only once an assets:resolve round trip comes back. Every
 * avatar in the inbox therefore blinked out and back whenever anything
 * re-rendered the list - a chat event, or the inbox timer - which reads as the
 * icons flashing rather than as a repaint.
 *
 * It also cost one IPC call per chat with a picture, per render, on the
 * renderer's main thread.
 *
 * So rows are kept and only rebuilt when what they draw changes. The signature
 * covers every input to the row, including the local-only state (pins,
 * archives, hidden and deleted messages) that lives outside the chat object and
 * would otherwise leave a deleted message sitting in a preview line.
 */
const rows = new Map();

function rowSignature(chat, kind) {
  return [
    kind,
    localStateVersion(),
    chat.id === state.activeChatID ? 1 : 0,
    isUnread(chat) ? 1 : 0,
    chat.unreadCount || 0,
    chat.title || '',
    chat.imgURL || '',
    chat.network || '',
    chat.lastActivity || '',
    chat.draft?.text || '',
    rowFlags(chat).join(''),
    chatPreviewText(chat),
  ].join('|');
}

/** Move `node` into position `index`, doing nothing if it is already there. */
function place(list, node, index) {
  if (list.children[index] === node) return false;
  list.insertBefore(node, list.children[index] || null);
  return true;
}

/**
 * Put the unread total on the app icon.
 *
 * Only sent when it changes. The chat list is re-rendered on every chat event,
 * and a busy account produces those constantly; telling the main process to
 * repaint the taskbar each time would flash a number nobody asked for.
 */
let badgeCount = null;

function syncBadge() {
  const chats = chatList();
  const total = totalUnread(chats, isArchived);

  // The mark-all-read control is only there when it would do something. A
  // permanently visible button that cannot be pressed into doing anything is
  // worse than no button at all, and "is anything unread" is true exactly when
  // there is something to mark - across every chat, not just the current
  // filter, because the action is not scoped to the filter.
  const markAll = $('#btn-mark-all-read');
  if (markAll) {
    markAll.hidden = !chats.some((chat) => !chat.mergedIntoChatID && Number(chat.unreadCount || 0) > 0);
  }

  if (total === badgeCount) return;
  badgeCount = total;
  call(() => api.setBadge(total), { context: 'app badge', fallback: null });
}

export function renderChats() {
  const list = $('#chat-list');
  syncBadge();
  // The filter box belongs to the list, so it goes with it: while the search
  // owns the pane, the filter is not on screen to be looked at.
  syncChatFilterRow();
  if (state.searchQuery) return; // search view owns the pane

  const all = chatList().filter((chat) => {
    if (chat.mergedIntoChatID) return false; // hidden inside a merged chat
    switch (state.filter) {
      case 'unread':
        return (chat.unreadCount || 0) > 0;
      case 'archive':
        return isArchived(chat);
      case 'primary':
        return !isArchived(chat) && !chat.isLowPriority;
      default:
        return !isArchived(chat);
    }
  });

  // The quick filter narrows the list that is on screen, not the whole
  // account: it is a way of finding one of the chats you can already see.
  // The order is untouched, so the pinned chats stay at the top.
  const shown = filterChats(all, state.chatFilter);
  updateChatFilterCount(shown.length, all.length);

  if (!shown.length) {
    clear(list);
    rows.clear();
    list.append(
      el('div', {
        class: 'empty-note',
        // A filter that found nothing and a view with nothing in it are
        // different things, and the note says which one this is.
        text: state.chatFilter
          ? `No chat matches "${state.chatFilter}".`
          : (state.chats.size ? 'Nothing in this view.' : 'No chats loaded yet.'),
      }),
    );
    return;
  }

  // Beeper's order: pinned first, then most recent activity. The note-to-self
  // chats count as pinned, which is what puts them at the top by default and
  // what lets an explicit unpin send them back down with the ordinary chats.
  // `isPinned` also covers pins the user set in this app, not just the ones
  // Beeper reports.
  //
  // The rule itself lives in inbox-chats.js, because the share picker draws
  // the same list and the two must not drift apart.
  const ordered = shown.slice();
  ordered.sort(inboxOrder);

  const next = [];
  for (const chat of ordered) {
    const kind = isNoteToSelf(chat) ? 'note' : 'chat';
    const signature = rowSignature(chat, kind);
    const entry = rows.get(chat.id);
    if (entry && entry.signature === signature) {
      next.push(entry.node);
      continue;
    }
    const node = kind === 'note' ? noteItem(chat) : chatItem(chat);
    rows.set(chat.id, { node, signature });
    next.push(node);
  }

  next.forEach((node, i) => place(list, node, i));

  // Anything left over is a chat the filter is hiding, or the empty-note.
  while (list.children.length > next.length) list.removeChild(list.lastChild);

  // The rows of the chats the filter is hiding are kept. They are hidden,
  // not gone, and throwing their rows away would mean rebuilding them -
  // and re-resolving their avatars - every time the filter is cleared.
  const live = new Set(all.map((chat) => chat.id));
  for (const [id, entry] of [...rows]) {
    if (!live.has(id)) rows.delete(id);
  }
}

/** The pin, mute and draft glyphs in a row's corner. */
function rowFlags(chat) {
  const flags = [];
  if (isPinned(chat)) flags.push('📌');
  if (chat.isMuted) flags.push('🔕');
  if (chat.draft?.text) flags.push('✏️');
  return flags;
}

/**
 * Does this row have something the user has not read yet?
 *
 * The rule lives in unread.js, next to the count the app icon is drawn from,
 * because it is the one thing that must not exist twice. The row class and
 * the badge both read that one predicate on purpose: styling the row from a
 * second, separately-written condition is how you end up with a tinted bold
 * row next to a badge that says the chat is read, or the reverse. One source,
 * two consequences.
 */
const isUnread = chatIsUnread;

/** The unread count pill, or nothing at all for a chat that is read. */
function unreadBadge(chat) {
  if (!isUnread(chat)) return null;
  const count = Number(chat.unreadCount);
  return el('div', { class: 'chat-unread', text: count > 99 ? '99+' : String(count) });
}

/**
 * A note-to-self chat.
 *
 * Beeper pins these above the rest of the list; pinning is about *position*,
 * not prominence, so this is an ordinary `.chat-item` row in every respect -
 * same size, same padding, same preview line. The only differences are the
 * label ("Note" rather than the contact name) and an avatar that opens the chat
 * rather than the image viewer, since it is your own profile picture and not a
 * photo in a conversation.
 *
 * The pin flag is deliberately *not* hard-coded here. It used to be, which is
 * what made unpinning a note chat look broken: the header button flipped to off
 * and the row kept its paperclip forever. Note chats are pinned by default
 * because isPinned() treats them that way, so the flag reads the same state the
 * sort does and an explicit unpin is visible and effective.
 */
function noteItem(chat) {
  const isActive = chat.id === state.activeChatID;
  const flags = rowFlags(chat);
  return el(
    'div',
    {
      class: `chat-item is-note${isActive ? ' is-active' : ''}${isUnread(chat) ? ' is-unread' : ''}`,
      role: 'listitem',
      dataset: { chatId: chat.id, note: '1' },
      onClick: () => onSelectChat(chat.id),
    },
    el(
      'div',
      { class: 'avatar-wrap' },
      avatarNode(chat, chatTitle(chat), '', { lightbox: false }),
      networkBadge(chat),
    ),
    el(
      'div',
      { class: 'chat-item-body' },
      el(
        'div',
        { class: 'chat-item-top' },
        el('div', { class: 'chat-item-title', text: noteLabel(chat) }),
        el('div', { class: 'chat-item-time', text: listTime(chat.lastActivity) }),
      ),
      el(
        'div',
        { class: 'chat-item-bottom' },
        flags.length ? el('div', { class: 'chat-flags', text: flags.join(' ') }) : null,
        el('div', { class: 'chat-item-preview', text: chatPreviewText(chat) }),
        unreadBadge(chat),
      ),
    ),
    rowArchiveButton(chat),
  );
}

/**
 * The network badge on an avatar: a brand glyph when we have artwork for the
 * network, otherwise the monogram. Both sit on the same brand-coloured disc so
 * the list reads the same either way, except for self-coloured marks like
 * Google Voice, which supply their own disc so the artwork stays visible.
 */
export function networkBadge(source, { size = 11 } = {}) {
  const meta = networkMeta(source);
  const icon = networkIconMarkup(meta.name, { size });
  return el('span', {
    // `is-mono` widens the badge into a pill; a glyph keeps the true circle.
    class: `net-badge${icon ? '' : ' is-mono'}`,
    style: { background: badgeBackground(meta.name) || meta.color },
    title: meta.name,
    dataset: { net: meta.name },
    ...(icon ? { html: icon } : { text: meta.abbr }),
  });
}

/**
 * Hover action revealed on every row. The click stops propagating so archiving
 * from the list does not also open the chat you are archiving.
 */
function rowArchiveButton(chat) {
  const restoring = isArchived(chat);
  const label = restoring ? 'Move back to inbox' : 'Archive chat';

  return el('button', {
    class: 'row-action',
    type: 'button',
    'aria-label': label,
    dataset: { tip: label },
    text: restoring ? '📥' : '🗄',
    onClick: (event) => {
      event.stopPropagation();
      archiveFromList(chat);
    },
  });
}

async function archiveFromList(chat) {
  const restoring = isArchived(chat);
  const result = await setArchived(chat, !restoring);
  if (!result.ok) return;

  if (restoring) toast('Moved back to inbox', 'success', 1800);
  else if (result.localOnly) {
    toast('Archived in this app only - Beeper still lists it', 'info', 3600);
  } else toast('Chat archived', 'success', 1800);

  // Archiving the chat you are reading closes it, same as the header button.
  if (state.activeChatID === chat.id) bus.emit('chat:close');
  else renderChats();
}

function chatItem(chat) {
  const isActive = chat.id === state.activeChatID;
  const preview = chatPreviewText(chat);
  const flags = rowFlags(chat);
  return el(
    'div',
    {
      class: `chat-item${isActive ? ' is-active' : ''}${isUnread(chat) ? ' is-unread' : ''}`,
      role: 'listitem',
      dataset: { chatId: chat.id },
      onClick: () => onSelectChat(chat.id),
    },
    el(
      'div',
      { class: 'avatar-wrap' },
      avatarNode(chat, chatTitle(chat)),
      networkBadge(chat),
    ),
    el(
      'div',
      { class: 'chat-item-body' },
      el(
        'div',
        { class: 'chat-item-top' },
        el('div', { class: 'chat-item-title', text: chatTitle(chat) || 'Untitled chat' }),
        el('div', { class: 'chat-item-time', text: listTime(chat.lastActivity) }),
      ),
      el(
        'div',
        { class: 'chat-item-bottom' },
        flags.length ? el('div', { class: 'chat-flags', text: flags.join(' ') }) : null,
        el('div', {
          class: 'chat-item-preview',
          text: chat.draft?.text ? `Draft: ${decodeEntities(chat.draft.text)}` : preview,
        }),
        unreadBadge(chat),
      ),
    ),
    rowArchiveButton(chat),
  );
}

/**
 * Avatar URLs we have already resolved, by the source URL Beeper gave us.
 *
 * `assets.resolve` is asynchronous, so without this every avatar is built as a
 * coloured circle with initials and swapped for the real picture a frame later.
 * The first time an avatar appears that is invisible - it was never there before
 * to compare against. But the app rebuilds avatars: the chat list on every local
 * state change, and the thread header twice on every open, because a rebuilt
 * one has no memory of the image it had. So that first frame was being replayed
 * in front of the user over and over, which is a flash.
 *
 * Caching the answer lets a rebuilt avatar be constructed with the image already
 * in it, so the repaint is one frame showing the same picture it showed before.
 *
 * The cache is bounded. It used to grow for ever: every avatar URL the app had
 * ever seen stayed in it until the window closed, and a map that only grows is a
 * leak. The entries that go are the ones that have not been asked about for the
 * longest, because the ones still in use are the ones being asked about now.
 */
const RESOLVED_AVATARS = 200;
const resolvedAvatars = new Map();

/**
 * The picture already resolved for a source URL, or null.
 *
 * A hit moves the entry to the end of the map, so the map is in order of last
 * use and the first entry to be dropped is the one that has not been wanted for
 * the longest.
 */
export function resolvedAvatar(srcURL) {
  const url = resolvedAvatars.get(srcURL);
  if (!url) return null;
  resolvedAvatars.delete(srcURL);
  resolvedAvatars.set(srcURL, url);
  return url;
}

/** Remember a resolved picture, and drop the ones that have not been used for a long time. */
export function rememberAvatar(srcURL, url) {
  resolvedAvatars.delete(srcURL);
  resolvedAvatars.set(srcURL, url);
  while (resolvedAvatars.size > RESOLVED_AVATARS) {
    const oldest = resolvedAvatars.keys().next().value;
    resolvedAvatars.delete(oldest);
  }
}

/**
 * Forget one resolved picture.
 *
 * The file behind a resolved URL can be removed while the app is open - the
 * media pruner does exactly that - and a cache that keeps handing out a
 * picture that is not there any more shows a broken image for ever.
 */
export function forgetAvatar(srcURL) {
  resolvedAvatars.delete(srcURL);
}

/** How many resolved pictures are remembered. For the check. */
export function avatarCacheSize() {
  return resolvedAvatars.size;
}

/**
 * The <img> for an avatar. Split out so both paths build it identically.
 *
 * `onMissing` is called if the picture does not load, which is the only way to
 * know that the file behind it has gone.
 */
function avatarImg(url, lightbox, onMissing) {
  return el('img', {
    src: url,
    alt: '',
    ...(onMissing ? { onError: onMissing } : {}),
    ...(lightbox
      ? {
          onClick: (e) => {
            e.stopPropagation();
            openLightbox(url);
          },
        }
      : {}),
  });
}

/**
 * An avatar for a chat, contact or message.
 *
 * `lightbox: false` leaves the click to the row. A note-to-self row needs that:
 * its avatar is your own profile picture, so opening the full-screen image
 * viewer for it is wrong - clicking the row should just open the note.
 */
export function avatarNode(source, name, size = '', { lightbox = true } = {}) {
  const label = name || source?.title || '?';
  const imgURL = source?.imgURL;
  const hue = hueFor(source?.id || label);
  const node = el('div', {
    class: `avatar ${size}`.trim(),
    style: { background: `hsl(${hue} 45% 32%)` },
    text: initials(label),
  });

  const known = imgURL ? resolvedAvatar(imgURL) : null;
  if (known) {
    // Already known, so the picture goes in now rather than after a round trip.
    // This is the path every rebuilt avatar takes, which is what stops the
    // repaint from being a flash.
    clear(node);
    node.append(avatarImg(known, lightbox, () => resolveAvatarAgain(node, imgURL, lightbox)));
    return node;
  }

  if (imgURL) resolveAvatarInto(node, imgURL, lightbox);
  return node;
}

/**
 * Ask Beeper for the picture behind an avatar URL and put it in the node.
 *
 * A retry is a retry and not a first attempt: the picture that failed to load
 * is not asked about a second time, so a picture that is broken on purpose
 * cannot ask for ever.
 */
function resolveAvatarInto(node, imgURL, lightbox, isRetry = false) {
  call(() => api.assets.resolve({ srcURL: imgURL, id: imgURL }), {
    context: 'avatar',
    fallback: null,
  })
    .then((data) => data?.url || null)
    .then((url) => {
      if (!url) return;
      // A picture that has already failed once is not remembered. It may be
      // the same missing file, and a cache that holds a picture that is not
      // there shows a broken image for ever. The next rebuild asks for it
      // again, and that answer is remembered.
      if (!isRetry) rememberAvatar(imgURL, url);
      clear(node);
      node.append(avatarImg(url, lightbox, isRetry ? null : () => {
        // The picture did not load, so the file behind it is not there. The
        // media pruner can remove it while the app is open, and a cache that
        // keeps handing out a picture that is not there shows a broken image
        // for ever. So the entry is dropped and the picture is asked for
        // again.
        resolveAvatarAgain(node, imgURL, lightbox);
      }));
    });
}

/** Ask for the picture again, because the one we had did not load. */
function resolveAvatarAgain(node, imgURL, lightbox) {
  forgetAvatar(imgURL);
  resolveAvatarInto(node, imgURL, lightbox, true);
}

export function renderAccountBadges() {
  const wrap = $('#account-badges');
  clear(wrap);
  for (const account of state.accounts) {
    wrap.append(
      el('span', {
        class: 'network-badge',
        title: `${account.user?.fullName || account.accountID} · ${account.status}`,
        text: (account.network || account.bridge?.id || account.accountID).slice(0, 10),
      }),
    );
  }
}

export function setLiveStatus(status) {
  const node = $('#live-status');
  const labels = {
    ready: 'live',
    connected: 'live',
    connecting: 'connecting…',
    reconnecting: 'reconnecting…',
    disconnected: 'offline',
    error: 'connection error',
    unauthenticated: 'signed out',
    idle: 'offline',
  };
  node.dataset.state = status;
  node.textContent = labels[status] || status;
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

async function runSearch() {
  const list = $('#chat-list');
  const token = ++searchToken;

  if (!state.searchQuery) {
    searchMode = 'chats';
    searchResults = { chats: [], messages: [] };
    searching = false;
    searchRows = [];
    searchIndex = -1;
    updateSearchCount();
    renderChats();
    return;
  }

  const query = state.searchQuery;
  const wantMessages = state.searchScope !== 'chats';
  const wantChats = state.searchScope !== 'messages';

  // The results on screen belong to the previous query, so they go before
  // the new ones arrive. Otherwise the arrows would be stepping through
  // answers to a question that is no longer being asked.
  searching = true;
  searchRows = [];
  searchIndex = -1;
  updateSearchCount();

  clear(list);
  list.append(el('div', { class: 'search-loading', text: 'Searching…' }));

  const [chats, remote, local] = await Promise.all([
    wantChats
      ? call(() => api.chats.search({ query, limit: 50 }), { context: 'chat search', fallback: null })
      : null,
    wantMessages
      // 20 is the ceiling Beeper accepts for message search; asking for more is a 400.
      ? call(() => api.messages.search({ query, limit: 20 }), { context: 'message search', fallback: null })
      : null,
    wantMessages
      // The local store answers with everything it holds, which is neither
      // capped at 20 nor limited to what a bridge has indexed. It only knows
      // about chats that have been opened, so Beeper's answer is merged in
      // rather than replaced.
      ? call(() => api.history.search(query, { limit: 50 }), { context: 'local search', fallback: null })
      : null,
  ]);

  if (token !== searchToken) return; // a newer search superseded this one
  searching = false;

  const merged = mergeMessageHits(remote?.items || [], local || []);
  searchResults = { chats: chats?.items || [], messages: merged };
  searchMode = wantMessages ? 'messages' : 'chats';

  if (wantChats) for (const chat of searchResults.chats) upsertChat(chat);
  renderSearchResults(query);
}

/**
 * Local first, because it reaches further back, then Beeper's for the chats the
 * store has never seen. Deduplicated by message id so a message both sides know
 * about appears once.
 */
function mergeMessageHits(remoteItems, localItems) {
  const seen = new Set();
  const out = [];
  for (const hit of [...localItems, ...remoteItems]) {
    const key = `${hit.chatID || ''}|${hit.id || ''}`;
    if (!hit.id || seen.has(key)) continue;
    seen.add(key);
    out.push(hit);
  }
  return out;
}

function renderSearchResults(query) {
  const list = $('#chat-list');
  clear(list);

  const { chats, messages } = searchResults;
  const rows = [];

  list.append(
    el('div', {
      class: 'search-summary',
      text: `${chats.length} chat${chats.length === 1 ? '' : 's'}${
        searchMode === 'messages' ? ` · ${messages.length} message${messages.length === 1 ? '' : 's'}` : ''
      } for “${query}”`,
    }),
  );

  if (chats.length) {
    list.append(el('div', { class: 'search-summary', text: 'Chats' }));
    for (const chat of chats) {
      const row = chatItem(chat);
      rows.push(row);
      list.append(row);
    }
  }

  if (searchMode === 'messages' && messages.length) {
    list.append(el('div', { class: 'search-summary', text: 'Messages' }));
    for (const message of messages) {
      const row = messageHit(message);
      rows.push(row);
      list.append(row);
    }
  }

  if (!chats.length && !messages.length) {
    list.append(
      el('div', {
        class: 'empty-note',
        text: 'No matches. Beeper only searches history it has indexed, and the local store only knows chats you have opened.',
      }),
    );
  }

  // The rows are what the arrows step through, in the order they are on
  // screen: the chats first, then the messages.
  searchRows = rows;
  searchIndex = rows.length ? 0 : -1;
  markCurrentSearchResult();
}

/**
 * Step to the next or previous result.
 *
 * Wrapping at both ends, and the same rule the conversation's own search
 * uses, so the two searches step the same way.
 */
function stepSearchResults(direction) {
  if (!searchRows.length) return;
  searchIndex = nextIndex(searchIndex, searchRows.length, direction);
  markCurrentSearchResult();
}

/**
 * Put the current marker on the result the arrows are on.
 *
 * The result is also brought into view: the list of results can be longer
 * than the sidebar, and stepping to a result the user cannot see is the same
 * as not stepping at all.
 */
function markCurrentSearchResult() {
  for (const row of searchRows) row.classList.remove('is-current');
  const row = searchRows[searchIndex];
  if (row) {
    row.classList.add('is-current');
    row.scrollIntoView({ block: 'nearest' });
  }
  updateSearchCount();
}

/**
 * What the arrows are on, and how many there are.
 *
 * The count is there for the same reason the conversation's search has one:
 * a search that finds nothing and a search that has not run yet look the
 * same from outside, and the difference is worth saying.
 */
function updateSearchCount() {
  const count = $('#search-count');
  if (!count) return;
  if (!state.searchQuery) {
    count.textContent = '';
    return;
  }
  if (searching) {
    count.textContent = 'Searching…';
    return;
  }
  count.textContent = searchRows.length ? `${searchIndex + 1} of ${searchRows.length}` : 'No matches';
}

function messageHit(message) {
  const chat = state.chats.get(message.chatID);
  // The local store knows the chat's name even when this session never loaded
  // it, which is the whole reason that name is kept on disk. A hit from an
  // old chat is close to useless if it can only be identified by its sender.
  const chatName = chat?.title || message.chatTitle || '';
  const text = message.text || message.type || 'message';
  return el(
    'div',
    {
      class: 'result-item',
      // The time the message was sent goes with it: a hit further back than
      // the page the chat opens with is only drawn once the thread has paged
      // back to it. The store calls it ts and Beeper calls it timestamp.
      onClick: () => onSelectChat(message.chatID, {
        focusMessageID: message.id,
        focusMessageTs: message.ts ?? message.timestamp,
      }),
    },
    avatarNode(chat, chatName || message.senderName || '?', 'sm'),
    el(
      'div',
      { class: 'result-item-body message-hit' },
      el('div', { class: 'result-item-sub', text: `${chatName || 'Chat'} · ${message.senderName || 'Unknown'}` }),
      el('div', {
        class: 'result-item-title',
        html: highlight(text.slice(0, 140), state.searchQuery),
      }),
    ),
  );
}

function highlight(text, query) {
  const safe = escapeHtml(text);
  if (!query) return safe;
  const pattern = query
    .split(/\s+/)
    .filter((t) => t.length > 1)
    .map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
    .join('|');
  if (!pattern) return safe;
  try {
    return safe.replace(new RegExp(`(${pattern})`, 'gi'), '<mark>$1</mark>');
  } catch {
    return safe;
  }
}
