# Design: draw a window over a large conversation

Date: 2026-12-05
Status: direction approved by Scott on 2026-12-05. He chose a bounded drawn
window, eviction of drawn rows only, search able to reach any hit in the
conversation, and named scrolling a long chat as the worst symptom.

## Problem

A conversation with a large history is drawn in full, and several per-redraw
costs scale with the whole conversation rather than with what is on screen.

Measured on Scott's machine on 2026-12-05:

- 34,874 messages across 237 chats. Two conversations hold 10,705 and 10,483
  messages, which is 61 percent of all of them.
- One row is 10 to 20 elements, so a 10,705-message conversation is roughly
  150,000 DOM nodes.
- One renderer grew from 1.47 GB to 2.15 GB while a search was being tested.

The costs that scale with the whole conversation:

- `renderAll()` (thread.js:1230) clears the list and rebuilds every row on
  every redraw, including redraws caused by a typing indicator or a read
  receipt.
- `captureViewportAnchor()` (thread.js:2471) walks every row calling
  `getBoundingClientRect()` until it finds the top of the viewport.
- `renderableMessages()` (thread.js:2325) filters the whole array, and is
  called several times per redraw plus once per page inside
  `loadHistoryUntil()`.
- `threadSignature()` (thread.js:1342) builds a string over every message.
- `loadHistoryUntil()` (thread.js:2384) pages up to 400 pages of 50 messages,
  and the conversation search calls it, so one search can pull 20,000 rows
  into the DOM.

## Constraint

No history is removed. `history.db` keeps every message and so does
`state.messages`. Only what is drawn is bounded; anything outside the drawn
window is read back from memory or from disk on demand.

## Design

### The drawn window

The thread keeps a window over `renderableMessages(chatID)`:

- `WINDOW_ABOVE = 250` rows above the first visible row
- `WINDOW_BELOW = 150` rows below the last visible row
- the reader's own visible rows are drawn on top of those, so the drawn count
  is a screenful plus 400: about 412 to 420 rows once the window has moved

The window is recomputed when the reader scrolls and when the list is redrawn.
`renderAll()` draws `messages.slice(windowStart, windowEnd)` and nothing else.

The window size is a constant, not a setting. It is tuned by measurement.

### Eviction keeps the reader's place

Rows outside the window are removed from the DOM. The reader's place survives
because the anchor that already exists remembers a message id and its offset
(thread.js:2471 and :2514), and the anchor row is always inside the window.
`restoreViewportAnchor()` puts the same message back at the same offset after
the redraw, so the reader does not move when rows above them are dropped.

`renderedNodes` holds only the drawn rows, which is what `markEditing()` and
`markNotEditable()` already iterate.

### Scrolling up and down

Scrolling up past the top of the window extends it upward, first from
`state.messages` and then, when that is exhausted, through the existing
`hasMore` and `loadOlder()` paging into the store. Scrolling down past the
bottom extends it downward from `state.messages`.

The existing hint "Scroll up for earlier messages" and the
`messageList.scrollTop < 200` trigger (thread.js:385) keep working. The window
simply means the top of the drawn list is not the top of the conversation.

### Search walks the whole conversation

Scott's ruling: a search must reach any hit in the conversation.

That is compatible with a bounded window, because the hits come from the
store's chat-scoped search and not from the DOM. `goTo()` changes from "page
until the oldest drawn message is older than the hit" to:

1. If the hit's row is drawn, scroll to it as today.
2. If it is not drawn, read a bounded page of messages around the hit's
   timestamp from the store, upsert them, re-centre the window on the hit,
   redraw, and then scroll to it.

The store already indexes `(chatID, ts, id)` (message-store.js:54), so
"around a timestamp" is an index range read and not a scan. That needs one new
read in the message store and one new IPC channel, `history:around`, with a
check that proves it returns the right neighbourhood and nothing else.

If that channel is not added, re-centring has to page backwards from the
newest message until it passes the hit, which for a hit 10,000 messages back
is 200 pages of reads into `state.messages`. That is slower and grows memory,
but it never grows the DOM, so the window still holds. The channel is the
recommended path.

`loadHistoryUntil()` therefore stops accumulating rows and becomes a bounded
page-in around a target timestamp. The 400-page loop goes, and with it the
ability of one search to pull 20,000 rows in. It has two callers
(thread.js:595 and `goTo()` in thread-search.js), and both get the new
behaviour. The existing note "This match is further back than this chat has
loaded" stays for the case where the store genuinely cannot reach the hit.

`applyThreadSearchHighlights()` then marks only the drawn window, which is all
that can be seen. Stepping to a hit re-centres and re-marks.

### Per-pass work

The signature is computed once per pass, over the drawn slice.
`threadSignature()` covers the drawn window plus the window bounds, not the
whole conversation, so a change outside the window cannot force a redraw that
shows nothing new.

The filtered list is not cached across passes. `renderableMessages()` is
called once when the window is worked out and again when the window is moved,
and the scroll handler moves the window on every scroll event, so a long
conversation is filtered twice per scroll event.

### What is not needed

Incremental rendering, meaning building only the rows that changed, is not
part of this design. With a few hundred rows drawn, rebuilding the window is
cheap enough that diffing would add risk without a measurable gain. If
measurement after this work shows otherwise, it is a separate proposal.

## Files

- `src/renderer/js/thread.js` - the window, eviction, anchor, paging and
  per-pass caching.
- `src/renderer/js/thread-search.js` - `goTo()` re-centres instead of paging
  the whole way back.
- `src/main/message-store.js` and `src/main/ipc.js` - the bounded read around
  a timestamp and the `history:around` channel.
- `src/preload/preload.js` and `src/renderer/js/api.js` - the bridge entry and
  its mirror.
- `tools/thread-window-check.js` and `tools/thread-window-redproof.js` - new.
- `package.json`, `README.md`, `HANDOFF-betterbeeper.md` - the check scripts
  and what they prove.

## Risks

1. Eviction moves the reader. The anchor is the mitigation and the new check
   asserts it.
2. Features that assume every loaded message is drawn. `markRead()`,
   `markEditing()`, `hasSeenIndicator()` and the image claim cache are the
   ones to read before they are changed.
3. `check:scrollanchorredproof` covers the mechanism this design leans on. It
   must be re-run, and it takes 45 to 60 minutes.
4. The open search-window defect is not fixed by this design and must be
   re-verified after it, because `goTo()` changes.

## Checks

New `check:threadwindow`, proven red by `check:threadwindowredproof`:

- a 10,000-message conversation draws at most `WINDOW_ABOVE + WINDOW_BELOW`
  rows
- evicting rows above the viewport leaves the anchor message at the same
  offset
- scrolling up extends the window, from state first and then from the store
- a hit far back in the conversation is reached by re-centring, and is drawn
  and marked
- `state.messages` and `history.db` still hold every message
- `history:around` returns the neighbourhood of a timestamp and nothing else

Re-run after the change: `check:threadsearch`, `check:searchresults`,
`check:scrollanchorredproof`, `check:nowindow`, `check:syntax`,
`check:ascii`, then the full sweep.

## Out of scope

- Trimming `state.messages`. Scott chose drawn rows only; memory is measured
  again after this work before any such change is proposed.
- Virtual scrolling with a spacer and measured row heights.
- Any change to what is stored, synced or deleted.
