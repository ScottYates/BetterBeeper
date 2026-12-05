# Search results in their own window

Date: 2026-12-04
Status: approved, ready for an implementation plan

## Problem

Searching inside a conversation finds the hits and then throws the list away.
The row under the thread header says `3 of 12` and marks the matches in the
conversation, and the only way through them is Enter, Shift+Enter or the two
arrows. To see what was found, and to pick one, the reader has to walk the
whole list one step at a time.

The ask: collect the found sections into a dialog of their own, and let a
click on one simply scroll the conversation to it. The dialog is a separate,
draggable window.

## Goals

- See every hit at once, in reading order, and reach any of them with one
  click.
- Keep the list out of the conversation's way: it is a window of its own, not a
  panel drawn over the thread.
- Never move the reader anywhere they did not ask for.
- Leave the in-thread search exactly as it is.

## Non-goals

- No change to how hits are found: the same two sources, the same substring
  rule, the same merge, the same order.
- No change to the sidebar search.
- No change to the thread's search row. The counter, the arrows, Enter and
  Shift+Enter, and the marks in the conversation all stay.
- No search box in the dialog, and no new search syntax. The query is typed
  where it is typed now.

## Decisions taken

| Question | Answer |
| --- | --- |
| What kind of window? | A real second window: framed, movable, resizable, always on top. |
| What is a found section? | One row per matching message, oldest first. |
| Does the in-thread stepping go? | No. The dialog is an extra list, and a click in it moves the same current hit. |
| When does it open? | By itself, as soon as a search has hits and the dialog is not already open. It never takes focus, and closing it does not stop the next search from reopening it. |

## What already exists

| Piece | Where | Note |
| --- | --- | --- |
| The hit list | `src/renderer/js/thread-search.js` | `hits` is one normalised row per matching message: `chatID`, `id`, `text`, `ts`, `senderID`, `senderName`, `source`. Oldest first. |
| Landing on a hit | same | `goTo(index)` pages the thread back to a hit that is not drawn, fetches one only Beeper knows, scrolls it into view, marks it current, and writes the note when it cannot. |
| The highlighter | same | `highlightIn(root, query)` walks text nodes and wraps matches in `mark.ts-hit`; `markCurrent(index)` marks the current one. |
| A second window | `src/main/main.js` | `openImageViewer` creates a `BrowserWindow` with `show: false`, shows it on `ready-to-show`, and hands focus back when it closes. |
| A page of its own | `src/renderer/viewer.html` | Its own CSP, its own stylesheet, `<script type="module">`. |
| The relay | `src/main/ipc.js` | `register({ getWindow, openImageViewer, applyTextScale })`, and a `broadcast(channel, payload)` that pushes to the main window. |
| A check for a second window | `tools/viewer-check.js` | Loads the page in a `BrowserWindow({ show: false })` and drives real pointer events, so nothing reaches the desktop. |
| The API check | `tools/api-surface-check.js` | Asserts every request channel the preload exposes has an `ipcMain.handle`, and that every `window.beeper.*` and `api.*` the renderer uses exists. |

## The interface

```
+--------------------------------------------+
| Matches in Alice                       [x] |
| 12 matches for "battery"                   |
+--------------------------------------------+
| Alice - 4 Mar                              |
| the spare battery is in the drawer         |
|                                            |
| You - 11 Mar                               |
| did you find the battery pack?             |
+--------------------------------------------+
| Could not show that match.                 |
+--------------------------------------------+
```

| Element | Id | Behaviour |
| --- | --- | --- |
| Heading | `#results-title` | The conversation's name. |
| Summary | `#results-summary` | `12 matches for "battery"`, `1 match for "drawer"`, `No matches`, or `Searching...`. |
| List | `#results-list` | One row per hit, oldest first. |
| Row | `.result-row` | Carries `data-hit-id`. Sender (`You` for the reader's own message, `Unknown` when the hit has no name), the time the message was sent, and the message text with the matches marked. Clicking it reveals that hit. |
| Current row | `.result-row.is-current` | The hit the conversation is showing. |
| Note | `#results-note` | Says so when a hit could not be shown. |

The rows are the search's own hits, in the search's own order, so the dialog
and the counter can never disagree about how many there are or which is which.

## What a click does

A click sends that hit's id to the main window, which runs the reveal it
already has: page the thread back if the row is not drawn, fetch it if only
Beeper knows it, scroll it into view, mark it current. The reader is not moved
anywhere else, and the click does not close the dialog.

A hit that cannot be shown is said so in both places - the thread's note and
the dialog's - and the reader stays where they are.

## Who owns what

The main window keeps the search and the reveal. The dialog is a list and
nothing else: it holds no state of its own, so it cannot disagree with the
thread. The main process owns the window and relays between the two.

| Channel | Direction | Payload | Purpose |
| --- | --- | --- | --- |
| `search:results:show` | main window to main | `{ chatID, chatTitle, query, hits, currentID }` | Create or update the dialog. Never takes focus. |
| `search:results:state` | main window to main | `{ chatID, currentID, failedID }` | Relayed to the dialog as a state push. `failedID` is null unless the last reveal attempt failed. |
| `search:results:close` | main window to main | none | Close the dialog: the search closed, or the chat changed. |
| `search:results:current` | dialog to main | none | The payload the dialog missed, asked for on load and on reload. |
| `search:results:goto` | dialog to main | the hit id, as a string | Relayed to the main window as `search:results:reveal`. |
| `search:results:reveal` | main to main window (push) | `{ chatID, id }` | The main window reveals that hit. |
| `search:results:update` | main to dialog (push) | `{ kind: 'payload', ... }` or `{ kind: 'state', ... }` | One channel for both, so the dialog's preload stays at three entries. |

- The main window's side is `window.beeper.search.resultsShow` /
  `resultsState` / `resultsClose` and `window.beeper.on.searchResultsReveal`,
  mirrored in `src/renderer/js/api.js` so `check:api` stays honest.
- The dialog gets a preload of its own, `src/preload/search-results.js`,
  exposing exactly three things under a name of its own (`current`, `goto`,
  `onUpdate`). It deliberately does not expose `window.beeper`: this window has
  no business reaching the chats, the messages or the settings, and
  `check:api` would otherwise demand those channels of the main preload.
- The payload is stored in the main process, so a dialog that loads late, or
  is reloaded, asks for it rather than being sent it into a page that is not
  listening yet. The main process adds `theme` from settings; the main window
  adds `isSelf` to each row, because a hit from the store carries a sender id
  and no `isSender`. Neither changes the count, the order or the ids.
- `revealHit(id)` is a new export of `thread-search.js`: it finds the hit by
  id, makes it current, and hands it to the existing `goTo`. Nothing about
  landing on a hit is written twice.

## The window

| Option | Value | Why |
| --- | --- | --- |
| `width` / `height` | 420 x 560 | A list, not a document. |
| `frame` | true | A title bar to drag, and a close button. |
| `movable`, `resizable` | true | "Draggable", and a long list wants a taller window. |
| `alwaysOnTop` | true | It serves the chat window; it must not fall behind it. |
| `skipTaskbar` | true | It belongs to the open conversation, not to the taskbar. |
| `parent` | the main window | It goes away with the app window. |
| `show` | false, then `showInactive()` on `ready-to-show` | Opening it must not take the caret out of the composer while a query is being typed. |
| `title` | `Matches in <chat>` | |

The bounds are remembered in settings under a key of their own
(`searchResultsBounds`, never the main window's `windowBounds`), with the same
geometry rules `window-bounds.js` applies, and default to the right-hand edge
of the main window's work area. Re-searching updates the dialog in place: no
second window, and no focus change.

## What stays in the thread

The search row keeps working exactly as it does now: the box, `3 of 12`, the
two arrows, Enter and Shift+Enter, the marks in the conversation, and the note.
A click in the dialog moves the same current hit, so the counter follows the
dialog and the dialog follows the counter.

## The highlighter

The dialog marks the same words the thread marks, so the marking has one
implementation. `thread-search.js` imports `api.js` and `state.js`, which a
list window has no use for, so the pure parts move to a module of their own,
`src/renderer/js/search-highlight.js`: `termsOf`, `matchesQuery`,
`highlightIn`, `clearHighlights` and the hit class. `thread-search.js`
re-exports them, so `check:threadsearch` keeps working, and the dialog
imports the new module. The check itself did not stand still: it grew by
fourteen cases, and its red proof grew by eight mutations, a baseline gate
that refuses to run against a suite that is not green, and a `--dry-run`.

## Failure handling

| Situation | Behaviour |
| --- | --- |
| A first search with no hits | No window opens. There is nothing to list, and the thread's counter already says `No matches`. |
| A search that finds nothing while the dialog is open | The summary says `No matches` and the list is emptied. |
| The query is cleared | The dialog closes: the search is over. |
| A hit cannot be shown | Both notes say so; the reader is not moved. |
| The user closes the dialog | Only the dialog closes. The search, the marks and the counter stay, and the next search reopens it. |
| The search closes, or the chat changes | The dialog closes with it: the hits belong to that conversation. |
| The main window closes | The dialog closes. |
| A stale hit id arrives | Ignored. The dialog and the thread cannot be a search apart. |

## Testing

Nothing here may put a window on the desktop, so the window itself is read
from source rather than opened.

- `check:threadsearch` gains cases for `revealHit(id)`: it pages back to a hit
  that is not drawn, it fetches a hit only Beeper knows, it marks that hit
  current, and it writes the note and moves nobody when the hit cannot be
  shown. It also asserts that a stale id is ignored.
- A new `check:searchresults` loads `search-results.html` in a
  `BrowserWindow({ show: false })`, the way `check:viewer` does, and asserts:
  the heading, the summary and one row per hit come from the payload; the
  matched words are marked and only those; the rows are in the payload's
  order; a click sends exactly that hit's id; the current row is marked when
  the state push arrives; the note appears when a reveal failed; and the
  dialog's preload exposes exactly its three entries.
- The main-process plumbing is asserted from source text, the way
  `check:chatfilter` does: the window options above, the remembered bounds, the
  `showInactive`, the close on search close and on chat change, and the relay
  in both directions.
- `check:api` needs no change; it is run to prove the new main-window channels
  have handlers and mirrors.
- `tools/thread-search-redproof.js` gains mutations for the new rules, each
  named after the case that must go red.

## Known limitations

- A click in the dialog takes the OS focus, so the composer loses the caret;
  click back into the chat to type. That is what a second window costs.
- The dialog lists what the search found: the local store's 500 most recent
  matches and Beeper's 20. A conversation with more matches than that shows
  the most recent 500, in reading order.
- A hit only Beeper knows about is drawn on its own until the history refresh
  brings its neighbours home. The dialog does not change that.
- The dialog is one conversation's search. Searching every conversation at
  once is the sidebar's job and stays there.
