/**
 * The matching rule and the highlighter, with nothing else.
 *
 * Both the thread and the results window mark the same words, so the marking
 * has one implementation. It lives here rather than in thread-search.js
 * because that module imports the app's state and its API bridge, and a list
 * window has no use for either.
 *
 * The matching rule is a substring, not a whole word: a search box is
 * expected to find a fragment.
 */

/** The class every mark this module makes carries. */
export const HIT_CLASS = 'ts-hit';

/** The lowercased terms of a query. An empty query has no terms. */
export function termsOf(query) {
  return String(query ?? '').trim().toLowerCase().split(/\s+/).filter(Boolean);
}

/** True when the text contains every term of the query, ignoring case. */
export function matchesQuery(text, query) {
  const terms = termsOf(query);
  if (!terms.length) return false;
  const haystack = String(text ?? '').toLowerCase();
  return terms.every((term) => haystack.includes(term));
}

/**
 * Wrap every match of the query in a mark.
 *
 * The thread draws message text as rich HTML, because Beeper sends markup,
 * so the match is found in the DOM rather than in the raw string: a term
 * inside a tag is not a match, and a term split across tags still is.
 */
export function highlightIn(root, query) {
  clearHighlights(root);
  const terms = termsOf(query);
  if (!root || !terms.length) return 0;

  let count = 0;
  for (const node of textNodesUnder(root)) {
    count += markTextNode(node, terms);
  }
  return count;
}

/**
 * Remove the marks this module made.
 *
 * Only marks carrying its own class are touched, because a message may
 * arrive from Beeper carrying a real `mark` of its own.
 */
export function clearHighlights(root) {
  if (!root) return 0;
  const marks = [...root.querySelectorAll(`mark.${HIT_CLASS}`)];
  for (const mark of marks) {
    const parent = mark.parentNode;
    if (!parent) continue;
    const doc = root.ownerDocument || document;
    parent.replaceChild(doc.createTextNode(mark.textContent), mark);
    parent.normalize();
  }
  return marks.length;
}

/** The text nodes under a root that could hold a match. */
function textNodesUnder(root) {
  const doc = root.ownerDocument || document;
  // The named constants, not their numbers: FILTER_ACCEPT is 1 and
  // FILTER_REJECT is 2, and swapping them silently rejects every node.
  const walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => {
      if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
      const parent = node.parentElement;
      if (!parent) return NodeFilter.FILTER_REJECT;
      // Our own marks, and anything that is not text the reader reads.
      if (parent.closest(`mark.${HIT_CLASS}, script, style, textarea`)) {
        return NodeFilter.FILTER_REJECT;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  const out = [];
  let node = walker.nextNode();
  while (node) {
    out.push(node);
    node = walker.nextNode();
  }
  return out;
}

/**
 * Wrap the matches in one text node.
 *
 * The node is replaced by a fragment of text and marks, so every match in
 * it is found in one pass and the text around them is kept exactly.
 */
function markTextNode(node, terms) {
  const doc = node.ownerDocument || document;
  const value = node.nodeValue;
  const lower = value.toLowerCase();
  const fragment = doc.createDocumentFragment();
  let cursor = 0;
  let count = 0;

  while (cursor < value.length) {
    let index = -1;
    let matched = '';
    for (const term of terms) {
      const at = lower.indexOf(term, cursor);
      if (at >= 0 && (index < 0 || at < index)) {
        index = at;
        matched = term;
      }
    }
    if (index < 0) break;
    if (index > cursor) fragment.append(doc.createTextNode(value.slice(cursor, index)));
    const mark = doc.createElement('mark');
    mark.className = HIT_CLASS;
    mark.textContent = value.slice(index, index + matched.length);
    fragment.append(mark);
    count += 1;
    cursor = index + matched.length;
  }

  if (!count) return 0;
  if (cursor < value.length) fragment.append(doc.createTextNode(value.slice(cursor)));
  node.parentNode.replaceChild(fragment, node);
  return count;
}
