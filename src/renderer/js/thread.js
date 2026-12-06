/** Message thread: history, composer, replies, reactions, attachments, live updates. */

import {
  $,
  el,
  clear,
  renderRichText,
  messageTime,
  fullTime,
  dayLabel,
  parseTs,
  fileSize,
  debounce,
  escapeHtml,
} from './util.js';
import { decodeEntities, clipText } from './entities.js';
import { splitBridgePlaceholder } from './bridge-placeholder.js';
import { sendState } from './send-status.js';
import {
  selfReaderIds,
  deliveryTime,
  deliveryText,
} from './read-receipts.js';
import { initThreadSearch, applyThreadSearchHighlights, closeThreadSearch, toMillis } from './thread-search.js';
import { windowRange, shouldMoveWindow, WINDOW_ABOVE, WINDOW_BELOW } from './thread-window.js';
import { shouldMarkOnTyping } from './type-read.js';
import {
  initComposerEdit,
  handleComposerKey,
  isEditing,
  isEditableMessage,
  startEdit,
  cancelEdit,
  saveEdit,
} from './composer-edit.js';
import { api, call, callOk, FAILED } from './api.js';
import { mediaKind, isGifAttachment } from './media-kind.js';
import { GifPlayer } from './gif-player.js';
import {
  state,
  bus,
  selfUserIDFor,
  upsertMessage,
  upsertMessages,
  rekeyMessage,
  markSendFailed,
  removeMessage,
  isNoteToSelf,
  networkNameFor,
  chatTitle,
  isPinned,
  setPinned,
  pinMap,
  isArchived,
  isMessageHidden,
  isMessageDeleted,
  setMessageHidden,
  setMessageDeleted,
  hiddenList,
  deletedList,
} from './state.js';
import {
  toast,
  confirmDialog,
  openEmojiPicker,
  openPopover,
  openLightbox,
  imageMenu,
  saveAttachment,
  saveAttachments,
} from './ui.js';
import { setArchived } from './chat-actions.js';
import { openSharePicker, openParticipants } from './modals.js';
import { canShare } from './share.js';
import {
  downloadableAttachments,
  downloadMenuItems,
  videoSaveLabel,
  videoSaveTitle,
} from './download.js';
import { shouldMarkOnReturn } from './focus-read.js';
import { chatIsUnread } from './unread.js';
import { avatarNode, renderChats, networkBadge } from './sidebar.js';
import { renderJobs } from './jobs.js';
import { mergeChatInfo, nameMap, applyNames, contactReport, contactRefreshMessage } from './contact-refresh.js';

let currentChat = null;
let hasMore = false;
let loadingOlder = false;
let atBottom = true;
// Timestamp until which scroll events are treated as our own re-pinning rather
// than the user's. See the scroll handler in initThread().
let settleUntil = 0;
// The reader's place, remembered across redraws: the message at the top of
// the viewport and its offset from the top of the list. See
// captureViewportAnchor().
//
// It is read from the screen again whenever the reader moves, and kept
// exactly as it is across redraws. Reading it back after every redraw does
// not hold a reader still: the browser snaps a scroll position to whole
// device pixels, so putting a row back lands a fraction of a pixel short of
// where it was asked to go, and the next redraw starts from there. Sixty
// redraws of a deep search measured a drift of 4.6px that way - one twelfth
// of a pixel at a time.
let viewportAnchor = null;
// The scroll position the app itself last set. A scroll event that lands
// there is the app's own move, not the reader moving.
let appScrollTop = null;
// "chatID/messageID" -> when marking it read last failed. Retried after a
// while, because the bridge may recover, but not on every single re-render.
const failedMarks = new Map();
const MARK_RETRY_AFTER = 60_000;
// The chats whose mark-read call is in flight right now.
//
// Typing is the reason this exists. Every keystroke asks the same question -
// "is there anything unread in this chat" - and the answer is still "yes"
// until the call that is already on its way comes back, so without this every
// letter of a word would put another call on the bridge. One call per chat at
// a time is the whole rule.
const marksInFlight = new Set();
let pendingAttachments = [];
// Distinguishes two optimistic bubbles created in the same millisecond.
let txnSeq = 0;
let focusMessageID = null;
// When the message asked for came from a search, the time it was sent. A hit
// further back than the page a chat opens with is not drawn until the thread
// pages back to it, and the timestamp is what it pages back to.
let focusMessageTs = null;
let lastThreadSignature = null;
const renderedNodes = new Map();
// The rows of the conversation that are drawn. The store keeps every message;
// this is how many of them are in the DOM. See thread-window.js for the rule.
let drawn = { start: 0, end: 0 };
// The message the drawn window starts at. Older messages arriving in front of
// the window push every index along, so the window follows this message
// rather than the number it started at.
let drawnFrom = null;
// The message the drawn window ends at, for the same reason: a message that
// arrives in the middle of the conversation pushes the rows after it along, and
// a window that kept its numbers would drop the newest message off the end.
let drawnTo = null;
// Whether the window has just been set: by the reader scrolling, or by the
// reader being put on a message. The window is worked out from the rows the
// reader can see, and those are the rows the window drew: after the window
// has been set they are the wrong ones, and the window would be pulled
// straight back to where it was.
let windowSet = false;
// Whether the window is on a message the reader asked to be put on. It stays
// there until the reader scrolls: the window they were put on is the window
// they are reading, and a redraw must not take them somewhere else.
let placed = false;

/**
 * React to the backfill queue.
 *
 * Without this the first time you open a chat is a dead end: the store is
 * empty, history.open returns nothing, the thread draws "No messages here yet",
 * and the thousands of messages then arriving in the main process are never
 * told about - so the chat stays empty until you open it a second time.
 */
function onHistoryProgress(payload) {
  if (!payload?.chatID) return;

  if (payload.state === 'recovered') {
    toast('The local history could not be read and has been reset.', 'error', 4000);
    return;
  }

  // Only the open chat needs drawing; the rest will be right when they open.
  if (payload.state !== 'done' || payload.chatID !== state.activeChatID) return;

  // history.page, deliberately, and never history.open.
  //
  // history.open asks the main process to queue a sync of this chat, and using
  // it here closes a loop that never terminates: a finished sync reports "done",
  // this redraws from the store, that redraw asks for another sync, and so on.
  //
  // It did not look like a slow sync, which is why it survived so long.
  // Measured live on a one-message chat: 9,628 pages fetched in three minutes,
  // about 25 syncs a second, never stopping, with the thread and the jobs panel
  // repainting throughout. Reading the store is all this needs - the sync has
  // already finished by the time the event arrives.
  call(() => api.history.page(payload.chatID, {}), { context: 'history', fallback: null }).then((page) => {
    if (!page || state.activeChatID !== payload.chatID) return;
    // Same rule as opening the chat: what is behind this page in the store,
    // not whether the backfill just finished.
    hasMore = Boolean(page.hasMore);
    upsertMessages(payload.chatID, page.messages);

    onMessageUpserted();
  });
}

export function initThread() {
  const composer = $('#composer');

  window.beeper?.on?.historyProgress?.(onHistoryProgress);

  // The refresh button. The work it starts is not awaited: it runs in the main
  // process and the jobs panel is how it is watched.
  $('#btn-refresh')?.addEventListener('click', () => refreshThisChat());

  // The conversation's own search.
  //
  // The module is handed the thread's functions rather than importing the
  // thread, so the dependency between the two runs one way only and both
  // halves can be checked on their own.
  initThreadSearch({
    getChatID: () => state.activeChatID,
    renderAll: () => renderAll(),
    focusComposer: () => focusComposer(),
    scrollToMessage: (id) => scrollToMessage(id),
    centreOn: (ts) => centreOn(ts),
  });

  // The edit session: the up arrow opens the last message that can be
  // edited in the composer itself, and the thread hands over the functions
  // it needs rather than the module reaching in for them.
  initComposerEdit({
    getChat: () => currentChat,
    getMessages: () => state.messages.get(state.activeChatID) || [],
    getSendOnEnter: () => state.settings.sendOnEnter !== false,
    hasPendingAttachments: () => pendingAttachments.length > 0,
    clearReply: () => { state.replyTo = null; updateReplyPreview(); },
    focusComposer: () => focusComposer(),
    renderAll: () => renderAll(),
    markEditing: (messageID) => markEditing(messageID),
    markNotEditable: (messageID) => markNotEditable(messageID),
    scrollToMessage: (messageID) => scrollToMessage(messageID),
  });

  // A job's progress is the only thing that starts and stops the refresh
  // button, and it arrives as a job event rather than as anything this chat did.
  bus.on('jobs:changed', ({ chatID }) => {
    if (chatID !== state.activeChatID) return;
    renderRefreshButton();
  });

  composer.addEventListener('input', () => {
    updateReplyPreview();
    // Typing in a chat is the user saying they are looking at it. A message
    // that arrived in it while the window was elsewhere is unread until
    // something asks again, and this is the thing that asks.
    markReadOnTyping();
  });

  composer.addEventListener('keydown', (event) => {
    // The edit session gets the keys first: an edit is a send, and it must
    // not go out as a new message.
    if (handleComposerKey(event)) return;

    const sendOnEnter = state.settings.sendOnEnter !== false;
    if (event.key === 'Enter' && !event.shiftKey && (sendOnEnter || event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      sendCurrent();
    }
  });

  // Listens on the document rather than the textarea. A paste very often lands
  // with focus in the message list, or nowhere in particular, because clicking
  // a chat and then reaching for the keyboard is the normal way to write a
  // message. Anchored to the composer, the paste fired at the document and the
  // composer never heard about it.
  document.addEventListener('paste', (event) => {
    // Only the chat composer claims a file. Anywhere else - the search box,
    // the token field - a paste is left alone.
    const target = event.target;
    if (target?.closest?.('#search-input, #manual-token')) return;
    if (!currentChat) return;
    // A screenshot arrives as a clipboard *file* with no text beside it, so the
    // textarea has nothing to insert and the paste would look like nothing
    // happened. Only claim the event when a file really is there: swallowing
    // a normal text paste would be far worse than not supporting file paste.
    //
    // A file wins over any text beside it, which is what makes pasting a
    // document copied from Explorer attach the document rather than type its
    // path into the box.
    const files = payloadFiles(event.clipboardData);
    if (!files.length) return;
    event.preventDefault();
    attachFiles(files, PASTE_LIMIT);
  });

  // Drag and drop.
  //
  // The whole window takes the drop, because a file is dropped into a
  // conversation and not into a particular box - dropping it on the message
  // list is the natural gesture, and asking for it to land on the composer
  // would be a rule nobody could see.
  document.addEventListener('dragover', (event) => {
    if (!hasFileItem(event.dataTransfer)) return;
    // Without this the browser refuses the drop and the drop event never
    // fires at all. It is the one line that makes drag and drop work.
    //
    // It is claimed even when no conversation is open, because a drop the
    // app ignores is a drop the browser opens instead, and the browser
    // opening a file means navigating this window away from the app.
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
    // The hint is only worth showing where there is somewhere to put it.
    setDropHint(Boolean(currentChat));
  });

  document.addEventListener('dragleave', (event) => {
    // A dragleave fires for every element the pointer crosses on its way
    // out, so the hint is only dropped when the pointer has really left the
    // window - which is the one case where relatedTarget is null.
    if (event.relatedTarget) return;
    setDropHint(false);
  });

  document.addEventListener('dragend', () => setDropHint(false));

  document.addEventListener('drop', (event) => {
    setDropHint(false);
    const files = payloadFiles(event.dataTransfer);
    // The drop is claimed before anything else is decided. A file that is
    // dropped on a page which does not claim it makes the browser navigate
    // to that file, and navigating this window away from the app is far
    // worse than a file that did not get attached.
    if (files.length) event.preventDefault();
    if (!currentChat) {
      if (files.length) toast('Open a conversation before attaching a file', 'error');
      return;
    }
    const target = event.target;
    if (target?.closest?.('#search-input, #manual-token')) return;
    if (!files.length) return;
    attachFiles(files, DROP_LIMIT);
  });

  // Right-click any image in the thread to copy it as a pasteable picture
  // rather than a link. Delegated, so it survives every re-render of the list.
  // Today the only <img> inside the list is an attachment - the sanitizer
  // drops IMG out of message text and message avatars are drawn as initials -
  // so the attachment is always there. It is still read off the element rather
  // than assumed, so a Save item can only appear for an image that really has
  // something behind it to save.
  //
  // An animated GIF is not an <img> while it is playing: it is drawn on a
  // canvas, because a GIF in an <img> cannot be stopped. So the picture under
  // the pointer is either an <img> or that canvas, and both carry the address
  // of the file and the attachment behind it.
  //
  // A canvas that is being played also carries the player, which is how the
  // menu offers to pause it. There is no button over the picture: a left
  // click on a picture opens it in the viewer, and a control sitting on top
  // of that would be a second thing to aim at.
  $('#message-list').addEventListener('contextmenu', (event) => {
    const picture = event.target.closest?.('img, canvas.att-gif-canvas');
    if (!picture) return;
    const src = picture.__srcURL || picture.src;
    if (!src) return;
    const player = picture.__player || null;
    if (!imageMenu(picture, src, {
      pointer: { x: event.clientX, y: event.clientY },
      attachment: picture.__attachment,
      animation: player
        ? { paused: player.paused, toggle: () => player.toggle() }
        : null,
    })) return;
    event.preventDefault();
    event.stopPropagation();
  });

  $('#btn-send').addEventListener('click', sendCurrent);
  $('#btn-attach').addEventListener('click', pickAttachments);
  $('#btn-attach-image').addEventListener('click', pickAttachments);
  $('#btn-emoji').addEventListener('click', (event) => {
    const input = $('#composer');
    openEmojiPicker(event.currentTarget, (emoji) => {
      const start = input.selectionStart ?? input.value.length;
      const end = input.selectionEnd ?? input.value.length;
      input.value = input.value.slice(0, start) + emoji + input.value.slice(end);
      input.focus();
      input.setSelectionRange(start + emoji.length, start + emoji.length);
      updateReplyPreview();
    });
  });
  $('#btn-cancel-reply').addEventListener('click', () => {
    state.replyTo = null;
    updateReplyPreview();
  });

  $('#btn-mute').addEventListener('click', () => patchChat({ isMuted: !(currentChat?.isMuted ?? false) }));
  $('#btn-pin').addEventListener('click', togglePin);
  $('#btn-archive').addEventListener('click', archiveActive);
  $('#btn-unread').addEventListener('click', markActiveUnread);

  // Everyone in the conversation. A group's title is Beeper's own summary and
  // it hides people behind an ellipsis, so this is where the full list is.
  $('#btn-members')?.addEventListener('click', () => {
    if (currentChat) openParticipants(currentChat);
  });

  // Track "is the user at the bottom" synchronously, so a re-render that
  // happens mid-scroll cannot yank the view back down. Only the history
  // fetch is debounced.
  const messageList = $('#message-list');
  // The chat the page load was asked for, not the chat that happens to be open
  // when the timer fires. A debounce outlives a chat switch, so a reader who
  // scrolled up and then opened another chat had the chat they had just opened
  // paged behind their back - and lost its scroll-up hint to a page that was
  // never theirs.
  const maybeLoadOlder = debounce((chatID) => {
    if (chatID !== state.activeChatID) return;
    if (drawn.start === 0 && messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();
  }, 140);

  messageList.addEventListener('scroll', () => {
    // While scrollToBottom() is settling, the scroll events it causes are its
    // own, not the user's - and Chrome's scroll anchoring fires them too when
    // images above the viewport grow. Reading those as "the user scrolled up"
    // would cancel the re-pin mid-flight, which is exactly what left a newly
    // opened chat short of its newest message.
    if (Date.now() < settleUntil) return;
    atBottom =
      messageList.scrollHeight - messageList.scrollTop - messageList.clientHeight < 120;
    maybeLoadOlder(state.activeChatID);
    // A scroll the app did not cause is the reader moving, so their place is
    // read from the screen again. The app's own moves keep the place they were
    // given, which is what stops a redraw creeping by a fraction of a pixel
    // every time.
    //
    // This is read before the window moves, not after: the window is drawn
    // again when it moves, and the redraw puts the remembered place back, so
    // a place read after the move would be the one the move has already
    // disturbed.
    if (appScrollTop === null || Math.abs(messageList.scrollTop - appScrollTop) > 0.5) {
      viewportAnchor = captureViewportAnchor();
      // The reader has moved, so the window follows them again. A window that
      // was put on a message for them is theirs until they scroll away from
      // it.
      placed = false;
    }
    moveWindowIfNeeded();
  });

  // Real input ends the settle window immediately, so the guard can never
  // swallow a genuine scroll or a key-driven scroll.
  for (const type of ['wheel', 'touchmove', 'touchstart', 'pointerdown', 'keydown']) {
    messageList.addEventListener(type, () => {
      settleUntil = 0;
    }, { capture: true, passive: true });
  }

  bus.on('messages:changed', ({ chatID }) => {
    if (chatID === state.activeChatID) onMessageUpserted();
  });
}

export function activeChat() {
  return currentChat;
}

// ---------------------------------------------------------------------------
// Opening a chat
// ---------------------------------------------------------------------------

export async function openChat(chatID, { focusMessageID: focusId, focusMessageTs: focusTs } = {}) {
  focusMessageID = focusId || null;
  // The store calls it ts and Beeper calls it timestamp; either way it is when
  // the message was sent, and that is what the thread pages back to.
  focusMessageTs = toMillis(focusTs) || null;

  // What the user was in the middle of belongs to the chat they were in.
  //
  // The app re-opens the chat it is showing on its own - every time the live
  // event socket reconnects, for one - and clearing these on every open threw
  // away the file the user had just attached, and the reply they were
  // writing. They are cleared when the user moves to a different chat, which
  // is the only time they belong to somebody else.
  if (state.activeChatID !== chatID) {
    pendingAttachments = [];
    state.replyTo = null;
    // The edit belongs to the conversation it was started in. The thread is
    // drawn again below, so the banner does not need a second redraw.
    cancelEdit({ render: false });
    // The mark belongs to the conversation it was made in, so it goes with it.
    state.notEditable = null;
    // The marks belong to the conversation that was open, so they go with it.
    closeThreadSearch();
  }

  // A chat you have just opened always shows its newest message. `atBottom`
  // survives chat switches, so without this a chat opened after scrolling up
  // in another one would inherit that false and never scroll.
  atBottom = true;
  // The remembered place belongs to the conversation it was read in.
  viewportAnchor = null;
  appScrollTop = null;

  state.activeChatID = chatID;
  state.view = 'chat';
  currentChat = state.chats.get(chatID) || { id: chatID, title: 'Loading…' };

  $('#thread').hidden = false;
  $('#thread-empty').hidden = true;
  clear($('#message-list'));
  clear($('#attachment-chips'));
  renderedNodes.clear();
  renderAttachments();
  updateReplyPreview();
  renderHeader();
  renderChats();

  // The cursor belongs in the composer.
  //
  // Clicking a chat and then reaching for the keyboard is the normal way to
  // write a message, and a thread that has been opened but not focused makes
  // the user reach for the mouse first. It is done here rather than at the
  // end of the open because the store read below is an IPC round trip that
  // can queue behind a background sync, and waiting for it would mean
  // waiting for the cursor as well.
  focusComposer();

  const listEl = $('#message-list');

  // Draw what this window already has, before asking the store for it again.
  //
  // The store read below is local rather than a network call, so it is normally
  // quick. It is still an IPC round trip into the main process, and that
  // process is the one running the background syncs. Clicking back into a chat
  // while a sync was in flight queued this behind the sync work, so the thread
  // sat on "Loading messages..." showing none of a conversation it had in
  // memory the whole time - which reads as the messages having been deleted,
  // and is worse than a wait because the wait never ends on its own.
  //
  // hasMore is module state that survives a chat switch, so it is cleared
  // first. This chat's scroll-back is whatever the store says below; until
  // then the header belongs to no chat rather than to the last one.
  hasMore = false;
  drawn = { start: 0, end: 0 };
  drawnFrom = null;
  drawnTo = null;
  placed = false;
  const cached = renderableMessages(chatID);
  if (cached.length) {
    renderAll();
  } else {
    listEl.append(el('div', { class: 'search-loading', text: 'Loading messages…' }));
  }

  // Read from the local store, not from Beeper. This returns before any
  // network call finishes, so a chat opens instantly and still opens when
  // Beeper is unreachable; the main process brings it up to date behind us.
  const page = await call(() => api.history.open(chatID), {
    context: 'history',
    fallback: { messages: [], complete: false, failed: true },
  });

  // The store is authoritative and the page wins - but only after tearing down
  // what is on screen when there is nothing of the user's to lose. Clearing a
  // thread that is already showing messages is the bug being fixed here.
  if (!cached.length) {
    clear(listEl);
    renderedNodes.clear();
  }

  if (page?.failed) {
    // A store read that failed is not a reason to throw away messages the
    // user was already looking at. With nothing cached there is nothing to
    // fall back to, so the note is the whole story.
    if (!cached.length) {
      listEl.append(
        el('div', { class: 'empty-note', text: 'Could not load messages. Beeper may still be indexing this chat.' }),
      );
    }
    return;
  }

  // Whether to offer scroll-back. This is what the store says is behind this
  // page, NOT whether the backfill has finished: a fully-synced chat can hold
  // thousands of messages past the opening page, and treating `complete` as
  // "there is nothing older" made all of them unreachable.
  hasMore = Boolean(page?.hasMore);
  const items = page?.messages || [];
  // One call, one render. Feeding the page in one message at a time re-sorted
  // and re-rendered the thread 200 times over, which measured 2.9s for a store
  // read that takes 45ms.
  upsertMessages(chatID, items);
  renderAll();

  // If the user came from search, put them on the hit. A hit further back
  // than the page this chat opens with is not drawn yet, so it is drawn
  // first; one that cannot be drawn at all is said so rather than answered
  // with a move somewhere else.
  if (focusMessageID) {
    await focusMessageOnOpen();
  } else {
    scrollToBottom();
  }

  await markRead();

  // Re-apply the full chat record so pinned/muted/archived state is accurate,
  // and so the people in the chat are brought up to date: the record carries
  // the participants, and somebody who has since changed their name would
  // otherwise stay under their old one on every message they ever wrote.
  const full = await call(() => api.chats.get(chatID), { context: 'chat details' });
  await applyContactInfo(chatID, full);

  // The live socket only streams subscribed chats, and the open chat is not
  // always among the most recent ones, so re-subscribe now that it is active.
  bus.emit('chat:activated', chatID);
}

/**
 * Put the reader on the message they came from search for.
 *
 * A search result is usually further back than the page a chat opens with, so
 * the hit is rarely drawn at the moment the chat opens. A bounded read around
 * its timestamp draws the conversation around it - a message on its own, with
 * nothing either side of it, is not what somebody clicking a search result
 * asked to see - and only when the store will not reach that far is the
 * message fetched from Beeper by itself.
 *
 * Nothing here moves the reader to some other message. A hit that cannot be
 * drawn is said so and the chat is left where it opened: answering "I could
 * not put you there" by scrolling somewhere else is what made an unreachable
 * result look like the search had gone to the bottom of the conversation.
 */
async function focusMessageOnOpen() {
  const chatID = state.activeChatID;
  const id = focusMessageID;
  const ts = focusMessageTs;
  const find = () => document.querySelector(`[data-message-id="${CSS.escape(id)}"]`);

  let node = find();
  if (!node && ts) {
    await centreOn(ts);
    // The reader may have moved to another chat while this read.
    if (state.activeChatID !== chatID) return;
    node = find();
  }

  if (!node) {
    // Only Beeper knows it. The message is put in the renderer and written to
    // the store, so the next search finds it locally.
    const message = await call(
      () => api.messages.get(chatID, id),
      { context: 'message', fallback: null },
    );
    if (state.activeChatID !== chatID) return;
    if (message?.id) {
      upsertMessages(chatID, [message]);
      await call(() => api.history.upsert(chatID, message), { context: 'history', fallback: null });
      if (state.activeChatID !== chatID) return;
      renderAll();
      node = find();
      if (!node) {
        // The store holds it now, but the window is not on it. The window
        // moves onto it, so the row can be drawn.
        drawWindowOn(message.id, millisOf(message.timestamp));
        renderAll();
        node = find();
      }
    }
  }

  if (!node) {
    toast('That message is further back than this chat has loaded.', 'info', 4500);
    scrollToBottom();
    return;
  }

  scrollToMessage(id);
}

/**
 * Bring the open chat up to date without moving the reader.
 *
 * A socket that reconnected may have missed messages, so the store is read
 * again - but a reconnect is not the user asking to see the newest message,
 * and this is deliberately not openChat(). Opening a chat means "show me its
 * newest message", which is what threw a reader back to the bottom of a
 * conversation every time the socket came back up.
 *
 * So nothing here clears the thread, resets `hasMore`, pins the viewport or
 * takes the caret: the pages the reader scrolled back through stay on screen,
 * the composer keeps the cursor, and only a redraw that changes what is
 * drawn happens at all.
 */
export async function refreshActiveChat() {
  const chatID = state.activeChatID;
  if (!chatID) return;

  const page = await call(() => api.history.open(chatID), {
    context: 'history',
    fallback: null,
  });
  // The reader may have moved to another chat while this was in flight.
  if (!page || state.activeChatID !== chatID) return;

  // The opening page says whether there is anything older than itself, which
  // is a narrower question than "is there anything older than the window on
  // screen". The window is only ever widened here.
  hasMore = hasMore || Boolean(page.hasMore);
  upsertMessages(chatID, page.messages || []);

  // Redraws only if the signature changed, and keeps the reader's place
  // because it anchors on the message at the top of the viewport.
  onMessageUpserted();
}

export function closeThread() {
  $('#thread').hidden = true;
  $('#thread-empty').hidden = false;
  state.activeChatID = null;
  state.view = 'chat';
  currentChat = null;
  renderedNodes.clear();
  lastThreadSignature = null;
  viewportAnchor = null;
  appScrollTop = null;
  clear($('#message-list'));
  renderChats();
}

// ---------------------------------------------------------------------------
// Header & chat actions
// ---------------------------------------------------------------------------

function renderHeader() {
  const chat = currentChat;
  if (!chat) return;

  $('#thread-name').textContent = chatTitle(chat) || 'Untitled chat';
  $('#thread-sub').textContent = chatSubtitle(chat);

  const avatarWrap = $('#thread-avatar');
  clear(avatarWrap);
  const fresh = el(
    'div',
    { class: 'avatar-wrap' },
    avatarNode(chat, chatTitle(chat), 'lg'),
    networkBadge(chat, { size: 12 }),
  );
  avatarWrap.replaceWith(fresh);
  fresh.id = 'thread-avatar';

  // Beeper relabels these actions to match the chat's current state.
  const mute = $('#btn-mute');
  mute.textContent = chat.isMuted ? '🔕' : '🔔';
  mute.dataset.tip = chat.isMuted ? 'Unmute notifications' : 'Mute notifications';
  mute.classList.toggle('is-on', Boolean(chat.isMuted));

  const pin = $('#btn-pin');
  pin.dataset.tip = isPinned(chat) ? 'Unpin from top' : 'Pin to top';
  pin.classList.toggle('is-on', isPinned(chat));

  const archive = $('#btn-archive');
  archive.dataset.tip = isArchived(chat) ? 'Move back to inbox' : 'Archive chat';
  archive.classList.toggle('is-on', isArchived(chat));

  const refresh = $('#btn-refresh');
  renderRefreshButton(chat, refresh);

  const composer = $('#composer');
  if (composer) composer.placeholder = composerPlaceholder(chat);
}

/**
 * The refresh button's busy state, and nothing else.
 *
 * Split out because a job event arrives several times a second, and the obvious
 * way to react is to call renderHeader - which replaces the thread avatar, and
 * would then repaint that image from initials on every progress event. Updating
 * one button's class costs nothing and touches nothing else.
 *
 * It also has to run on *every* change, not only when a job ends. Opening a
 * chat starts a sync of its own, so a refresh pressed while that is still
 * running is served afterwards: the first job finishing cleared the busy state,
 * and without this the button would sit idle while the refresh it asked for was
 * still running.
 */
function renderRefreshButton(chat = currentChat, button) {
  const btn = button || $('#btn-refresh');
  if (!btn || !chat) return;
  const busy = state.syncingChats.has(chat.id);
  btn.classList.toggle('is-busy', busy);
  btn.dataset.tip = busy ? 'Re-syncing in the background' : 'Re-sync this chat from Beeper';
}

/**
 * Put fresh contact information for the people in a chat into place.
 *
 * Refreshing a conversation used to re-read the messages and nothing else. The
 * people in it are part of it too: somebody who has changed their name or
 * their picture is still in the conversation, and the messages keep the name
 * they had when they were written.
 *
 * The chat record Beeper sends carries the participants, so one fetch covers
 * all of it.
 *
 * Returns what the refresh found, so the caller can say it out loud: who was
 * renamed, and who Beeper cannot name at all.
 */
async function applyContactInfo(chatID, fresh) {
  if (!chatID || !fresh) return null;

  // The sidebar's row for this chat and the open thread each hold a copy of
  // the chat record. Both are updated, or the chat would carry its old name
  // in the list and its new one in the header.
  const known = state.chats.get(chatID);
  if (known) state.chats.set(chatID, mergeChatInfo(known, fresh));
  if (currentChat?.id === chatID) {
    currentChat = mergeChatInfo(currentChat, fresh);
    renderHeader();
  }

  // The names on the messages we hold are the names people had when they
  // wrote them. Somebody who has since changed their name should show the new
  // one, so the conversation is brought into line with the people in it.
  const participants = fresh.participants?.items || [];
  const names = nameMap(participants);
  const held = state.messages.get(chatID) || [];
  const report = contactReport(participants, held, names);

  let written = 0;
  if (names.size) {
    const { renamed } = applyNames(held, names);
    if (renamed.length) {
      // Upserting announces them once, and the thread rebuilds because the
      // sender's name is part of what it draws.
      upsertMessages(chatID, renamed);
    }
    // The store holds every message in the chat, not just the page on screen,
    // so the rename is finished there. Without this the old names come back
    // the next time the app starts.
    //
    // You are left out of it. Your own messages are not renamed on screen
    // either, and the store has to agree with the screen or the two say
    // different things about the same message.
    const storeNames = nameMap(participants, { skipSelf: true });
    const res = await call(() => api.history.renameSenders(chatID, Object.fromEntries(storeNames)), {
      context: 'contact names',
      fallback: null,
    });
    written = res?.written || 0;
  }

  renderChats();
  return { report, written };
}

/**
 * Ask the main process to bring this chat fully up to date.
 *
 * Deliberately not awaited into anything the user waits on. The walk is the
 * slow part - a chat with thousands of messages is hundreds of pages - and it
 * runs in the main process, out of the renderer's way. What comes back is only
 * whether the chat was queued, and the progress panel is how it is watched.
 */
async function refreshThisChat() {
  const chat = currentChat;
  if (!chat) return;
  state.syncingChats.add(chat.id);
  renderHeader();

  const res = await call(() => api.history.refresh(chat.id), { context: 'refresh', fallback: null });
  if (!res?.queued) {
    // Already running or already queued: the button is doing what was asked.
    toast('Already syncing this chat', 'success', 1600);
  }

  // The people in the chat are part of the conversation, and a refresh is the
  // moment to check them. This is a separate request from the message walk
  // and runs whether or not the walk was already running.
  const fresh = await call(() => api.chats.get(chat.id), { context: 'contact info', fallback: null });
  const outcome = await applyContactInfo(chat.id, fresh);

  // Say what came of it.
  //
  // A refresh that changed nothing used to look exactly like a refresh that
  // was broken, because neither of them said anything. Most of the time
  // nothing has changed: the people in a chat keep the names they had. And
  // when there is no name to be had - a Google Voice contact Beeper knows
  // only by a number - that is worth saying too, because it is the answer
  // rather than a failure.
  if (outcome) {
    toast(contactRefreshMessage(outcome.report, outcome.written), 'info', 4200);
  }

  renderRefreshButton();
  renderJobs();
}

/**
 * The composer's placeholder: who the message is going to.
 *
 * Just the name. It used to read "Message Beeper Updates on Beeper (Matrix)",
 * which repeated information already in the header two rows above and made
 * the single-line box long enough to look truncated on a narrow window. A note
 * chat has no addressee, so it keeps its own wording.
 */
export function composerPlaceholder(chat) {
  if (isNoteToSelf(chat)) return 'Write a note…';
  const title = String(chat?.title || '').trim();
  return title || 'Write a message…';
}

// ---------------------------------------------------------------------------
// Files from the clipboard and from a drag
// ---------------------------------------------------------------------------

// Enough for a full-resolution screenshot, small enough that a stray 200 MB
// clipboard payload cannot wedge the upload.
const PASTE_LIMIT = 25 * 1024 * 1024;

// A dropped file is one the user picked out of a folder, so it is allowed to
// be much bigger than a clipboard payload. A video is the usual case.
const DROP_LIMIT = 100 * 1024 * 1024;

const PASTE_EXT = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/bmp': 'bmp',
  'image/svg+xml': 'svg',
};

/** Clipboard images arrive nameless, so give the upload one it can be labelled by. */
export function pasteImageName(mimeType, index) {
  return `pasted-image-${index + 1}.${PASTE_EXT[mimeType] || 'png'}`;
}

/**
 * The files in a clipboard or drag payload.
 *
 * The items list first, because that is the only way to see a clipboard file
 * that has no name - a screenshot arrives with neither a name nor a path. The
 * files list second, for a drop, where the two hold the same thing and the
 * files list is the easier of the two to read.
 */
export function payloadFiles(dataTransfer) {
  const fromItems = Array.from(dataTransfer?.items || [])
    .filter((item) => item.kind === 'file')
    .map((item) => item.getAsFile?.())
    .filter(Boolean);
  if (fromItems.length) return fromItems;
  return Array.from(dataTransfer?.files || []);
}

/**
 * Whether the payload carries a file at all. Called synchronously from the
 * drag handler, because preventDefault has to happen during the event - by the
 * time an async read has finished the browser has already done its default.
 */
export function hasFileItem(dataTransfer) {
  // The types list is the reliable signal, and it is the only one that works
  // during a drag. While the pointer is still over the window the browser
  // keeps the payload in protected mode: getAsFile can come back empty and
  // the files list is empty as well. What the browser does say, from the
  // first dragover onwards, is that this drag carries files.
  const types = Array.from(dataTransfer?.types || []).map((t) => String(t).toLowerCase());
  if (types.includes('files')) return true;
  return payloadFiles(dataTransfer).length > 0;
}

/**
 * The name an uploaded file should carry.
 *
 * A file that arrives with a name keeps it - a dropped "holiday.jpg" is
 * holiday.jpg. A clipboard screenshot arrives with no name at all, so one is
 * made from its mime type, which is all a screenshot can be described by.
 */
export function attachFileName(file, index) {
  const name = String(file?.name || '').trim();
  if (name) return name;
  const type = String(file?.type || '').trim().toLowerCase();
  if (type.startsWith('image/')) return pasteImageName(type, index);
  const ext = type.split('/')[1] || 'bin';
  return `pasted-file-${index + 1}.${ext.replace(/[^a-z0-9]+/g, '') || 'bin'}`;
}

/**
 * Read files out of a payload, ready to upload.
 *
 * Returns { uploads, rejected } rather than throwing or silently truncating:
 * a file that is too big has to be *told* about, because from the user's side
 * nothing happened is indistinguishable from the paste not working.
 */
export async function filesToUpload(files, limit) {
  const uploads = [];
  const rejected = [];

  for (const file of files || []) {
    if (!file) continue;
    const name = attachFileName(file, uploads.length);
    if (file.size > limit) {
      rejected.push({ fileName: name, bytes: file.size });
      continue;
    }
    uploads.push({
      data: new Uint8Array(await file.arrayBuffer()),
      mimeType: file.type || '',
      fileName: name,
    });
  }

  return { uploads, rejected };
}

/**
 * A pasted screenshot is a picture, not a document, and a clip is neither.
 * Labelling either as a document is a small lie on the chip the sender is
 * looking at while deciding what they just attached.
 */
export function attachmentIcon(attachment) {
  const kind = mediaKind(attachment);
  if (kind === 'image') return '\u{1F5BC}';
  if (kind === 'video') return '\u{1F3AC}';
  return '\u{1F4CE}';
}

/**
 * The read receipt under one of our messages, or '' when nobody else has read
 * it yet.
 *
 * Per message rather than one line for the whole thread: "seen at" on its own
 * could only ever say when the *newest* message was read, which leaves a
 * message that was read hours earlier looking unread. Each bubble carries its
 * own answer, so the receipts read as a fact about that message.
 *
 * **The receipt is somebody else's read, not your own.** Beeper's `seen` map
 * names every account that has read the message, and on a message of yours it
 * names *you* first, with the time your own window marked the conversation
 * read - a second or two after you hit send. That is not a delivery: taking
 * it as one put a time on the screen that said "read" about a message the other
 * person had not read at all.
 *
 * A reaction record has a `seen` of its own and is newer than the message it
 * belongs to, but it is not a message - `renderableFrom` keeps it out of here.
 */
export function seenIndicatorText(message, chat = currentChat) {
  if (!message?.isSender) return '';
  const when = deliveryTime(message, selfReaderIds(chat, message));
  return deliveryText(when, message?.timestamp);
}

/**
 * When this message of yours was read by somebody else, or null.
 *
 * The title of the receipt says the same thing in full.
 */
export function deliveryTimeOf(message, chat = currentChat) {
  if (!message?.isSender) return null;
  return deliveryTime(message, selfReaderIds(chat, message));
}

/** True when this message needs a meta row of its own to carry the receipt. */
function hasSeenIndicator(message) {
  return Boolean(seenIndicatorText(message));
}

function chatSubtitle(chat) {
  const parts = [];
  parts.push(chat.network || chat.accountID || 'Beeper');
  if (chat.type === 'group') {
    const total = chat.participants?.total;
    parts.push(total ? `${total} members` : 'Group');
  } else {
    const other = chat.participants?.items?.find((p) => !p.isSelf);
    if (other?.phoneNumber) parts.push(other.phoneNumber);
  }
  if (chat.isReadOnly) parts.push('read-only');
  if (chat.messageExpirySeconds) parts.push(`disappearing (${chat.messageExpirySeconds}s)`);
  return parts.filter(Boolean).join(' · ');
}

async function togglePin() {
  if (!currentChat) return;
  const chat = currentChat;
  const pinning = !isPinned(chat);

  // Record the choice locally first, so the button and the list move on the
  // click rather than after a round trip that Beeper may not honour anyway.
  setPinned(chat.id, pinning);
  renderHeader();
  renderChats();

  await api.settings.set({ pinnedChats: pinMap() }).catch(() => {});

  // Still tell Beeper, so that if isPinned ever starts working the two agree.
  // Its answer is deliberately not merged: the response carries the value from
  // before the change, so trusting it would undo the pin the user just made.
  await call(() => api.chats.patch(chat.id, { isPinned: pinning }), { context: 'pin' });

  toast(pinning ? 'Pinned to top' : 'Unpinned', 'success', 1600);
}

async function patchChat(patch) {
  if (!currentChat) return;
  const updated = await call(() => api.chats.patch(currentChat.id, patch), { context: 'chat update' });
  if (updated) {
    currentChat = { ...currentChat, ...updated };
    state.chats.set(currentChat.id, { ...state.chats.get(currentChat.id), ...updated });
    renderHeader();
    renderChats();
    toast('Chat updated', 'success', 1600);
  }
}

async function archiveActive() {
  if (!currentChat) return;
  // The header button is a toggle: its label promises "Move back to inbox" once
  // the chat is archived, so it has to actually unarchive.
  const archiving = !isArchived(currentChat);
  const result = await setArchived(currentChat, archiving);
  if (!result.ok) return;

  currentChat = { ...currentChat, isArchived: archiving };

  if (archiving) {
    toast(
      result.localOnly ? 'Archived in this app only - Beeper still lists it' : 'Chat archived',
      result.localOnly ? 'info' : 'success',
      result.localOnly ? 3600 : 1800,
    );
    closeThread();
  } else {
    toast('Moved back to inbox', 'success', 1800);
    renderHeader();
  }
  renderChats();
}

async function markActiveUnread() {
  if (!currentChat) return;
  await call(() => api.chats.markUnread(currentChat.id), { context: 'mark unread' });
  state.chats.set(currentChat.id, { ...currentChat, unreadCount: Math.max(1, currentChat.unreadCount || 0) });
  toast('Marked as unread', 'success', 1600);
  closeThread();
}

/**
 * Mark the open chat read.
 *
 * The gate is the chat's unread count, because that is the number the sidebar
 * badge and the app icon are drawn from, and because it is the only unread
 * signal this app has.
 *
 * It used to be the newest message's `isUnread` flag, and that field does not
 * exist. Measured against the live account, Beeper's message objects are id,
 * chatID, accountID, senderID, senderName, timestamp, sortKey, type, text,
 * isSender, isDeleted and mentions - and the local store keeps exactly those.
 * A gate on a field that is never there never passes, so opening a chat never
 * marked it read: the badge stayed on, and the server still counted the chat
 * as unread afterwards.
 *
 * The whole chat is marked, with no message id. A read receipt is a position
 * in the conversation, and this app does not always have the newest message
 * to point at - the local store can be behind the server, and
 * `GET /v1/chats/{chatID}` does not carry a preview at all. Omitting the id
 * is what `POST /v1/chats/{chatID}/read` means by marking the whole chat, and
 * it is the call the mark-all-read button already makes.
 */
async function markRead() {
  const chat = currentChat;
  if (!chat) return;
  if (state.settings.markReadOnOpen === false) return;

  // The sidebar draws the badge from state.chats, so that is the number this
  // has to agree with.
  const summary = state.chats.get(chat.id) || chat;
  if (!chatIsUnread(summary)) return;

  // markRead runs on every re-render, so a chat Beeper refuses to mark read
  // (a 500 from a bridge, a deleted chat) would otherwise retry forever and
  // bury the thread under identical error toasts.
  const key = chat.id;
  const failedAt = failedMarks.get(key);
  if (failedAt && Date.now() - failedAt < MARK_RETRY_AFTER) return;

  // One call per chat at a time. Typing asks this question on every
  // keystroke, and the count stays where it is until the call comes back.
  if (marksInFlight.has(key)) return;
  marksInFlight.add(key);

  let result;
  try {
    result = await callOk(() => api.chats.markRead(chat.id), { context: 'mark read' });
  } finally {
    marksInFlight.delete(key);
  }
  if (result === FAILED) {
    failedMarks.set(key, Date.now());
    return;
  }

  // Both copies have to agree. The badge and the app icon are drawn from
  // state.chats, and the thread header reads currentChat - and "mark as
  // unread" reads that one to put the count back, so a chat that says
  // "2 unread" in one place and "read" in the other is worse than either.
  state.chats.set(chat.id, { ...summary, unreadCount: 0 });
  currentChat = { ...currentChat, unreadCount: 0 };
  renderChats();
}

/**
 * Typing in the open chat counts as having read it.
 *
 * The render path marks a thread read only when the document has focus at the
 * moment it runs, and the return path covers the window coming back. Typing
 * is the third thing that says the user is looking at this chat: they have it
 * open, they are answering in it, and a message that arrived in it is on the
 * screen in front of them.
 *
 * It is also the only thing that clears a badge which should not be there. A
 * message that arrives while the window has focus is marked read, and then
 * the sidebar is refreshed from the server - and the server's answer can
 * still carry the old count, because the mark had not reached it when the
 * refresh was issued. The badge comes back on a chat that is open, and
 * nothing else asks again.
 *
 * Returns whether a mark was actually attempted, so a caller can tell "there
 * was nothing to read" from "it was marked read".
 */
export function markReadOnTyping() {
  const chat = currentChat;

  const should = shouldMarkOnTyping({
    hasOpenChat: Boolean(chat),
    chatUnread: chatIsUnread(chat ? state.chats.get(chat.id) || chat : null),
    markReadEnabled: state.settings.markReadOnOpen !== false,
  });
  if (!should) return false;

  // Not awaited: this runs from an input handler, and markRead() has its own
  // retry backoff, its own in-flight guard and its own optimistic state
  // update.
  markRead();
  return true;
}

/**
 * Coming back to the window counts as having read what is on screen.
 *
 * renderMessages() only marks the thread read when the document has focus at the
 * moment it runs, so a message that arrived while the window was in the
 * background was rendered with focus false and declined - and nothing afterwards
 * re-rendered, so nothing re-asked. The window coming back to the front is the
 * moment the answer changes.
 *
 * Returns whether a mark was actually attempted, so a caller can tell "there was
 * nothing to read" from "it was marked read".
 */
export function markReadOnReturn() {
  const chat = currentChat;

  const should = shouldMarkOnReturn({
    windowFocused: document.hasFocus(),
    windowVisible: document.visibilityState === 'visible',
    hasOpenChat: Boolean(chat),
    chatUnread: chatIsUnread(chat ? state.chats.get(chat.id) || chat : null),
    markReadEnabled: state.settings.markReadOnOpen !== false,
  });
  if (!should) return false;

  // Not awaited: the caller is a focus handler, and markRead() has its own
  // retry backoff and its own optimistic state update.
  markRead();
  return true;
}

// ---------------------------------------------------------------------------
// Rendering messages
// ---------------------------------------------------------------------------

/**
 * The rows to draw: the whole conversation, and the window of it.
 *
 * A reader at the bottom is following the newest messages, so the window
 * follows them too. Anywhere else the window is worked out from the rows the
 * reader can see, so it keeps the room above and below them that the rule
 * asks for, and it is moved when the reader scrolls or is put on a message.
 */
function drawnWindow() {
  const all = renderableMessages(state.activeChatID);
  const total = all.length;
  const set = windowSet;
  windowSet = false;
  if (atBottom && !placed) {
    drawn = { start: Math.max(0, total - (WINDOW_ABOVE + WINDOW_BELOW)), end: total };
  } else {
    // The window stays on the messages it was on. A message arriving in front
    // of it pushes every index along, and a message arriving in the middle of
    // it pushes the rows after it along, so both edges are found by id rather
    // than by the number they had. Without this the window would still cover
    // the right number of rows, and they would be the wrong ones: the
    // reader's own messages would drop off the screen the moment a page
    // landed, and the newest message would drop off the end of the window the
    // moment anything landed in the middle of the conversation.
    if (drawnFrom) {
      const at = all.findIndex((m) => m.id === drawnFrom);
      if (at >= 0) drawn.start = at;
    }
    if (drawnTo) {
      const at = all.findIndex((m) => m.id === drawnTo);
      if (at >= 0) drawn.end = at + 1;
    }
    // The window cannot reach past the end of the conversation, and a window
    // with nothing in it has no place to keep, so it falls back to the newest
    // messages: the reader is somewhere, and these are the rows that are
    // certainly there.
    if (drawn.end > total) drawn = { start: Math.min(drawn.start, total), end: total };
    if (drawn.end <= drawn.start) {
      drawn = { start: Math.max(0, total - (WINDOW_ABOVE + WINDOW_BELOW)), end: total };
    }
    // The window is the rule worked out from the reader: the rows above them
    // and the rows below. It is worked out again on every draw, because a
    // window that is the wrong size leaves the reader with no room below them
    // and their place cannot be kept, and because the conversation grows while
    // they read: a window that does not reach the end of it never draws the
    // messages that came after it.
    //
    // Not straight after the window has been moved or put on a message,
    // though. The rows on the screen are still the ones the window was on
    // before, and the window would be pulled straight back to them.
    const visible = visibleRange();
    if (visible && !set && !placed) {
      const wanted = windowRange(total, visible.first, visible.last);
      // The window never gives up a row it had. A message that lands in the
      // middle of the conversation pushes the rows after it along, and a
      // window worked out again from the reader's rows alone would take the
      // rows below them off the screen.
      drawn = {
        start: Math.min(drawn.start, wanted.start),
        end: Math.max(drawn.end, wanted.end),
      };
    }
  }
  drawnFrom = all[drawn.start]?.id || null;
  drawnTo = all[drawn.end - 1]?.id || null;
  return { all, messages: all.slice(drawn.start, drawn.end) };
}

/**
 * Put the drawn window on a message, so a message the store holds but the
 * window does not cover can be drawn.
 *
 * The window is what is drawn, so a message outside it is not on the screen
 * however much the store holds it. A search hit further back than the
 * window is the case: the reader cannot be put on a row that is not there.
 *
 * The message is named by its id, or by the time it was sent when the id is
 * not known yet.
 */
export function drawWindowOn(messageID, ts) {
  const all = renderableMessages(state.activeChatID);
  if (!all.length) return false;
  let at = -1;
  if (messageID) at = all.findIndex((m) => m.id === messageID);
  if (at < 0 && ts !== undefined && ts !== null) {
    at = all.findIndex((m) => millisOf(m.timestamp) >= ts);
  }
  // A message the conversation does not hold is not reached. Falling back to
  // the newest message would be a lie: a caller told the window reached a
  // message it never reached would take the reader somewhere they did not
  // ask to be.
  if (at < 0) return false;
  drawn = windowRange(all.length, at, at);
  // The messages the window starts and ends at, not the one it was put on:
  // the window follows its own edges when messages arrive around it.
  drawnFrom = all[drawn.start]?.id || null;
  drawnTo = all[drawn.end - 1]?.id || null;
  // The window has been put on a message, so the next draw uses it as it is
  // rather than working it out from the rows that are on the screen now.
  windowSet = true;
  // The reader has been put on a message, not on the newest one. The window
  // stays there until the reader scrolls.
  placed = true;
  atBottom = false;
  return true;
}

export function renderAll() {
  const listEl = $('#message-list');
  const stick = atBottom;
  // A redraw replaces every row, so the reader's place has to be remembered
  // before it and put back after it. Someone reading further up is not
  // asking to be moved.
  const anchor = stick ? null : currentViewportAnchor();
  // The window is worked out before the list is emptied, because it is
  // worked out from the rows the reader can see.
  const { all, messages } = drawnWindow();
  clear(listEl);
  renderedNodes.clear();

  // Anything above the drawn window is reachable by scrolling, whether it is
  // in memory or still in the store.
  if (drawn.start > 0 || hasMore) {
    listEl.append(
      el('div', {
        class: 'search-loading',
        text: 'Scroll up for earlier messages',
      }),
    );
  }

  if (!messages.length) {
    listEl.append(el('div', { class: 'empty-note', text: 'No messages here yet.' }));
  } else {
    let lastDay = null;
    let previous = null;
    // One claim per attachment per pass; see the note above imageCache.
    resetImageClaims();
    // The map of ids to messages that the quotes are built from, built once
    // for this draw and shared by every row on screen.
    const lookups = new Map();
    for (const message of messages) {
      const day = dayKey(message.timestamp);
      if (day !== lastDay) {
        listEl.append(el('div', { class: 'day-divider', text: dayLabel(message.timestamp) }));
        lastDay = day;
        previous = null;
      }
      const node = messageNode(message, previous, lookups);
      renderedNodes.set(message.id, node);
      listEl.append(node);
      previous = message;
    }

    // The thread rebuilds itself, so the search marks have to be put back.
    applyThreadSearchHighlights();

    if (stick) scrollToBottom();
    else restoreViewportAnchor(anchor);
  }
  // The thread has just been drawn, so the signature says what is on
  // screen. Leaving it stale made the next event that changed nothing
  // visible rebuild the whole thread again, which detaches every image in
  // it and restarts an animated GIF.
  lastThreadSignature = threadSignature(messages);
}

/**
 * Move the "being edited" marker to one message, without drawing the thread
 * again.
 *
 * Drawing the thread again detaches every image in it, which restarts an
 * animated GIF, and it throws away where the reader was. The marker is the
 * only thing that changes when the arrow steps, so it is moved on its own.
 *
 * The class belongs on the wrap inside the row: that is what the stylesheet
 * outlines and what `messageNode` puts it on. Every other row is cleared, so
 * stepping moves the marker rather than leaving two of them behind.
 */
export function markEditing(messageID) {
  for (const [id, row] of renderedNodes) {
    const wrap = row.querySelector('.msg-bubble-wrap');
    if (!wrap) continue;
    if (id === messageID) wrap.classList.add('is-editing');
    else wrap.classList.remove('is-editing');
  }
  // The drawn thread now says what the state says, so the signature has to
  // say it too. Otherwise the next event that changes nothing visible - a
  // typing indicator, a read receipt - computes a different signature,
  // rebuilds the whole thread, and restarts the GIFs all over again: the
  // same bug through a different door.
  lastThreadSignature = threadSignature(drawnWindow().messages);
}

/**
 * Mark the message the up arrow could not edit, and say why in the thread.
 *
 * The same shape as the "being edited" marker, for the same reason: the
 * thread is not drawn again, because drawing it detaches every image in it
 * and restarts an animated GIF. The marker moves on its own.
 *
 * It is a different class from the editing one on purpose. A message that is
 * being edited is in the composer; a message that cannot be edited is only
 * being pointed at, and the reader must not mistake one for the other.
 */
export function markNotEditable(messageID) {
  // The state is the record of what is marked, so the thread is drawn again
  // with the mark on it and stays drawn with it.
  state.notEditable = messageID || null;
  for (const [id, row] of renderedNodes) {
    const wrap = row.querySelector('.msg-bubble-wrap');
    if (!wrap) continue;
    if (id === messageID) wrap.classList.add('is-not-editable');
    else wrap.classList.remove('is-not-editable');
  }
  lastThreadSignature = threadSignature(drawnWindow().messages);
}

// The message a reply quotes, as the quote on screen is built from it. One map
// of the conversation per chat per call: a find() per reply would cost
// O(drawn x conversation) on every event, and this task exists to make each
// event cheap.
function quotedSignature(message, lookups) {
  if (!message.linkedMessageID) return '';
  const list = state.messages.get(message.chatID) || [];
  let byID = lookups.get(message.chatID);
  if (!byID) {
    byID = new Map(list.map((m) => [m.id, m]));
    lookups.set(message.chatID, byID);
  }
  const original = byID.get(message.linkedMessageID);
  return original ? [original.text || '', original.type || '', original.senderName || ''].join('~') : '';
}

/**
 * Everything about the thread that changes what is drawn, as one string.
 *
 * If this is unchanged, the next render would produce the same rows in the same
 * order, so the rebuild can be skipped. It has to cover every field messageNode
 * reads, or the thread quietly stops updating; erring towards including too
 * much only costs a rebuild, while leaving something out costs correctness.
 */
export function threadSignature(messages) {
  const parts = [
    state.activeChatID || '',
    currentChat?.type || '',
    state.editing || '',
    state.notEditable || '',
    String(atBottom),
    // The scroll-up hint is drawn above the rows when there is more behind
    // them, and it is not one of those rows: signing the rows alone left it
    // out. The store can learn that there is more behind the conversation
    // while the rows on screen stay the same ones, and the hint has to
    // appear anyway, so what it depends on is signed here too.
    drawn.start > 0 || hasMore ? 'hint' : '',
  ];
  // The ids that are me, worked out once for the whole thread.
  const self = selfReaderIds(currentChat, null);
  // The messages the drawn rows quote, looked up once per chat per call.
  const lookups = new Map();
  for (const m of messages) {
    parts.push([
      m.id,
      m.isSender ? 1 : 0,
      m.accountID || '',
      m.senderID || '',
      m.senderName || '',
      m.isDeleted ? 1 : 0,
      // The state, not the field: the bridge's receipt is an object, and two
      // different receipts would sign the thread the same way.
      sendState(m),
      m.text || '',
      m.type || '',
      m.timestamp || '',
      m.editedTimestamp || '',
      m.linkedMessageID || '',
      // The read receipt is drawn on the message itself now, so a receipt is a
      // change the thread actually draws - and therefore has to be in here or
      // the rebuild that would draw it gets skipped.
      //
      // It is the *other* person's read time that is drawn, so that is what
      // the signature carries: your own read time changes on every message
      // you send, and watching that would rebuild the thread for nothing.
      deliveryTime(m, self) || '',
      (m.attachments || [])
        .map((a) => `${a.id || a.fileName || ''}:${a.fileSize || 0}:${a.mimeType || ''}`)
        .join(','),
      (m.reactions || [])
        .map((r) => `${r.key ?? r.reactionKey}:${r.count ?? (r.userIDs || []).length}:${r.isSelf ? 1 : 0}`)
        .join(','),
      (m.links || []).map((l) => l.url || l.title || '').join(','),
      isMessageHidden(m.id) ? 'h' : '',
      isMessageDeleted(m.id) ? 'd' : '',
      // The quote on a reply is built from the message it quotes, and that
      // message is usually older than the window, so what the quote shows
      // has to be signed here as well.
      quotedSignature(m, lookups),
    ].join('~'));
  }
  return parts.join('|');
}

export function onMessageUpserted() {
  // Deleting the last message in a chat is a real state to draw: the list has
  // to be cleared, not left showing what was just removed. So the empty case
  // falls through to the rebuild below, and only a closed thread is ignored.
  if (!state.activeChatID) return;
  const { all, messages } = drawnWindow();

  // Almost every incoming event changes nothing the thread shows. A typing
  // indicator, a read receipt or a presence update re-renders the same bubbles
  // in the same order, and a rebuild detaches every image in the list. An
  // animated GIF loses its playback the moment it leaves the document, so on a
  // busy chat the file was restarted several times a second and never appeared
  // to move - while an identical-looking rebuild was also thrown away.
  //
  // Reusing the <img> elements is not enough on its own: they still have to be
  // detached and reattached to be reused. Skipping the rebuild that changes
  // nothing is what actually keeps a GIF playing.
  //
  // Deleting a message changes the set itself, so a deleted message drops out of
  // the list and the signature changes with it. That is the rebuild this relies
  // on: there is no tombstone left behind to re-render.
  //
  // The signature covers the rows that are drawn, not the whole conversation:
  // a change to a message nobody can see has nothing to redraw, and signing
  // every message made each event a reason to rebuild the thread.
  const signature = threadSignature(messages);
  if (signature === lastThreadSignature) return;
  lastThreadSignature = signature;

  const listEl = $('#message-list');
  const stick = atBottom;
  // The reader's place is kept across the rebuild below. A message that
  // arrives while somebody is reading further up must not move them, and the
  // rebuild changes the height of everything above the viewport whenever the
  // scroll-up hint appears or goes.
  const anchor = stick ? null : currentViewportAnchor();
  const rebuilt = [];
  // One claim per attachment per pass; see the note above imageCache.
  resetImageClaims();

  // The same hint renderAll draws. It used to be missing here, so the hint
  // vanished the first time a page was loaded and the content above the
  // reader shifted under them every time the thread redrew.
  if (drawn.start > 0 || hasMore) {
    rebuilt.push(el('div', { class: 'search-loading', text: 'Scroll up for earlier messages' }));
  }

  let previous = null;
  // The map of ids to messages that the quotes are built from, built once for
  // this rebuild and shared by every row on screen.
  const lookups = new Map();
  for (const message of messages) {
    const day = dayKey(message.timestamp);
    if (!previous || day !== dayKey(previous.timestamp)) {
      rebuilt.push(el('div', { class: 'day-divider', text: dayLabel(message.timestamp) }));
      previous = null;
    }
    rebuilt.push(messageNode(message, previous, lookups));
    previous = message;
  }

  clear(listEl);
  renderedNodes.clear();
  for (const node of rebuilt) {
    listEl.append(node);
    if (node.dataset?.messageId) renderedNodes.set(node.dataset.messageId, node);
  }
  // Every message here was deleted on this device. Say so, so an empty thread
  // reads as a choice rather than as a chat that failed to load.
  if (!messages.length) {
    listEl.append(el('div', { class: 'empty-note', text: 'No messages here yet.' }));
  }

  // The list was just replaced, so the search marks have to be put back.
  // This rebuild is separate from renderAll, and a message arriving during a
  // search comes through here: without this, the first new message wiped
  // every mark on screen.
  applyThreadSearchHighlights();

  if (stick) scrollToBottom();
  else restoreViewportAnchor(anchor);
  if (window.document.hasFocus() && window.document.visibilityState === 'visible') markRead();
}

function dayKey(value) {
  const date = parseTs(value);
  return date ? date.toDateString() : '';
}

export function messageNode(message, previous, lookups) {
  const isOut = Boolean(message.isSender);
  const selfID = selfUserIDFor(message.accountID);
  // In a 1:1 chat the avatar already identifies the other person, so Beeper
  // does not repeat the sender name above every bubble.
  const isSingle = currentChat?.type === 'single';
  const sameAuthor = previous && previous.senderID === message.senderID;

  const isFirst = !sameAuthor;
  const isLast = true; // recomputed implicitly on the next node

  const bubbleWrap = el('div', { class: 'msg-bubble-wrap' });

  if (!isOut && isFirst && !isSingle) {
    bubbleWrap.append(
      el('div', {
        class: 'msg-author',
        text: message.senderName || message.senderID || 'Unknown',
      }),
    );
  }

  // The message being edited is marked, not replaced. The text being
  // changed is in the composer, and the bubble keeps showing what it says.
  if (state.editing === message.id) bubbleWrap.classList.add('is-editing');
  // The message the up arrow could not edit. Marked for the same reason and
  // in a different colour, because it is being pointed at rather than edited.
  if (state.notEditable === message.id) bubbleWrap.classList.add('is-not-editable');

  if (message.linkedMessageID) bubbleWrap.append(replyQuoteNode(message, lookups));

  // Folded away on this device: the arrow opens it again.
  if (isMessageHidden(message.id)) {
    bubbleWrap.append(collapsedNode(message));
    return wrapMessageRow(message, isOut, isFirst, isLast, bubbleWrap);
  }

  const bubble = el('div', { class: 'msg-bubble' });

  if (message.attachments?.length) bubble.append(attachmentsNode(message));

  const inner = el('div', { class: 'bubble-inner' });

  // The bridge writes a failed attachment into the message text. It is taken
  // off and shown as what it is, so the words are the sender's and the
  // missing file is called a missing file.
  const body = splitBridgePlaceholder(message.text);

  if (!message.isDeleted && body.text) {
    const words = el('div', { class: 'bubble-text', html: renderRichText(body.text) });
    if (body.missing) {
      // The notice is above the words, not beside them.
      //
      // The bubble is a row of text and timestamp, so a notice in that row
      // is a third item in it: the words get squeezed into a narrow column
      // down the side of the bubble, next to the notice, instead of reading
      // as a message with a line about it above.
      const stack = el('div', { class: 'bubble-stack' });
      stack.append(missingAttachmentNode());
      stack.append(words);
      inner.append(stack);
    } else {
      inner.append(words);
    }
  } else if (message.isDeleted) {
    inner.append(el('div', { class: 'bubble-text muted', text: 'This message was deleted' }));
  } else if (body.missing) {
    inner.append(el('div', { class: 'bubble-stack' }, missingAttachmentNode()));
  } else if (!message.attachments?.length) {
    inner.append(
      el('div', { class: 'bubble-text muted', text: message.type ? `[${message.type.toLowerCase()}]` : '' }),
    );
  }

  // Beeper tucks the timestamp inside the bubble at the trailing edge.
  inner.append(
    el('span', {
      class: 'bubble-time',
      text: messageTime(message.timestamp),
      title: fullTime(message.timestamp),
    }),
  );
  bubble.append(inner);

  if (message.reactions?.length) bubble.append(reactionsNode(message, selfID));

  bubbleWrap.append(bubble);

  if (message.editedTimestamp || (message.isSender && message.sendStatus)
    || message.links?.length || hasSeenIndicator(message)) {
    bubbleWrap.append(metaNode(message));
  }

  return wrapMessageRow(message, isOut, isFirst, isLast, bubbleWrap);
}

/**
 * The outer row: avatar, bubble column, and the hover action buttons.
 *
 * The trash here is deliberately the *local* delete. Deleting on Beeper means
 * everyone else sees it go, which is too much to attach to a hover; that one
 * lives in the context menu, where it is asked for by name.
 */
function wrapMessageRow(message, isOut, isFirst, isLast, bubbleWrap) {
  const actions = el('div', { class: 'msg-hover-actions' });
  actions.append(
    el('button', {
      class: 'icon-btn tiny-btn',
      title: 'React',
      text: '😊',
      onClick: (event) => {
        event.stopPropagation();
        openEmojiPicker(event.currentTarget, (emoji) => toggleReaction(message, emoji));
      },
    }),
  );

  // A folded message already carries its own arrow back, so it does not get a
  // Hide button too - two controls for one state is how they drift apart.
  if (!isMessageHidden(message.id)) {
    actions.append(
      el('button', {
        class: 'icon-btn tiny-btn',
        title: 'Hide message',
        text: '👁',
        onClick: (event) => {
          event.stopPropagation();
          setLocalHidden(message, true);
        },
      }),
    );
  }

  // The trash on hover is the *local* delete, on every message. It only hides
  // the message in this app, and Clear list in settings brings them all back.
  // Deleting on Beeper, which everyone else sees, stays in the context menu
  // where it is a deliberate choice rather than a stray click.
  actions.append(
    el('button', {
      class: 'icon-btn tiny-btn',
      title: 'Delete on this device',
      text: '🗑',
      onClick: (event) => {
        event.stopPropagation();
        deleteOnThisDevice(message);
      },
    }),
  );

  actions.append(
    el('button', {
      class: 'icon-btn tiny-btn',
      title: 'More',
      text: '⋯',
      onClick: (event) => {
        event.stopPropagation();
        openMessageMenu(event.currentTarget, message);
      },
    }),
  );

  return el(
    'div',
    {
      class: `msg ${isOut ? 'is-out' : 'is-in'}${isFirst ? ' is-first' : ''}${isLast ? ' is-last' : ''}`,
      dataset: { messageId: message.id, chatId: message.chatID },
    },
    !isOut ? messageAvatar(message) : null,
    bubbleWrap,
    actions,
  );
}

/**
 * A folded-away message: one line with an arrow to open it again.
 *
 * The summary is the message's own first line rather than a word like
 * "hidden", so a folded thread still reads as a conversation.
 */
function collapsedNode(message) {
  const summary = messageSummary(message);
  const arrow = el('span', { class: 'msg-collapse-arrow', text: '▸' });

  const toggle = el(
    'button',
    {
      class: 'msg-collapsed',
      title: 'Show this message',
      'aria-expanded': 'false',
      onClick: (event) => {
        event.stopPropagation();
        setLocalHidden(message, false);
      },
    },
    arrow,
    el('span', { class: 'msg-collapsed-summary', text: summary }),
  );

  const shrink = el('button', {
    class: 'icon-btn tiny-btn msg-collapse-btn',
    title: 'Hide this message',
    text: '▴',
    onClick: (event) => {
      event.stopPropagation();
      setLocalHidden(message, true);
    },
  });

  return el('div', { class: 'msg-collapsed-wrap' }, toggle, shrink);
}

/** One readable line standing in for a whole message. */
export function messageSummary(message) {
  const text = String(message?.text || '').trim();
  if (text) return text.replace(/\s+/g, ' ').slice(0, 120);
  if (message?.attachments?.length) {
    const first = message.attachments[0];
    const isImage = first.type === 'img' || /^image\//i.test(first.mimeType || '');
    if (isImage) return 'Photo';
    return first.fileName || 'Attachment';
  }
  return message?.type ? `[${String(message.type).toLowerCase()}]` : 'Message';
}

/**
 * Sender avatar plus a network badge, but only when the message arrived on a
 * different network than the chat as a whole. In a single-network chat the
 * header already names it, and a badge on every bubble would just be noise.
 */
function messageAvatar(message) {
  const avatar = avatarNode({ id: message.senderID, imgURL: null }, message.senderName || '?', 'sm');
  const chatNet = networkNameFor(currentChat);
  const messageNet = networkNameFor(message);
  if (!messageNet || messageNet === chatNet) return avatar;

  return el(
    'div',
    { class: 'avatar-wrap' },
    avatar,
    networkBadge({ network: messageNet }, { size: 9 }),
  );
}

function metaNode(message) {
  const bits = [];
  if (message.editedTimestamp) bits.push(el('span', { class: 'muted', text: 'edited' }));

  // The read receipt, on the message it belongs to rather than as one line for
  // the whole thread. `seen` is polymorphic, so the raw value would render as
  // [object Object] next to a message that was plainly read.
  const receipt = seenIndicatorText(message);
  const delivery = deliveryTimeOf(message);

  if (message.isSender) {
    // The status is read from the shape it actually has: the app's own flag on
    // the optimistic bubble, or the bridge's delivery receipt. Comparing the
    // field with the string 'sent' used to put a second tick beside the read
    // receipt and left the tick with no colour on it.
    const status = sendState(message);
    // Once it has been read, the plain "sent" tick says nothing the receipt has
    // not already said - and sitting beside it reads as two ticks and a time.
    if (!receipt || status !== 'sent') {
      const label = { pending: '⏳ sending…', sent: '✓', failed: '✕ failed' }[status] || '✓';
      bits.push(el('span', { class: `msg-status-${status}`, text: label }));
    }
  }

  if (receipt) {
    bits.push(
      el('span', {
        class: 'msg-seen',
        text: receipt,
        title: `Read by them at ${fullTime(delivery)}`,
      }),
    );
  }

  if (message.links?.length) {
    bits.push(
      el('a', {
        href: '#',
        class: 'muted',
        text: '🔗',
        title: message.links.map((l) => l.url || l.title).join(', '),
        onClick: (event) => {
          event.preventDefault();
          const link = message.links.find((l) => l.url) || message.links[0];
          if (link?.url) api.shell.openExternal(link.url);
        },
      }),
    );
  }

  if (!bits.length) return document.createDocumentFragment();
  return el('div', { class: 'msg-meta' }, bits);
}

/**
 * The messages of a chat by id, built once and shared by every row.
 *
 * The quote on a reply is built from the message it quotes, and that message
 * is usually older than the drawn window, so the lookup has to reach the whole
 * conversation. Scanning it for every reply row cost O(drawn x conversation) on
 * every redraw, and this branch exists to make each redraw cheap: the map is
 * built once per draw and every row on screen shares it.
 *
 * The first message with an id wins, which is what the find() this replaced
 * did.
 */
function quoteIndex(chatID, lookups) {
  let byID = lookups.get(chatID);
  if (!byID) {
    byID = new Map();
    for (const m of state.messages.get(chatID) || []) {
      if (!byID.has(m.id)) byID.set(m.id, m);
    }
    lookups.set(chatID, byID);
  }
  return byID;
}

function replyQuoteNode(message, lookups) {
  // A caller with no map of its own still gets the quote: the map is built
  // here, for this one row.
  const original = quoteIndex(message.chatID, lookups || new Map()).get(
    message.linkedMessageID,
  );
  const raw = original ? original.text || original.type || '' : '';
  const text = raw ? decodeEntities(raw) : 'Original message';
  const who = original?.senderName || '';
  return el('div', {
    class: 'reply-quote',
    text: who ? `${who}: ${clipText(text, 90)}` : clipText(text, 90),
    title: clipText(text, 300),
  });
}

function reactionsNode(message, selfID) {
  const wrap = el('div', { class: 'msg-reactions' });
  for (const reaction of message.reactions || []) {
    const mine =
      reaction.isSelf ??
      (Array.isArray(reaction.userIDs) && selfID ? reaction.userIDs.includes(selfID) : false);
    wrap.append(
      el('div', {
        class: `reaction${mine ? ' is-mine' : ''}`,
        text: `${reaction.key ?? reaction.reactionKey ?? '?'} ${reaction.count ?? reaction.userIDs?.length ?? 1}`,
        title: (reaction.userIDs || []).join(', ') || reaction.key,
        onClick: () => toggleReaction(message, reaction.key ?? reaction.reactionKey),
      }),
    );
  }
  return wrap;
}

function attachmentsNode(message) {
  const wrap = el('div', { class: 'msg-attachments' });
  for (const attachment of message.attachments || []) {
    const kind = mediaKind(attachment);
    if (kind === 'image') wrap.append(imageElement(attachment));
    else if (kind === 'video') wrap.append(videoElement(attachment));
    else wrap.append(fileNode(attachment));
  }
  return wrap;
}

/**
 * A video plays in place, with its own controls, and carries a save button.
 *
 * The button is the reason this is a wrapper and not a bare <video>. The app's
 * image menu is wired to <img> only, so without a button a video would have
 * exactly one route out - the full message menu, several clicks away - while
 * every other kind of attachment can be saved by clicking the thing itself.
 *
 * If it will not decode, the whole wrapper is swapped for the ordinary download
 * row rather than left sitting there as a dead black rectangle: a file that
 * claims to be a video but is not one should still be saveable, and should say
 * what it is. The wrapper is what gets replaced, because replacing the bare
 * <video> would leave the button floating beside the file row with no video
 * under it.
 */
function videoElement(attachment) {
  const video = el('video', {
    class: 'att-video',
    controls: true,
    preload: 'metadata',
    playsinline: true,
    title: attachment.fileName || 'video',
  });

  const wrap = el(
    'div',
    { class: 'att-video-wrap' },
    video,
    el(
      'button',
      {
        class: 'att-download',
        type: 'button',
        title: videoSaveTitle(attachment),
        // Hyphenated on purpose. el() sets whatever key it is given, and an
        // attribute name is lowercased by the DOM, so "ariaLabel" would become
        // "arialabel" - present on the element and ignored by everything else.
        'aria-label': videoSaveLabel(attachment),
        onClick: () => saveAttachment(attachment),
      },
      el('span', { text: '⬇' }),
    ),
  );

  const fallback = () => {
    if (!wrap.isConnected) return;
    wrap.replaceWith(fileNode(attachment));
  };

  video.addEventListener('error', fallback);
  resolveSrc(attachment).then((url) => {
    if (url) video.src = url;
    else fallback();
  });
  return wrap;
}

/**
 * The notice for an attachment the bridge could not fetch.
 *
 * It is drawn where the attachment would have been, so the bubble reads the
 * same way as any other message with a file in it - and the words in the
 * bubble are the sender's words, not the bridge's complaint.
 */
function missingAttachmentNode() {
  return el('div', { class: 'att-missing', text: 'Attachment could not be downloaded' });
}

/**
 * Anything that is not an image or a video.
 *
 * The whole row is the button, because this is the only way to get the file out
 * of Beeper and a small target hidden at the right-hand end is exactly the
 * thing nobody finds. The name is kept as text and never as markup: it comes
 * from whoever sent the message.
 */
function fileNode(attachment) {
  const name = attachment.fileName || 'Attachment';
  return el(
    'button',
    {
      class: 'att-file',
      type: 'button',
      title: `Save ${name}`,
      onClick: () => saveAttachment(attachment),
    },
    el('span', { class: 'att-glyph', text: '📎' }),
    el('span', { class: 'att-name', text: name }),
    el('span', { class: 'att-size', text: fileSize(attachment.fileSize) }),
    el('span', { class: 'att-save', text: '⬇' }),
  );
}

const srcCache = new Map();
function resolveSrc(attachment) {
  const key = attachment.id || attachment.srcURL;
  if (!key) return Promise.resolve(null);
  if (srcCache.has(key)) return srcCache.get(key);
  // `call` unwraps the IPC envelope, so the URL is read off the resolved data.
  const promise = call(() => api.assets.resolve(attachment), { context: 'attachment', fallback: null }).then(
    (data) => data?.url || null,
  );
  srcCache.set(key, promise);
  return promise;
}

// ---------------------------------------------------------------------------
// Image elements are kept across re-renders
//
// An animated GIF only stays animated if the element that is playing it is
// the same element. A fresh element on the same file starts again at frame
// 0, and the thread is rebuilt from scratch on every incoming event - a typing
// indicator or a read receipt is enough. In a chat with any traffic at all
// that meant the file was restarted several times a second and the GIF never
// appeared to move.
//
// Moving an element within the document does not disturb it: the decoder keeps
// running and the phase is preserved. So the element is cached by attachment
// and reused, which is what stops the restart.
//
// The cached thing is the whole picture, not just an <img>. A GIF that is
// being played is drawn on a canvas inside a wrapper, and it is that wrapper
// which has to survive the rebuild: throw it away and the player starts from
// the beginning, with the button in the wrong state.
//
// A key may only be claimed once per pass, or an attachment that appears in
// two messages would be yanked out of the first one to serve the second.
// ---------------------------------------------------------------------------

const imgCache = new Map();
const claimedImages = new Set();
const IMG_CACHE_LIMIT = 240;

function resetImageClaims() {
  claimedImages.clear();
}

/**
 * The picture for an attachment: an <img>, or a wrapper holding a GIF that
 * is being played.
 *
 * The attachment is stashed on the element because the contextmenu handler is
 * delegated to the message list and only has the element to work from. The src
 * is not enough: it is a resolved beeper-file:// URL, which carries no name
 * and nothing the save dialog can hand to the main process.
 */
function imageElement(attachment) {
  const key = attachment.id || attachment.srcURL || attachment.fileName || '';
  const cached = key ? imgCache.get(key) : null;

  if (cached && !claimedImages.has(cached)) {
    claimedImages.add(cached);
    // Refreshed on reuse as well as on create. The element outlives any single
    // render, and an image can reappear in a later message with a different
    // attachment object behind it, so carrying the first one forward would save
    // the wrong file.
    cached.__attachment = attachment;
    const picture = cached.tagName === 'IMG' ? cached : cached.querySelector('img');
    if (picture) {
      picture.alt = attachment.fileName || 'image';
      // The attachment goes on the picture as well as on the wrapper, for
      // the same reason it does at creation: the right-click menu is built
      // from the element under the pointer, and that element has to know
      // which file it is.
      picture.__attachment = attachment;
    }
    // A GIF that is playing is a canvas, and the right-click menu is built
    // from the element under the pointer. The canvas carries its own copy of
    // the attachment, so it has to be refreshed too, or saving the picture
    // would offer the file the canvas was first drawn from.
    if (cached.tagName !== 'IMG') {
      const canvas = cached.querySelector('canvas.att-gif-canvas');
      if (canvas) canvas.__attachment = attachment;
    }
    return cached;
  }

  const node = isGifAttachment(attachment)
    ? gifElement(attachment)
    : plainImageElement(attachment);

  if (key) {
    if (imgCache.size >= IMG_CACHE_LIMIT) {
      // Map preserves insertion order, so the first key is the oldest.
      const oldest = imgCache.keys().next().value;
      if (oldest !== undefined) {
        const evicted = imgCache.get(oldest);
        imgCache.delete(oldest);
        // A GIF holds a canvas, and a canvas holds pixels. Letting one go
        // without saying so would leave the memory behind for as long as the
        // app is open.
        if (evicted && evicted.__player) evicted.__player.dispose();
      }
    }
    imgCache.set(key, node);
    claimedImages.add(node);
  }

  return node;
}

/** An ordinary picture. */
function plainImageElement(attachment) {
  const img = el('img', {
    class: 'att-image',
    alt: attachment.fileName || 'image',
    loading: 'lazy',
    onClick: (event) => {
      event.stopPropagation();
      openLightbox(event.currentTarget.src);
    },
  });
  // The attachment is stashed on the element because the contextmenu handler is
  // delegated to the message list and only has the element to work from. The src
  // is not enough: it is a resolved beeper-file:// URL, which carries no name
  // and nothing the save dialog can hand to the main process.
  img.__attachment = attachment;

  resolveSrc(attachment).then((url) => {
    if (url && img.src !== url) img.src = url;
  });
  return img;
}

/**
 * An animated GIF: a wrapper holding the picture and the frames the player
 * draws.
 *
 * The <img> is made first and it is what loads the file. It has two jobs:
 * it is the lazy-load trigger, so a GIF that is not near the viewport is not
 * read at all, and it is the fallback - a GIF with one frame, or one that
 * cannot be decoded, stays an ordinary picture.
 *
 * Once the player has the first frame the <img> is taken out of the
 * document. Left in, the browser would keep playing the same animation
 * underneath the canvas, which is the very thing this is here to stop.
 */
function gifElement(attachment) {
  const img = el('img', {
    class: 'att-image',
    alt: attachment.fileName || 'image',
    loading: 'lazy',
    onClick: (event) => {
      event.stopPropagation();
      openLightbox(event.currentTarget.src);
    },
  });
  // The attachment is on the <img> as well as on the canvas, because the
  // <img> is what a GIF that turns out not to be an animation stays as, and
  // the right-click menu is built from the element under the pointer. Without
  // it here, that picture could not be saved.
  //
  // The stamp is here as well as on the wrapper because the picture is drawn
  // before anybody can right-click it. The refresh on reuse covers the other
  // half: the same element outlives the draw it was made for, and the file
  // behind it can change.
  img.__attachment = attachment;

  const canvas = el('canvas', { class: 'att-gif-canvas' });
  canvas.__attachment = attachment;
  canvas.addEventListener('click', (event) => {
    event.stopPropagation();
    openLightbox(canvas.__srcURL || '');
  });

  const wrap = el('div', { class: 'att-gif-wrap' }, img, canvas);
  // The wrapper carries the attachment as well, because the wrapper is the
  // thing that is cached and reused across a rebuild.
  wrap.__attachment = attachment;

  resolveSrc(attachment).then((url) => {
    if (!url) return;
    img.__srcURL = url;
    canvas.__srcURL = url;
    if (img.src !== url) img.src = url;
    // The player waits for the picture to load, so a GIF that is nowhere near
    // the viewport is never fetched and never decoded.
    img.addEventListener('load', () => { startGifPlayer(wrap, attachment, url); }, { once: true });
  });

  return wrap;
}

/**
 * Hand a GIF over to the player.
 *
 * If it turns out not to be an animation, or not to be a GIF we can read,
 * the wrapper gives up the canvas and the picture is an ordinary <img>
 * again. A play item over a still picture would be a lie, and a broken file
 * still has to be visible and still saveable.
 */
async function startGifPlayer(wrap, attachment, url) {
  const canvas = wrap.querySelector('canvas.att-gif-canvas');
  const img = wrap.querySelector('img');
  if (!canvas || !img) return;

  const player = new GifPlayer({ canvas, url });
  let animated = false;
  try {
    animated = await player.load();
  } catch {
    animated = false;
  }

  if (!animated) {
    player.dispose();
    canvas.remove();
    return;
  }

  wrap.__player = player;
  // The canvas carries the player too, because the canvas is the element the
  // right-click menu is built from and the menu is what pauses it.
  canvas.__player = player;
  player.watchVisibility();
  player.start();
  // The automatic start is not the reader pressing play: the three loops are
  // the default, and only the reader's own press lifts that.
  player.play();

  // The canvas takes the place of the picture. The wrapper is marked so the
  // stylesheet can show the canvas and hide the image, which keeps the box
  // the same size: both are capped at the same width and both keep the
  // picture's proportions.
  wrap.classList.add('is-playing');
  img.remove();
}

/**
 * The context menu, for the things that are not one click.
 *
 * Delete and Hide are deliberately not here: they are on the message row's
 * hover actions now. What is left is the slower, rarer list - replying,
 * copying, editing, and the local-only delete that needs a second thought.
 *
 * The trash on the message row is the local delete, which only hides the
 * message here. This Delete is the real one: it goes to Beeper, everyone else
 * sees it go, and on most networks it cannot be undone. So it stays in the
 * menu, where reaching it is a decision rather than a stray click, and only
 * appears on your own messages.
 */
export function messageMenuItems(anchor, message) {
  // Two different rules, decided separately.
  //
  // Editing is a capability the chat advertises, and it has an age limit:
  // fifteen minutes on Messenger, twenty-four hours on Signal, and nothing
  // at all on a chat that does not say. A message with an attachment cannot
  // be edited either.
  //
  // Deleting is not editing. It has its own capability and its own age
  // limit, and this feature does not touch them. One flag deciding both is
  // what made this worth spelling out: narrowing it for Edit would quietly
  // take away the ability to delete a message that has an attachment or has
  // aged out of its edit window.
  const canEdit = isEditableMessage(currentChat, message);
  const canDelete = message.isSender && !message.isDeleted;
  return [
    { label: 'Reply', onSelect: () => setReplyTo(message) },
    { label: 'React', onSelect: () => openEmojiPicker(anchor, (e) => toggleReaction(message, e)) },
    { label: 'Copy text', onSelect: () => copyText(decodeEntities(message.text || '')) },
    canShare(message)
      ? { label: 'Share with...', onSelect: () => openSharePicker(message, currentChat) }
      : null,
    // Sits after Share because both are about the message leaving this window -
    // to somebody, or to disk. Each attachment already has its own one-click
    // route, so this is the bulk case and nothing more.
    ...downloadMenuItems(message).map((item) => ({
      label: item.label,
      onSelect: () => { saveAttachments(downloadableAttachments(message)); },
    })),
    canEdit ? { label: 'Edit', onSelect: () => { startEdit(message); } } : null,
    canDelete
      ? { label: 'Delete for everyone', danger: true, onSelect: () => deleteMessage(message) }
      : null,
    {
      label: 'Copy message ID',
      onSelect: () => copyText(message.id),
    },
  ].filter(Boolean);
}

function openMessageMenu(anchor, message) {
  openPopover(anchor, messageMenuItems(anchor, message));
}

/**
 * Fold a message away, or bring it back, and remember the choice.
 *
 * Purely local: Beeper is not told, so the message stays where it is for every
 * other device and for everyone else in the chat. The setting is written
 * straight through rather than on a debounce, because a fold is rare and a
 * fold that is lost on a crash is the one that annoys.
 */
async function setLocalHidden(message, hidden) {
  if (!message?.id) return;
  setMessageHidden(message.id, hidden);
  onMessageUpserted();
  const saved = await call(() => api.settings.set({ hiddenMessages: hiddenList() }), {
    context: 'remember hidden message',
  });
  if (saved === null) {
    // The fold is on screen but would not survive a restart; say so rather
    // than leaving the user to discover it later.
    toast('Hidden for now, but this could not be saved', 'error');
    return;
  }
  toast(hidden ? 'Message hidden' : 'Message shown', 'success', 1400);
}

/**
 * Take a message out of this app's thread, for good.
 *
 * One-way on purpose: there is no restore anywhere in the UI, so the choice is
 * gone once made. Beeper still has the message, so no other device and nobody
 * else in the chat is affected - but here it is simply not drawn, and the only
 * way to get it back is to clear this app's settings.
 */
async function deleteOnThisDevice(message) {
  if (!message?.id) return;
  setMessageDeleted(message.id, true);
  onMessageUpserted();
  const saved = await call(() => api.settings.set({ deletedMessages: deletedList() }), {
    context: 'remember deleted message',
  });
  if (saved === null) {
    // It left the thread, but a restart would bring it back. Say so rather than
    // letting the user believe a delete that did not happen.
    toast('Removed for now, but this could not be saved', 'error');
    return;
  }
  toast('Deleted on this device', 'success', 1800);
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast('Copied', 'success', 1400);
  } catch {
    toast('Could not copy to clipboard', 'error');
  }
}

async function deleteMessage(message) {
  const ok = await confirmDialog({
    title: 'Delete message?',
    message: 'This removes the message on Beeper and on the network where supported.',
    confirmLabel: 'Delete',
    danger: true,
  });
  if (!ok) return;
  const res = await call(() => api.messages.remove(message.chatID, message.id), {
    context: 'delete message',
  });
  if (res !== null) {
    removeMessage(message.chatID, message.id);
    toast('Message deleted', 'success', 1600);
  }
}

async function toggleReaction(message, key) {
  if (!key) return;
  const selfID = selfUserIDFor(message.accountID);
  const existing = (message.reactions || []).find((r) => (r.key ?? r.reactionKey) === key);
  const mine = existing?.isSelf ?? (existing?.userIDs || []).includes(selfID);

  const res = await call(
    () => (mine ? api.messages.unreact(message.chatID, message.id, key) : api.messages.react(message.chatID, message.id, key)),
    { context: 'reaction' },
  );
  if (res === null) return;

  // Let the authoritative message arrive over the event stream; nudge locally for snappiness.
  const reactions = [...(message.reactions || [])];
  if (mine) {
    const idx = reactions.findIndex((r) => (r.key ?? r.reactionKey) === key);
    if (idx >= 0) {
      const updated = { ...reactions[idx] };
      updated.count = Math.max(0, (updated.count ?? 1) - 1);
      updated.userIDs = (updated.userIDs || []).filter((id) => id !== selfID);
      if (!updated.count) reactions.splice(idx, 1);
      else reactions[idx] = updated;
    }
  } else {
    const idx = reactions.findIndex((r) => (r.key ?? r.reactionKey) === key);
    if (idx >= 0) {
      reactions[idx] = { ...reactions[idx], count: (reactions[idx].count ?? 1) + 1 };
    } else {
      reactions.push({ key, count: 1, userIDs: selfID ? [selfID] : [], isSelf: true });
    }
  }
  upsertMessage(message.chatID, { ...message, reactions });
}

// ---------------------------------------------------------------------------
// History pagination
// ---------------------------------------------------------------------------

/**
 * The messages worth drawing, oldest first.
 *
 * Beeper returns reactions as their *own* records: `type: "REACTION"`,
 * `isHidden: true`, carrying a `linkedMessageID` to the message they belong to.
 * The reaction itself is already shown as a chip on that message, from the
 * message's own `reactions` array - so drawing these records as rows duplicated
 * the message text and made a reacted-to message look like it had been sent
 * twice. The records stay in state (they are what the API sent) but are never
 * drawn as a bubble, and never used as a pagination cursor.
 *
 * Messages deleted on this device are dropped here too, which is what makes them
 * disappear for good. The record stays in `state.messages` - Beeper still has
 * it, and every other device still shows it - so this is a filter on what gets
 * drawn, not a deletion of the message we were sent.
 */
export function renderableMessages(chatID) {
  return renderableFrom(state.messages.get(chatID));
}

/** The same filter, from a list rather than from state, so callers can hand it a list. */
export function renderableFrom(list) {
  return (list || []).filter((m) => !m.isHidden && !isMessageDeleted(m.id));
}

async function loadOlder() {
  if (!hasMore || loadingOlder) return;
  const chatID = state.activeChatID;
  // The pagination cursor must be a real message, not a reaction record.
  const oldest = renderableMessages(chatID)[0];
  if (!oldest) return;

  loadingOlder = true;

  // Read from disk. No cursor round trip, so scrolling back stays instant
  // however far back it goes, and works with Beeper switched off.
  const page = await call(
    () => api.history.page(chatID, { before: oldest.id, limit: 50 }),
    { context: 'older messages' },
  );
  loadingOlder = false;
  if (!page || state.activeChatID !== chatID) return;

  hasMore = Boolean(page.hasMore);
  upsertMessages(chatID, page.messages);

  // The redraw below keeps the reader where they are: it anchors on the
  // message at the top of the viewport, not on a pixel offset, so the
  // scroll-up hint appearing or going cannot shift the conversation under
  // them. The old arithmetic here - scrollHeight minus the height it had
  // before - assumed the reader was at the very top, and lost the hint's
  // height into the bargain.
  onMessageUpserted();
}

/**
 * Put the drawn window on a timestamp, reading only the rows around it.
 *
 * A search can land anywhere in a conversation of tens of thousands of
 * messages. Paging backwards from the newest message to get there read
 * thousands of rows into memory and drew every one of them; this reads the
 * neighbourhood of the timestamp and moves the window onto it.
 *
 * The reader is being put on a message on purpose, so their old place is not
 * preserved: the caller scrolls to the row afterwards.
 *
 * Returns true when the window was moved onto the timestamp.
 */
export async function centreOn(targetTs) {
  const chatID = state.activeChatID;
  if (!chatID) return false;

  const result = await call(
    () => api.history.around(chatID, targetTs, { before: WINDOW_ABOVE, after: WINDOW_BELOW }),
    { context: 'older messages' },
  );
  if (!result || state.activeChatID !== chatID) return false;

  upsertMessages(chatID, result.messages || []);
  // The window is put on the timestamp by the rule Task 2 built, so its edges
  // follow their own messages when anything else arrives. It says so when the
  // timestamp is not in the conversation at all: a window put on the newest
  // message would answer a question nobody asked.
  if (!drawWindowOn(null, Number(targetTs))) return false;
  viewportAnchor = null;
  renderAll();
  return true;
}

/** Epoch millis from a timestamp in any of Beeper's shapes. */
function millisOf(value) {
  const parsed = parseTs(value);
  return parsed ? parsed.getTime() : 0;
}

function scrollToBottom() {
  const listEl = $('#message-list');
  atBottom = true;
  // There is no reader's place to keep at the bottom; the next one is read
  // from the screen when they move.
  viewportAnchor = null;
  // Images, avatars and fonts decode after this frame and grow the list, and
  // Chrome's scroll anchoring shifts scrollTop to compensate. Hold the settle
  // window open long enough to outlast that; real input closes it at once.
  settleUntil = Date.now() + 1500;

  const pin = () => {
    listEl.scrollTop = listEl.scrollHeight;
  };

  pin();
  appScrollTop = listEl.scrollTop;

  // Re-pin until the content height stops moving.
  let quiet = 0;
  let lastHeight = listEl.scrollHeight;
  const tick = () => {
    if (Date.now() >= settleUntil) return;
    pin();
    const height = listEl.scrollHeight;
    quiet = height === lastHeight ? quiet + 1 : 0;
    lastHeight = height;
    if (quiet < 4) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);

  // Anything still decoding pushes the newest message further down.
  for (const img of listEl.querySelectorAll('img')) {
    if (img.complete) continue;
    const once = () => {
      img.removeEventListener('load', once);
      img.removeEventListener('error', once);
      pin();
    };
    img.addEventListener('load', once);
    img.addEventListener('error', once);
  }
}

/**
 * The message the reader is looking at, and where it sits in the viewport.
 *
 * A pixel offset is not enough to remember a reader's place. A redraw can
 * change the height of everything above the viewport - the scroll-up hint
 * appearing or going, an image that has not decoded yet - and the same offset
 * then shows a different message. The message is what the reader is actually
 * looking at, so the message is what is remembered.
 *
 * Returns null when there is nothing to anchor to, which is the case for an
 * empty thread.
 */
function captureViewportAnchor() {
  const listEl = $('#message-list');
  if (!listEl) return null;
  const top = listEl.getBoundingClientRect().top;
  for (const node of listEl.querySelectorAll('[data-message-id]')) {
    const box = node.getBoundingClientRect();
    if (box.bottom > top + 1) {
      return { id: node.dataset.messageId, offset: box.top - top };
    }
  }
  return null;
}

/**
 * The first and last row the reader can see, as indices into the whole
 * conversation.
 *
 * Only the drawn rows are measured, so the cost is the window rather than the
 * conversation. That is the whole point: the old walk measured every row of a
 * ten-thousand-message chat on every redraw.
 */
function visibleRange() {
  const listEl = $('#message-list');
  if (!listEl) return null;
  const box = listEl.getBoundingClientRect();
  const rows = [...listEl.querySelectorAll('[data-message-id]')];
  let first = -1;
  let last = -1;
  for (let i = 0; i < rows.length; i += 1) {
    const rect = rows[i].getBoundingClientRect();
    if (first === -1 && rect.bottom > box.top + 1) first = i;
    if (rect.top < box.bottom) last = i;
  }
  if (first === -1) return null;
  return { first: drawn.start + first, last: drawn.start + last };
}

/**
 * Move the drawn window when the reader has reached an edge of it.
 *
 * This is what keeps a long conversation cheap: rows far above and below the
 * reader are dropped, and the rows just out of reach are drawn before the
 * reader gets to them. The reader's place survives because renderAll() puts
 * the anchor message back at the same offset.
 */
function moveWindowIfNeeded() {
  const all = renderableMessages(state.activeChatID);
  const total = all.length;
  const visible = visibleRange();
  if (!visible) return;
  const wanted = windowRange(total, visible.first, visible.last);
  if (!shouldMoveWindow(drawn, wanted, visible.first, visible.last)) return;
  drawn = wanted;
  // The window has moved onto other messages, so its edges are named again:
  // the next draw finds the window by these, and without them it would put
  // the window back where it was.
  drawnFrom = all[drawn.start]?.id || null;
  drawnTo = all[drawn.end - 1]?.id || null;
  // The window has been set, so the draw that follows uses it as it is: the
  // rows on the screen are still the ones it was on before.
  windowSet = true;
  renderAll();
}

/** What the thread is drawing, for a check to read. */
export function threadWindow() {
  return {
    start: drawn.start,
    end: drawn.end,
    total: renderableMessages(state.activeChatID).length,
  };
}

/**
 * The reader's place: the remembered one, or the screen's when there is none.
 *
 * This is what a redraw asks for. The remembered place is what the reader was
 * last left at, so a redraw puts them back there rather than wherever the
 * last redraw happened to leave them.
 */
function currentViewportAnchor() {
  if (!viewportAnchor) viewportAnchor = captureViewportAnchor();
  return viewportAnchor;
}

/**
 * Put the remembered message back where it was.
 *
 * The message may have gone - it was deleted on this device, or the redraw
 * dropped it - and then there is nothing to anchor to and the reader is left
 * where the redraw put them. That is the honest answer: this restores a place
 * it can see, and never invents one.
 *
 * The place stays remembered as it was asked for, not as the browser managed
 * to put it. That is the whole difference between a reader who is still and a
 * reader who slides a twelfth of a pixel with every redraw.
 *
 * The settle window is closed and `atBottom` is measured again, because this
 * is the app moving the viewport on purpose. Leaving the window open would
 * swallow the scroll event this causes, `atBottom` would stay true for a
 * reader who is nowhere near the bottom, and the next redraw would pin them
 * there.
 */
function restoreViewportAnchor(anchor) {
  if (!anchor) return;
  const listEl = $('#message-list');
  if (!listEl) return;
  const node = listEl.querySelector(`[data-message-id="${CSS.escape(anchor.id)}"]`);
  if (node) {
    const top = listEl.getBoundingClientRect().top;
    listEl.scrollTop += (node.getBoundingClientRect().top - top) - anchor.offset;
    viewportAnchor = anchor;
  } else {
    // The remembered message is gone, so there is nothing to put back. The
    // reader is left where the redraw put them, and that becomes the place
    // remembered from here.
    viewportAnchor = captureViewportAnchor();
  }
  appScrollTop = listEl.scrollTop;
  settleUntil = 0;
  atBottom = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;
}

/**
 * Scroll to a message, if it is drawn.
 *
 * A message that is not on screen is not a reason to go anywhere else. The
 * old fallback scrolled to the newest message instead, so a search hit the
 * app could not reach threw the reader to the bottom of the conversation -
 * and so did every step through hits further back than the app had loaded.
 */
function scrollToMessage(messageID) {
  requestAnimationFrame(() => {
    let node = document.querySelector(`[data-message-id="${CSS.escape(messageID)}"]`);
    if (!node) {
      // The window is not on it. The window moves onto the message and the
      // row is drawn, or the reader is left where they are.
      if (!drawWindowOn(messageID)) return;
      renderAll();
      node = document.querySelector(`[data-message-id="${CSS.escape(messageID)}"]`);
      if (!node) return;
    }
    node.scrollIntoView({ block: 'center' });
    // The same rule as the anchor above: this moved the viewport on purpose,
    // so the scroll event it causes has to be read rather than swallowed, and
    // where it put the reader is the place remembered from here.
    const listEl = $('#message-list');
    if (listEl) {
      viewportAnchor = captureViewportAnchor();
      appScrollTop = listEl.scrollTop;
      settleUntil = 0;
      atBottom = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;
    }
    node.animate(
      [{ backgroundColor: 'var(--accent-soft)' }, { backgroundColor: 'transparent' }],
      { duration: 1200 },
    );
  });
}

// ---------------------------------------------------------------------------
// Composer
// ---------------------------------------------------------------------------

function setReplyTo(message) {
  // A reply and an edit cannot both be pending, and the newest action
  // wins. The other direction already follows this rule: starting an edit
  // clears the reply.
  cancelEdit();
  state.replyTo = { id: message.id, text: message.text || message.type || '' };
  updateReplyPreview();
  $('#composer').focus();
}

/**
 * Put the cursor in the composer, at the end of whatever is in it.
 *
 * The end, not the start: the cursor going to the beginning of a draft the
 * user was part way through is its own small annoyance, and this is called
 * every time a chat is opened.
 *
 * Returns whether there was a composer to focus, so a caller can tell the
 * difference between "the cursor is in the box" and "there is no box".
 */
export function focusComposer() {
  const input = $('#composer');
  if (!input) return false;
  input.focus();
  // The end, not the start: the cursor going to the beginning of a draft the
  // user was part way through is its own small annoyance, and this is called
  // every time a chat is opened.
  //
  // Both of these are guarded because this runs inside openChat, and an
  // exception here would leave the user with a chat that did not open. A
  // composer that is not a textarea has no value and no selection range;
  // focusing it is still better than not.
  const end = String(input.value || '').length;
  if (typeof input.setSelectionRange === 'function') {
    input.setSelectionRange(end, end);
  }
  return true;
}

function updateReplyPreview() {
  const box = $('#reply-preview');
  if (!state.replyTo) {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  $('#reply-preview-text').textContent = `Replying to: ${clipText(decodeEntities(state.replyTo.text), 120)}`;
}

async function pickAttachments() {
  const picked = await call(() => api.assets.pick(), { context: 'pick attachment', fallback: [] });
  if (!picked?.length) return;

  for (const file of picked) {
    try {
      const upload = await call(() => api.assets.upload(file.path), { context: 'upload', fallback: null });
      if (upload?.uploadID) {
        pendingAttachments.push({
          uploadID: upload.uploadID,
          mimeType: upload.mimeType,
          fileName: upload.fileName || file.name,
        });
        renderAttachments();
      }
    } catch (err) {
      toast(`Upload failed: ${err.message}`, 'error');
    }
  }
}

/**
 * Upload the files from a paste or a drop and chip them onto the composer.
 *
 * The bytes go over as a Uint8Array rather than a path, because a pasted
 * screenshot has never been a file - there is nothing on disk to hand back.
 * A drop is handled the same way on purpose: one rule for both, rather than
 * two that can drift apart, and the clipboard has no path to offer anyway.
 */
async function attachFiles(files, limit) {
  const { uploads, rejected } = await filesToUpload(files, limit);

  for (const skip of rejected) {
    toast(
      `${skip.fileName} is ${(skip.bytes / 1048576).toFixed(1)} MB, over the ${(limit / 1048576).toFixed(0)} MB limit`,
      'error',
    );
  }
  if (!uploads.length) return;

  let done = 0;
  for (const upload of uploads) {
    try {
      const res = await call(() => api.assets.uploadBytes(upload), {
        context: 'upload attachment',
        fallback: null,
      });
      if (res?.uploadID) {
        pendingAttachments.push({
          uploadID: res.uploadID,
          mimeType: res.mimeType || upload.mimeType,
          fileName: res.fileName || upload.fileName,
        });
        renderAttachments();
        done += 1;
      }
    } catch (err) {
      toast(`Upload failed: ${err.message}`, 'error');
    }
  }

  if (done) {
    toast(`Attached ${done} file${done > 1 ? 's' : ''}`, 'success', 1500);
    focusComposer();
  }
}

/**
 * Say that a file is being dragged over the window.
 *
 * Without this, dropping a file feels like it did nothing until the chip
 * appears, and a drag that appears to be ignored is one nobody tries twice.
 */
function setDropHint(on) {
  const app = $('#app');
  if (app) app.classList.toggle('is-dropping', Boolean(on));
}

function renderAttachments() {
  const wrap = $('#attachment-chips');
  clear(wrap);
  pendingAttachments.forEach((attachment, index) => {
    wrap.append(
      el(
        'span',
        { class: 'att-chip' },
        el('span', { text: `${attachmentIcon(attachment)} ${attachment.fileName}` }),
        el('button', {
          text: '✕',
          title: 'Remove',
          onClick: () => {
            pendingAttachments.splice(index, 1);
            renderAttachments();
          },
        }),
      ),
    );
  });
}

/**
 * Whether a failed send should put its text back in the composer.
 *
 * A request Beeper refused did not send, so handing the text back is pure
 * convenience. A timeout or an unreachable server is a different animal: the
 * request may well have been accepted and only the answer lost, and silently
 * offering the text again invites sending a second copy of a message that is
 * already on its way. Those keep their text in the failed bubble instead.
 */
const AMBIGUOUS_SEND_ERRORS = new Set(['timeout', 'unreachable']);

export function shouldRestoreComposer(code) {
  return !AMBIGUOUS_SEND_ERRORS.has(String(code || ''));
}

async function sendCurrent() {
  // An open edit is a send that changes a message rather than adding one.
  if (isEditing()) {
    await saveEdit();
    return;
  }

  const composer = $('#composer');
  const chat = currentChat;
  if (!chat) return;

  const text = composer.value.trim();
  if (!text && !pendingAttachments.length) return;
  if (chat.isReadOnly) {
    toast('This chat is read-only on Beeper', 'error');
    return;
  }

  composer.value = '';

  const replyToMessageID = state.replyTo?.id;
  state.replyTo = null;
  updateReplyPreview();

  // Beeper accepts a single attachment per send, so batch sequentially.
  const queue = pendingAttachments.length
    ? [
        { text: text || undefined, attachment: pendingAttachments[0] },
        ...pendingAttachments.slice(1).map((a) => ({ attachment: a })),
      ]
    : [{ text }];
  pendingAttachments = [];
  renderAttachments();

  for (const payload of queue) {
    const body = { ...payload };
    if (replyToMessageID && payload === queue[0]) body.replyToMessageID = replyToMessageID;

    // Show the message *before* the round trip, not after it.
    //
    // Beeper can deliver the authoritative copy over the WebSocket while we are
    // still awaiting the response - the Signal bridge does exactly this. A
    // placeholder inserted afterwards is too late to be absorbed, so the real
    // message landed beside it and the placeholder sat on "sending" forever.
    const txnID = `~txn:local:${Date.now()}:${(txnSeq += 1)}`;
    upsertMessage(chat.id, {
      id: txnID,
      chatID: chat.id,
      accountID: chat.accountID,
      senderID: selfUserIDFor(chat.accountID) || 'me',
      senderName: 'You',
      timestamp: new Date().toISOString(),
      sortKey: String(Date.now()),
      type: 'TEXT',
      text: payload.text || '',
      isSender: true,
      sendStatus: 'pending',
      attachments: [],
    });

    const res = await call(() => api.messages.send(chat.id, body), {
      context: 'send message',
      throwOnError: true,
    }).catch((err) => ({ __error: err }));

    if (res?.__error) {
      // Only the bubble we inserted can be failed. If it is already gone then a
      // confirmation landed first and the message did go out, so marking
      // anything here would put the same text in the thread a second time.
      const stillOurs = markSendFailed(chat.id, txnID);

      if (!stillOurs) {
        toast('Beeper did not confirm the send, but the message arrived.', 'success');
        break;
      }

      // "Could not send" is a claim the app cannot honestly make about a
      // timeout: the message may well be on its way. Say what is known.
      const ambiguous = !shouldRestoreComposer(res.__error.code);
      toast(
        ambiguous
          ? 'Beeper did not answer, so this may not have sent. The text is still in the message.'
          : `Could not send: ${res.__error.message}`,
        'error',
        5000,
      );
      // The text stays in the failed bubble either way; this only decides
      // whether it is handed back ready to send again.
      if (payload.text && !ambiguous) {
        composer.value = payload.text;
      }
      break;
    }

    // Adopt the id Beeper will use, so the authoritative message merges into
    // this bubble. A no-op when the echo already absorbed the placeholder.
    if (res?.pendingMessageID) rekeyMessage(chat.id, txnID, res.pendingMessageID);
  }
}

// ---------------------------------------------------------------------------
// Live events
// ---------------------------------------------------------------------------

/** Applies a `message.upserted` frame for the open chat. */
export function applyMessageEvent(frame) {
  const chatID = frame.chatID;
  if (chatID !== state.activeChatID) return;
  // A frame is a batch, and each entry also goes to the store on its own, but
  // the thread is told once - otherwise a catch-up frame re-renders the whole
  // conversation once per message it carries.
  const messages = [];
  for (const entry of frame.entries || []) {
    if (!entry?.id) continue;
    const message = { ...entry, chatID };
    messages.push(message);
    // Write straight through to the local store. Without this the store only
    // learns about a message when some backfill happens to walk over it, and
    // the newest message in the app would be the one most likely to be missing
    // from its own history.
    api.history.upsert(chatID, message);
  }
  upsertMessages(chatID, messages);
}

export function currentChatID() {
  return state.activeChatID;
}
