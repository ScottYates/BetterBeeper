/**
 * Searching inside the conversation that is open.
 *
 * The rules live here rather than in the thread so they can be driven
 * directly by a check. Nothing in this file imports the thread, and the
 * thread imports this file, so the dependency runs one way only.
 *
 * The matching rule is a substring, not a whole word: a search box is
 * expected to find a fragment. The local store's FTS index cannot do that,
 * which is why the store gained a chat-scoped scan beside it.
 */

import { api, call } from './api.js';
import { state, chatTitle, selfUserIDFor, upsertMessages } from './state.js';
import { nextIndex } from './search-nav.js';
import {
  HIT_CLASS,
  termsOf,
  matchesQuery,
  highlightIn,
  clearHighlights,
} from './search-highlight.js';

// The step rule belongs to both searches, so it lives in a module of its own
// and is re-exported here, where the check and the app have always found it.
export { nextIndex };

// The matching rule and the highlighter live in a module of their own, because
// the results window marks the same words the thread marks and must not drag
// the thread's state and API bridge in with them. They are re-exported here,
// where the check and the app have always found them.
export { termsOf, matchesQuery, highlightIn, clearHighlights };

/**
 * True when the query is a single word.
 *
 * Beeper's own search answers a multi-word query like a phrase, so it
 * returns nothing for "flat battery" where the local store finds both.
 * Asking it for one word only is what makes the two agree.
 */
export function isSingleWord(query) {
  return termsOf(query).length === 1;
}

/** Epoch millis from any of the timestamp shapes Beeper sends. */
export function toMillis(value) {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string') {
    const parsed = Date.parse(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  if (value instanceof Date) return value.getTime();
  return 0;
}

/**
 * One hit, in the shape both sources can be compared in.
 *
 * The local store calls the timestamp `ts` and Beeper calls it `timestamp`,
 * and Beeper's is a string half the time. The source is kept because a hit
 * that only Beeper knows about has to be fetched before it can be drawn.
 */
export function normaliseHit(hit, source) {
  return {
    chatID: hit?.chatID ?? null,
    id: String(hit?.id ?? ''),
    text: String(hit?.text ?? ''),
    ts: toMillis(hit?.ts ?? hit?.timestamp),
    senderID: hit?.senderID ?? null,
    senderName: hit?.senderName ?? null,
    source,
  };
}

/**
 * Both sources in one list, oldest first.
 *
 * De-duplicated by message id, because a message both sides know about is
 * one message and must be drawn once. The local copy wins, because a hit the
 * store already holds needs no fetching.
 */
export function mergeHits(localHits, remoteHits) {
  const seen = new Set();
  const out = [];
  const sources = [
    ...(localHits || []).map((hit) => [hit, 'local']),
    ...(remoteHits || []).map((hit) => [hit, 'remote']),
  ];
  for (const [hit, source] of sources) {
    const normalised = normaliseHit(hit, source);
    if (!normalised.id || seen.has(normalised.id)) continue;
    seen.add(normalised.id);
    out.push(normalised);
  }
  out.sort((a, b) => a.ts - b.ts || a.id.localeCompare(b.id));
  return out;
}

// ---------------------------------------------------------------------------
// The interface
// ---------------------------------------------------------------------------

const DEBOUNCE_MS = 250;

/**
 * Everything the module needs from the thread, handed in rather than
 * imported, so the dependency between the two runs one way only.
 */
let deps = {
  getChatID: () => null,
  renderAll: () => {},
  focusComposer: () => {},
  scrollToMessage: () => {},
  centreOn: async () => false,
};

let activeQuery = '';
let hits = [];
let currentIndex = -1;
let isOpen = false;
/** Bumped by every search, so a slow one cannot overwrite a newer one. */
let searchToken = 0;
let debounceTimer = null;

function row() { return document.getElementById('thread-search-row'); }
function input() { return document.getElementById('thread-search-input'); }
function counter() { return document.getElementById('thread-search-count'); }
function note() { return document.getElementById('thread-search-note'); }
function messageList() { return document.getElementById('message-list'); }

/** Wire the row to the app. The thread hands its own functions in. */
export function initThreadSearch(handles) {
  deps = { ...deps, ...(handles || {}) };

  const button = document.getElementById('btn-thread-search');
  if (button) button.addEventListener('click', openThreadSearch);

  const close = document.getElementById('thread-search-close');
  if (close) close.addEventListener('click', closeThreadSearch);

  const prev = document.getElementById('thread-search-prev');
  if (prev) prev.addEventListener('click', () => step(-1));

  const next = document.getElementById('thread-search-next');
  if (next) next.addEventListener('click', () => step(1));

  const box = input();
  if (box) {
    box.addEventListener('input', onInput);
    box.addEventListener('keydown', onKeyDown);
  }

  // A click in the results window arrives here as a push, and lands through
  // the same path the arrows use. A push handler has nobody to await it, so a
  // failure must not become an unhandled rejection; the note in the thread is
  // where it is said.
  window.beeper?.on?.searchResultsReveal?.((payload) => {
    revealHit(payload?.id).catch(() => {});
  });
}

/** Open the row and put the cursor in it. */
export function openThreadSearch() {
  const box = row();
  if (!box) return;
  isOpen = true;
  box.hidden = false;
  const field = input();
  if (field) field.focus();
}

/**
 * Close the row, take the marks out, and give the cursor back.
 *
 * The marks belong to the conversation that was open, so they go when the
 * search does.
 */
export function closeThreadSearch() {
  const box = row();
  if (box) box.hidden = true;
  isOpen = false;
  activeQuery = '';
  hits = [];
  currentIndex = -1;
  searchToken += 1;
  const field = input();
  if (field) field.value = '';
  if (counter()) counter().textContent = '';
  if (note()) note().textContent = '';
  clearHighlights(messageList());
  closeResults();
  deps.focusComposer();
}

export function isThreadSearchOpen() {
  return isOpen;
}

/** What the check reads to see what the search is doing. */
export function threadSearchState() {
  return { query: activeQuery, hits: [...hits], index: currentIndex, open: isOpen };
}

function onInput() {
  if (debounceTimer) clearTimeout(debounceTimer);
  debounceTimer = setTimeout(runSearch, DEBOUNCE_MS);
}

function onKeyDown(event) {
  if (event.key === 'Enter') {
    event.preventDefault();
    step(event.shiftKey ? -1 : 1);
    return;
  }
  if (event.key === 'Escape') {
    event.preventDefault();
    closeThreadSearch();
  }
}

/**
 * Run the search and draw the answer.
 *
 * The local store answers for everything this device holds. Beeper's own
 * search is asked as well, but only for a single word, because a multi-word
 * query there behaves like a phrase and would return nothing.
 */
async function runSearch() {
  const query = String(input()?.value || '').trim();
  activeQuery = query;
  const token = ++searchToken;

  if (!query) {
    hits = [];
    currentIndex = -1;
    if (counter()) counter().textContent = '';
    if (note()) note().textContent = '';
    clearHighlights(messageList());
    closeResults();
    return;
  }

  const chatID = deps.getChatID();
  if (!chatID) return;
  if (counter()) counter().textContent = 'Searching...';

  const local = await call(
    () => api.history.searchInChat(chatID, query, { limit: 500 }),
    { context: 'conversation search', fallback: [] },
  );
  const remote = isSingleWord(query)
    ? await call(
        () => api.messages.search({ query, chatIDs: [chatID], limit: 20 }),
        { context: 'message search', fallback: { items: [] } },
      )
    : { items: [] };

  if (token !== searchToken) return; // a newer search superseded this one

  // Beeper's hits are re-tested against the same rule the local search uses,
  // so the counter can never count a match that is not highlighted.
  const remoteHits = (remote.items || []).filter((hit) => matchesQuery(hit.text, query));
  hits = mergeHits(local, remoteHits);
  currentIndex = hits.length ? 0 : -1;

  // Beeper knows of something this device has never seen. The chat's own
  // copy is incomplete, so the refresh is queued to bring the rest home.
  if (remoteHits.length) queueHistoryRefresh(chatID);

  if (counter()) {
    counter().textContent = hits.length ? `1 of ${hits.length}` : 'No matches';
  }
  applyThreadSearchHighlights();
  // The list of matches is handed over before the thread is moved onto one of
  // them. Moving the thread reads from the store, and on a long conversation
  // the reader should not wait for that to see what was found.
  showResults();
  if (hits.length) await goTo(0);
}

/**
 * Fetch a hit the local store does not have and draw it.
 *
 * A hit that only Beeper knows about cannot be drawn until the message
 * itself is fetched, so it is fetched, put in the renderer, and written to
 * the store so the next search finds it locally.
 *
 * Returns false for a hit the store already holds, and for one that cannot
 * be fetched, so the step is skipped rather than stalling on it.
 */
export async function fetchRemoteHit(hit) {
  if (!hit?.id || hit.source !== 'remote') return false;
  const chatID = hit.chatID || deps.getChatID();
  if (!chatID) return false;

  const message = await call(
    () => api.messages.get(chatID, hit.id),
    { context: 'message', fallback: null },
  );
  if (!message?.id) return false;

  upsertMessages(chatID, [message]);
  await call(() => api.history.upsert(chatID, message), { context: 'history', fallback: null });
  deps.renderAll();
  return true;
}

/**
 * Queue a refresh of the chat's history.
 *
 * A search that finds a hit this device has never seen is telling the app
 * that its copy of the conversation is incomplete. The refresh walks the
 * chat back from the oldest message held, so the missing context arrives on
 * its own and later searches find those hits locally.
 */
export async function queueHistoryRefresh(chatID) {
  const id = chatID || deps.getChatID();
  if (!id) return;
  await call(() => api.history.refresh(id), { context: 'history refresh', fallback: null });
}

/**
 * Step to the next or previous hit, wrapping at both ends.
 *
 * Awaited, so a slow fetch cannot leave two steps racing each other and
 * landing on the wrong hit.
 */
async function step(direction) {
  if (!hits.length) return;
  currentIndex = nextIndex(currentIndex, hits.length, direction);
  await goTo(currentIndex);
}

/**
 * Scroll to the current hit and mark it as the current one.
 *
 * A hit that is not on screen is brought into the window first: a hit only
 * Beeper knows about has to be fetched, and a hit the store holds but the
 * thread has not drawn has to have the window moved onto it.
 *
 * A hit that still cannot be drawn is said so rather than hidden. The old
 * behaviour was to scroll to the newest message when the row was not there,
 * so a match further back than the app had loaded looked like the search had
 * gone to the bottom of the conversation instead of to the match.
 */
async function goTo(index) {
  const hit = hits[index];
  if (!hit) return false;
  if (counter()) counter().textContent = `${index + 1} of ${hits.length}`;
  if (note()) note().textContent = '';

  let node = document.querySelector(`[data-message-id="${CSS.escape(hit.id)}"]`);
  if (!node && hit.source === 'remote') {
    await fetchRemoteHit(hit);
    node = document.querySelector(`[data-message-id="${CSS.escape(hit.id)}"]`);
  } else if (!node) {
    // The hit is in the store but not in the drawn window, so the window is
    // moved onto it rather than the conversation being paged back to it.
    await deps.centreOn(hit.ts);
    node = document.querySelector(`[data-message-id="${CSS.escape(hit.id)}"]`);
  }

  if (!node) {
    // The reader is left where they are. Moving them somewhere else would be
    // answering a question nobody asked.
    if (note()) note().textContent = 'This match is further back than this chat has loaded.';
    markCurrent(index);
    reportState(hit.id);
    return false;
  }

  deps.scrollToMessage(hit.id);
  markCurrent(index);
  reportState(null);
  return true;
}

/** The id of the hit the conversation is showing, or null. */
function currentHitID() {
  return hits[currentIndex]?.id ?? null;
}

/**
 * Tell the results window where the search is.
 *
 * Every landing reports, so the list's current row follows the counter and the
 * arrows, and a reveal that could not be drawn is said so in both places. It is
 * silent: a list that failed to update is not worth a toast in the thread.
 */
function reportState(failedID = null) {
  const chatID = deps.getChatID();
  if (!chatID) return;
  call(
    () => api.search.resultsState({ chatID, currentID: currentHitID(), failedID: failedID ?? null }),
    { context: 'search results', fallback: null, silent: true },
  );
}

/** True when the hit was written by the reader. */
function isSelfHit(hit) {
  const accountID = hit.accountID || state.chats.get(hit.chatID)?.accountID || null;
  const selfID = accountID ? selfUserIDFor(accountID) : null;
  return Boolean(selfID && hit.senderID && hit.senderID === selfID);
}

/**
 * Hand the hits to the results window.
 *
 * The rows are the search's own hits in the search's own order, so the list
 * and the counter can never disagree about how many there are or which is
 * which. The main process decides whether that opens a window or updates the
 * one that is already open.
 */
function showResults() {
  const chatID = deps.getChatID();
  if (!chatID) return;
  const payload = {
    chatID,
    chatTitle: chatTitle(state.chats.get(chatID)) || 'Conversation',
    query: activeQuery,
    hits: hits.map((hit) => ({ ...hit, isSelf: isSelfHit(hit) })),
    currentID: currentHitID(),
  };
  call(() => api.search.resultsShow(payload), { context: 'search results', fallback: null, silent: true });
}

/** The search is over, so the list that belonged to it goes too. */
function closeResults() {
  call(() => api.search.resultsClose(), { context: 'search results', fallback: null, silent: true });
}

/**
 * Reveal the hit the results window was asked about.
 *
 * A click in the list moves the same current hit the arrows move, through the
 * same path, so nothing about landing on a hit is written twice. An id the
 * search does not hold is ignored: the list and the thread cannot be a search
 * apart, and a stale click must not move the reader anywhere.
 */
export async function revealHit(id) {
  const index = hits.findIndex((hit) => hit.id === String(id ?? ''));
  if (index < 0) return false;
  currentIndex = index;
  await goTo(index);
  return true;
}

/** Put the current marker on the right mark. */
function markCurrent(index) {
  const root = messageList();
  if (!root) return;
  const marks = [...root.querySelectorAll(`mark.${HIT_CLASS}`)];
  for (const mark of marks) mark.classList.remove('is-current');
  const hit = hits[index];
  if (!hit) return;
  const mark = marks.find(
    (node) => node.closest('[data-message-id]')?.getAttribute('data-message-id') === hit.id,
  );
  if (mark) mark.classList.add('is-current');
}

/**
 * Re-apply the highlights to the thread.
 *
 * The thread rebuilds itself whenever a message arrives, so the marks have
 * to be put back after every render. Without this, the first message that
 * arrived during a search would wipe every mark on screen.
 */
export function applyThreadSearchHighlights() {
  const root = messageList();
  if (!root) return 0;
  if (!activeQuery) return 0;
  const count = highlightIn(root, activeQuery);
  markCurrent(currentIndex);
  return count;
}
