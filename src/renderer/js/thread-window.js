/**
 * Which rows of a conversation are drawn.
 *
 * A conversation can hold tens of thousands of messages. Drawing all of them
 * costs a rebuild of every row on every redraw and a layout read per row for
 * the reader's place, and a search could page twenty thousand rows into the
 * DOM to reach one hit. The store keeps every message; this decides how many
 * of them are on screen.
 *
 * The rule is pure so a check can drive it without a thread, a store or a
 * window, the same way the search rules can.
 */

/** Rows kept above the first visible one. */
export const WINDOW_ABOVE = 250;

/** Rows kept below the last visible one. */
export const WINDOW_BELOW = 150;

/** How close to an edge the reader may get before the window moves. */
export const WINDOW_MARGIN = 60;

/**
 * The rows to draw, given where the reader is.
 *
 * `first` and `last` are indices into the whole conversation and `total` is
 * its length. The range always contains both, and never more than the
 * conversation holds.
 *
 * `start` is inclusive and `end` is exclusive, so the caller draws
 * `all.slice(start, end)`.
 */
export function windowRange(total, first, last, above = WINDOW_ABOVE, below = WINDOW_BELOW) {
  const n = Math.max(0, Math.floor(Number(total) || 0));
  if (!n) return { start: 0, end: 0 };
  const top = Math.min(n - 1, Math.max(0, Math.floor(Number(first) || 0)));
  const bottom = Math.min(n - 1, Math.max(top, Math.floor(Number(last) || top)));
  return {
    start: Math.max(0, top - above),
    end: Math.min(n, bottom + below + 1),
  };
}

/**
 * True when the drawn range has to move.
 *
 * Moving the window redraws every drawn row, so it is only worth doing when
 * the reader is close enough to an edge that the next rows would run out, or
 * when the drawn range has grown well past the window the rule asks for.
 *
 * `nearBottom` compares the exclusive `end` with the last visible row, so it
 * is one row more generous than the rows actually below the reader. The
 * margin is a threshold, not a count.
 */
export function shouldMoveWindow(current, wanted, first, last, margin = WINDOW_MARGIN) {
  if (!current) return true;
  if (current.start === wanted.start && current.end === wanted.end) return false;
  const nearTop = Number(first) - current.start < margin;
  const nearBottom = current.end - Number(last) <= margin;
  const oversized = (current.end - current.start) - (wanted.end - wanted.start) > margin;
  return nearTop || nearBottom || oversized;
}
