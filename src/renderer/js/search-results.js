/**
 * The search results window: a list of what the conversation's search found.
 *
 * This window holds no state of its own. The main window owns the search and
 * the reveal, and the main process owns this window and relays between the
 * two. Everything drawn here comes from a payload, and every change arrives
 * as a push, so the list can never disagree with the counter in the thread.
 */

import { highlightIn } from './search-highlight.js';
import { el, clear, fullTime } from './util.js';

const bridge = window.searchResults;

const titleEl = document.getElementById('results-title');
const summaryEl = document.getElementById('results-summary');
const listEl = document.getElementById('results-list');
const noteEl = document.getElementById('results-note');

const FAILED_NOTE = 'Could not show that match.';

let payload = null;

/**
 * The app's own rule, in this window: 'system' follows the desktop, anything
 * else is taken as given, and nothing at all is dark.
 */
function applyTheme(theme) {
  const prefersLight = window.matchMedia?.('(prefers-color-scheme: light)').matches;
  const resolved = theme === 'light' || (theme === 'system' && prefersLight) ? 'light' : 'dark';
  document.documentElement.dataset.theme = resolved;
}

function summaryFor(p) {
  if (!p || !p.query) return 'Searching...';
  const count = Array.isArray(p.hits) ? p.hits.length : 0;
  if (!count) return 'No matches';
  return count + (count === 1 ? ' match' : ' matches') + ' for "' + p.query + '"';
}

function senderFor(hit) {
  if (hit.isSelf) return 'You';
  return hit.senderName || 'Unknown';
}

function rowFor(hit, query) {
  const text = el('div', { class: 'result-text', text: hit.text ?? '' });
  const row = el(
    'div',
    { class: 'result-row', role: 'listitem', dataset: { hitId: String(hit.id) } },
    el(
      'div',
      { class: 'result-meta' },
      el('span', { class: 'result-sender', text: senderFor(hit) }),
      el('span', { class: 'result-time', text: fullTime(hit.ts) }),
    ),
    text,
  );
  // The text is set as text, never as markup: a message is not allowed to
  // become elements in this window either.
  highlightIn(text, query);
  return row;
}

function markCurrent(currentID) {
  const wanted = String(currentID ?? '');
  for (const row of listEl.querySelectorAll('.result-row')) {
    row.classList.toggle('is-current', row.dataset.hitId === wanted);
  }
}

function render(next) {
  payload = next && typeof next === 'object' ? next : null;
  if (!payload) return;
  const chatTitle = payload.chatTitle || 'this conversation';
  document.title = 'Matches in ' + chatTitle;
  titleEl.textContent = chatTitle;
  summaryEl.textContent = summaryFor(payload);
  noteEl.textContent = '';
  clear(listEl);
  const hits = Array.isArray(payload.hits) ? payload.hits : [];
  for (const hit of hits) listEl.append(rowFor(hit, payload.query));
  markCurrent(payload.currentID);
  if (payload.theme) applyTheme(payload.theme);
}

function applyState(state) {
  // A push for another conversation belongs to a search this window is not
  // showing, so it is dropped rather than drawn over the wrong list.
  if (!payload || !state || state.chatID !== payload.chatID) return;
  markCurrent(state.currentID);
  noteEl.textContent = state.failedID ? FAILED_NOTE : '';
}

listEl.addEventListener('click', (event) => {
  const row = event.target.closest?.('.result-row');
  if (!row) return;
  bridge?.goto?.(row.dataset.hitId);
});

bridge?.onUpdate?.((message) => {
  if (!message || typeof message !== 'object') return;
  if (message.kind === 'payload') render(message);
  else if (message.kind === 'state') applyState(message);
});

(async () => {
  try {
    // Asked for rather than sent: a page that loads late, or is reloaded,
    // would otherwise be waiting for a push that had already gone.
    const res = await bridge?.current?.();
    if (res?.ok && res.data) render(res.data);
  } catch {
    /* nothing to draw yet; the next push fills this in */
  }
})();
