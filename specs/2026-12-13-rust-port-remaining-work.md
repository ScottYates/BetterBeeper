# Rust port: remaining work and progress

This file is the work list for stages 3 to 9 of
`2026-12-11-rust-gpui-port-design.md`, and the record of what is done. It is
updated in the same commit as each finished item. Work resumes from the first
item that is not marked done.

## Standing rules

- Commits are by Scott Yates <beernutz@gmail.com>, with only the change
  description. See the design doc and `RUST-RELEASE.md`.
- Each item: write the failing test, watch it fail, write the code, run the
  whole suite (`cargo test --workspace`), run
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`,
  and `node tools/ascii-check.js`.
- The Electron source in `src/` is the specification. Read the matching file
  before writing each item, and keep its wording for text the user sees.
- Each slice (a group of items that makes one usable feature) goes on its own
  branch from `main`. When the slice is green locally: push the branch, run
  the `Rust build` and `Rust screenshots` workflows on it, look at the
  screenshots, have one fresh reviewer read the whole branch, fix Critical and
  Important findings with a failing test first, then fast-forward `main`,
  push, and run `Rust release` on `main` with `publish=true`. Scott approved
  merging and publishing this way on 2026-12-12 ("always do this").
- Tags are created by the release workflow. Tags are not pushed by git.
- Each published slice bumps the version in the root `Cargo.toml`:
  `2.0.0-rc.N`.
- Attachments: only pictures, video and sound are opened. Other files are
  shown in their folder. A file named like a program is never launched.
- New screens get a demo switch (`crates/app/examples/demo.rs`) and a shot in
  `.github/workflows/rust-screenshot.yml`, with made-up data only.
- Report to Scott after each published slice: what is in it, what was
  checked, what is unverified, and what was deferred.

## Published so far

Only the three most recent pre-releases are kept on GitHub (Scott,
2026-12-13). The release workflow removes the older ones after each
publish; their tags stay.


| Version | Contents |
|---|---|
| rc.1 | Stages 1 and 2: core, connect screen, chat list, read-only thread, live updates |
| rc.2 | Settings dialog, menu bar, text size, update check, inline pictures, attachment opening |
| rc.3 | Live updates connect when Beeper names the stream with `http` |
| rc.4 | Picture viewer |
| rc.5 | Message box and sending |
| rc.6 | Message menu, reply, reactions, edit, delete for everyone |
| rc.7 | Attach files: button, paste, drop |
| rc.8 | Mute, pin, archive, mark unread; toasts |
| rc.9 | Share a message with other chats |
| rc.10 | Arrow keys open and step an edit |
| rc.11 | A reply quote jumps to its message; the edited message is a grey bubble with a blue line |
| rc.12 | Buttons beside a message: react, hide, delete on this device, more |
| rc.13 | Select text in a bubble and copy it |
| rc.14 | Quick filter over the chat list |
| rc.15 | Search over chats and messages in the sidebar |
| rc.16 | Search in the open conversation; paging back to a match |
| rc.17 | The results window of the conversation search |
| rc.18 | Save attachments: menu entry and row button |
| rc.19 | Picture menu: open, save, copy image, copy address |
| rc.20 | Animated GIFs: three loops, pause and play from the menu |
| rc.21 | A chat picture that is a GIF is not drawn |
| rc.22 | The list of the people in a chat |
| rc.23 | New chat |
| rc.24 | Contacts in the share dialog |
| rc.25 | Jobs panel |
| rc.26 | MCP tools list, mark all read |
| rc.27 | View menu and filter button |
| rc.28 | Network marks |
| rc.29 | Window place kept across runs |
| rc.30 | Desktop notifications |
| rc.31 | Taskbar badge and flash |
| rc.32 | Spellcheck in the message box |
| rc.33 | Typing marks the chat read |
| rc.34 | Re-sync button, message network badge |
| rc.35 | One request for a chat on opening |
| rc.36 | Divider: double click and arrow keys |
| rc.37 | Edit menu, search entries, full screen |
| rc.38 | Emoji button and tooltips at the message box |
| rc.39 | Installer (setup.exe) beside the portable zip; icon in the program |
| rc.40 | The app downloads and installs a newer build itself, installed or portable |
| rc.41 | Four fixes from the sorted list: Tab in the message box, unsent text at sign-out, failed settings save, unreadable chat picture |
| rc.42 | Lines with links can be selected; notification sound; tooltip on the network badge |
| rc.43 | Scroll bars and right-button drag scrolling in every list; the results window has a frame, docks, and keeps its place |
| rc.44 | Direction and speed of right-button drag scrolling are settings |
| rc.45 | Typing under a dialog no longer reaches the message box; a second copy of the app leaves an update download alone |
| rc.46 | A text selection can be longer than what is on screen |
| rc.47 | Jump-to-newest button with a count, "New messages" line, "Select all in this chat", "Copy selection with names and times" |
| rc.48 | Alt+Up/Down between chats (Shift: unread only), Keyboard Shortcuts under Help and F1, right-click menu on chat rows, a chip per network |
| rc.49 | Retry and Delete on a failed send, a small picture on the chip of a waiting picture, compact rows, Settings says "Saved" before it closes |
| rc.50 | A click on a reply quote reaches a message that is not loaded; a far message is read towards a thousand messages at a time |
| rc.51 | "Minimize to the notification area": an icon with the unread count that a minimized window goes to |
| rc.52 | Videos play in a player window of the app, through libmpv carried in the program |
| rc.53 | One copy of the app at a time: starting it again shows the window of the copy that runs |
| rc.54 | A picture is known by its bytes: it opens in the viewer or the system's app whatever its file is called, and not in its folder |
| rc.55 | A picture that is not drawn shows its file name, and the picture menu copies it |
| rc.56 | A snapped main window reopens at the size it was closed at; the video player reopens where it was left |
| rc.57 | A window on a display scaled differently from the primary one reopens at its size |
| rc.58 | A window reopens at exactly its place and size on any display; the picture viewer has a frame, moves, and keeps its place |
| rc.59 | The heading that names the view is never cut short; the buttons go under it when both do not fit |
| rc.60 | Mute a chat for 1 or 8 hours; start at sign-in; the search results window put right on another display |
| rc.61 | Go to a chat by name (Ctrl+T), a Drafts view, go to a date in a chat (Ctrl+G) |
| rc.62 | The picture viewer steps to the chat's other pictures with the arrows |
| rc.63 | Playback speed and hardware decoding in the player; HEIC and AVIF pictures drawn in the chat |
| rc.64 | A notification choice for each chat; a chat exported to text or HTML |
| rc.65 | Pictures in a chat export |
| rc.66 | A setting to put pictures inside an exported page |
| rc.67 | Reaction counts put right; favourite reactions by key; no HTML tags in the chat list |
| rc.68 | A reaction of ours no longer counted twice when Beeper lists us under another id |
| rc.69 | Reactions on Google Voice, sent and read as text messages |
| rc.70 | Quiet hours and a pause; reminders about messages; snoozed chats |
| rc.71 | Chat details in the members dialog |
| rc.72 | Quick replies with the texts sent most often; emoji found by name; send later |
| rc.73 | Starred messages; pictures and videos of all chats; several messages picked at once; an editor for favourite reactions |
| rc.74 | Fixes from the review of rc.70 to rc.73: no second send of a message set for later; snoozed chats come back with the window in front; mornings on the right day when clocks change; no pictures lost between pages |
| rc.75 | The emoji list in the favourite-reactions editor is shown whole |
| rc.76 | A chat's last message of several lines no longer spills over the row above |
| rc.77 | A chat with no stored history shows its newest messages at once; the rest is fetched behind it |
| rc.78 | Blank lines in a message are kept and shown |

## Stage 3: composer

Electron sources: `thread.js` (`sendCurrent`, reply, reactions, context menu,
drafts), `composer-edit.js`, `composer-edit-rules.js`, `share.js`,
`share-queue.js`, `chat-actions.js`. Core already has `messages_send`,
`messages_edit`, `messages_delete`, `messages_react`, `messages_unreact`,
`assets_upload`, `composer_edit_rules`, `share`, `share_queue`.

Slice 3a (rc.5): message box and sending.
- [x] 3a.1 `model/composer.rs`: when Enter sends, what is sent, failure
  wording, the bubble shown before Beeper answers.
- [x] 3a.2 `ThreadStore::send_text`: bubble first, then `messages_send`;
  rekey on the answer; on error mark the bubble failed, say what is known,
  and hand the text back only when the send surely failed. Read-only chats
  refuse with the Electron wording.
- [x] 3a.3 Message box under the thread: multi-line, grows to 8 rows,
  "Write a message..." placeholder, Send button, Enter by the
  `sendOnEnter` setting, Ctrl+Enter always, focus on opening a chat.
- [x] 3a.4 A notice line for send problems (the Electron app's toasts).
- [x] 3a.5 Drafts: the text typed in a chat is kept per chat while the app
  runs, as in the Electron app (check `thread.js` for whether it is saved to
  Beeper's draft).
- [x] 3a.6 The demo shots show the box. A pending bubble is not in the demo
  data.

Notes on 3a: the Electron app has one box for all chats; here each chat keeps
its own unsent text while the app runs. Escape in the box closes the chat, as
Escape did before the box existed.

Slice 3b (rc.6): acting on a message.
- [x] 3b.1 Message menu on right click: Reply, React, Copy text, Edit,
  Delete for everyone, Copy message ID, in the Electron order. "Share with..."
  and the download entries come with slices 3c and 5.
- [x] 3b.2 Reply: line over the box, cancel, `replyToMessageID` on the send,
  Escape cancels.
- [x] 3b.3 Reactions: the picker with the sixteen reactions, add and remove,
  the chips under a message toggle on click.
- [x] 3b.4 Edit: the box becomes the editor, Send becomes Save, Escape and
  the X cancel, the edit is written to the local history.
- [x] 3b.5 Delete for everyone: asks first, then `messages_delete`.
- [x] 3b.6 Copy text and copy message ID.

Slice 3b2 (rc.10 for 3b2.1 and 3b2.4): the rest of acting on a message.
- [x] 3b2.1 Up and Down arrows in an empty box step through own messages to
  edit (`handleArrow`, `stepEdit`, `explainNoEdit` and its wording in
  `composer-edit.js`); the "editing" and "not editable" marks on the bubble.
- [x] 3b2.2 Buttons beside a message while the pointer is on its row:
  React, Hide message, Delete on this device, More (`wrapMessageRow`). A
  folded message is one line that opens again on a click. Both choices are
  saved in the settings (`hiddenMessages`, `deletedMessages`).
- [x] 3b2.3 Select text within a bubble by dragging, and copy it with
  Ctrl+C (the component library's window selection). A line with a link in
  it is not selectable: the link takes the click.
- [x] 3b2.4 A click on a reply quote goes to the message it answers and
  lights it. The Electron app has no such click; Scott asked for it on
  2026-12-13. A message that is not loaded is said to be too far back;
  fetching it comes with stage 4.4.
- [x] 3b2.5 The message being edited is a grey bubble with the accent line
  round it (Scott, 2026-12-13). The Electron style sheet keeps the bubble's
  own colour.

Slice 3c (rc.7): attachments.
- [x] 3c.1 Attach button and file picker, chips for the files that wait,
  one attachment per message in sequence as in `sendCurrent`.
- [x] 3c.2 Paste a picture or files from the clipboard (25 MB limit); drop
  files on the thread (100 MB limit).

Slice 3d (rc.8): chat actions.
- [x] 3d.1 Thread header buttons: mute, pin, archive, mark unread
  (`renderHeader`, `togglePin`, `patchChat`, `archiveActive`,
  `markActiveUnread`, `chat-actions.js`). Archive is confirmed with Beeper
  and kept here when Beeper ignores it.
- [x] 3d.2 Archive button on a chat list row, shown on hover.
- [x] 3d.3 Toasts: a short line over the bottom of the window that goes
  away by itself.

Slice 3e (rc.9): sharing.
- [x] 3e.1 "Share with..." in the message menu and the share dialog: text
  to edit, search, chats to tick, the run with stop, retry and "send the
  rest", the toast (`openSharePicker`, `share.js`, `share-queue.js`).
- [x] 3e.2 Contacts in the share dialog: a search also finds contacts of
  the first connected account; ticking one starts a chat with it when
  the run reaches it, in the account the contact was found in. The
  Electron app starts it in the account of the chat the message is from,
  which can be another one.

Also still to port from the header and sidebar (stage 6 unless noted):
members button, re-sync button, thread search button (stage 4), filters,
mark all read, new chat, emoji button in the message box.

Then slice 3b2 above, then stage 4.

## Stage 4: search

Electron sources: `sidebar.js` (search box, chat filter), `search-results.js`,
`search-nav.js`, `search-highlight.js`, `thread-search.js`, `find-shortcut.js`.

- [x] 4.1 Quick filter: typing with no chat open narrows the chat list by
  name. The box shows what was typed and a count, and goes away with
  Escape or when it is emptied (`startChatFilter`, `chat-filter.js`).
- [x] 4.2 Sidebar search over chats and messages: the magnifier and
  Ctrl+K (Ctrl+F with no chat open), the box with count, arrows and scope,
  results from Beeper and the local store, Enter steps, a click opens the
  chat, at the message for a message that is loaded.
- [x] 4.3 The results window: the matches of the conversation search in a
  small pop-up window that stays over the app, with sender, time and the words
  marked. A click goes to the match. It opens when an answer brings
  matches and closes with the search. Its place is not saved yet (stage
  7, with the main window's).
- [x] 4.4 Search in the open conversation: Ctrl+F and the header button,
  the box with count, arrows and close, matches from the local store and
  (for one word) from Beeper, oldest first, the words marked in the
  bubbles. Going to a match pages back to it when it is not loaded, with
  nothing skipped; so does a message result of the sidebar search.

## Stage 5: rest of media

Electron sources: `gif-player.js`, `download.js`, `media-kind.js`, the media
parts of `thread.js`.

- [x] 5.1 Animated GIFs play inline, with the Electron app's play and pause
  rules: three loops, then the last frame; the picture menu pauses or plays
  without end; a GIF that is not drawn does not run. The redraw comes when
  the next frame is due. The frames are let go when the chat is left, and
  a paused GIF is still paused on return.
  Every picture file in a thread is checked first, and a GIF is unpacked
  by the app within limits: 64 MB of frames and 1200 frames for one GIF
  (past that, or for a file over 16 MB, the first frame is shown), 256 MB
  for all of them (the ones drawn longest ago are read again when needed),
  one file read at a time. A GIF that cannot be read within the limits is
  named, not drawn, and is not given to the viewer.
- [x] 5.1b A chat or sender picture that is a GIF is not drawn (initials
  are shown). The Electron app draws it. The viewer is only given a GIF
  the thread read whole within its limits. Other kinds of picture still
  go to gpui's picture element unchecked.
- [x] 5.2 Video and audio rows: icon, name and size, opened in the system
  player (Scott's choice; the Electron app plays a video in place). The
  Electron app shows no duration and no thumbnail for a file row.
- [x] 5.3 Save an attachment to a place the user chooses: "Download
  attachment" / "Download all (N)" in the message menu, and a save button
  on a file row. The Electron app shows no progress either; a toast says
  when the file is saved.
- [x] 5.3b The menu on a picture (open, save, copy image, copy address).
  Sharing now refuses a file outside the media folders, as saving does.
  The "Play/Pause animation" entry comes with 5.1. The viewer has no
  such menu yet. Not checked on Windows: which apps accept the copied
  picture (gpui offers it as PNG, not as a bitmap).
  A video row has the save button already.
- [x] 5.4 Stickers, voice notes and link previews: the Electron app has no
  special drawing for any of them. A sticker is a picture and a voice
  note is a file row, here as there.

## Stage 6: people, new chat, jobs, tools

Electron sources: `modals.js`, `participants.js`, `contact-refresh.js`,
`jobs.js`, `network-icons.js`, `ui.js`.

- [x] 6.1 The list of the people in a chat, from a members button in the
  chat's header: the user first, then admins, then the rest by name;
  phone number, user name and tags; "and N more not shown". Phone
  numbers come from Beeper's own store a moment after the list opens.
- [x] 6.2 New chat: a button in the sidebar, Ctrl+N and "New Chat" in the
  Chat menu open a dialog with the account, a search of its contacts
  (after the typing has rested), the contacts picked, and Start chat.
  One contact makes a single chat; more make a group named after them.
  Accounts are a row of buttons, not a drop-down list.
- [x] 6.3 The jobs panel at the foot of the sidebar: what the background
  sync is doing ("Syncing 2 of 3", "Waiting on 1 chat", "Synced - N
  messages", failures), a row a chat with pages and messages fetched, at
  most six rows, and a caret that folds the list. A quick top-up gets no
  row; the list folds by itself four seconds after the work ends unless
  the caret was used. The bar under a row does not move.
- [x] 6.4 MCP tools list: "Show available MCP tools" in the settings opens
  a list of the tools Beeper's MCP server names, in place of the
  settings dialog. A reading that fails shows as no tools, as in the
  Electron app.
- [x] 6.5 Network marks: the badge on a chat's picture, in the list and in
  the chat's heading, shows the network's mark on its brand colour, or
  letters when there is no mark for it (24 marks and their names, made
  from the Electron app's `network-icons.js`). Not done: the badge on a
  message that came over another network than its chat. Tooltips are on
  every button that has one in the Electron app. The line above the
  message box stays a line where the Electron app shows a toast.
- [x] 6.6 The sidebar's heading: a mark-all-read button that is only there
  when a chat has something unread. It marks four chats at a time and
  says once how it went. The Electron app also fills a badge an account
  beside the name and keeps them hidden; they are not drawn here.
- [x] 6.7 The sidebar's heading is a menu of the views (Inbox, Unread,
  Archive). A filter button shows and hides the row of filters (All,
  Unread, Inbox, Archive); the row is hidden until asked for, and
  showing it moves on to the next filter, as in the Electron app. The
  Inbox filter leaves out low-priority chats. The chip of the filter
  that is on is lit; the Electron app lights "All" while "Inbox" is on.

## Stage 7: Windows integration

Electron sources: `src/main/*.js` (notifications, badge, flash, spellcheck,
window bounds, single instance, tray if any), `notification-click.js`,
`focus-read.js`, `type-read.js`.

- [x] 7.1 Window bounds kept across runs. No single instance: the
  Electron app has none (`main.js` never asks for the lock), so a
  second copy opens a second window there too.
- [x] 7.2 Desktop notifications by the saved settings; click opens the chat.
- [x] 7.3 Taskbar badge and flash. Windows only, as the flash is in the
  Electron app.
- [x] 7.4 Spellcheck in the message box. Windows only.
- [x] 7.5 Mark read on focus and on typing, by the Electron rules.

## Stage 8: updater and installer

Scott answered "yes to all" on 2026-12-14 to these three questions:
- Installer: NSIS as the Electron app's (built in the release workflow),
  installing beside the Electron app under its own name and id
  (`com.yates.better-beeper.rust`), per user, with a Start-menu shortcut
  that carries the id?
- Updater: download the installer from this repo's GitHub release over
  HTTPS, check it against the release's sha256 file, ask before
  installing, and hand over to a small helper that waits for the app to
  exit, as the Electron app does? The builds are not code-signed.
- Portable zip: update check only, with a link to the release page, as
  now?

Later the same day Scott changed the third answer: "Portable should be
able to update itself from the latest release executable." So a portable
copy also updates itself. The release carries the bare program as its own
file with a sha256 file. A portable copy downloads it, checks it, asks,
and a helper swaps the program after the app has closed and starts it
again. An installed copy uses the installer as answered.

- [x] 8.1 Updater that downloads and installs, with the asking step, for
  the installed copy (installer) and the portable copy (bare program).
  rc.40. The bar and Settings offer "Download and install"; the file is
  checked against its sha256 file; then "Restart and install" hands over
  to the helper, which is a copy of the app started with
  `--apply-update`. Differences from the Electron app: the helper shows
  no window while it works; a downloaded update is not installed when
  the app is quit another way, and is downloaded again after a restart.
  The first build that can update itself is rc.40, so the first update
  anyone can watch is rc.40 to rc.41.
- [x] 8.2 NSIS installer matching the Electron one; portable zip stays.
- [x] 8.3 Release workflow builds both.

## Stage 9: parity audit

- [x] 9.1 Walk the README and every Electron renderer and main file; list
  anything not ported; port or report it.
  Progress (2026-12-14): the README's Features section and the list of
  renderer and main modules are walked. Found and ported in rc.34: the
  re-sync button in the chat heading with its contact refresh
  (`refreshThisChat`), and the network badge on a message that came by
  another network than its chat (`messageAvatar`). Second pass, rc.36:
  `layout.js` (the divider's double click and arrow keys were missing,
  now ported), the settings dialog (every row of the Electron dialog
  has its row here), the "Check for new chats" button (present). Third
  pass, rc.37: the menus and shortcuts of both `main.js` files. Missing
  and now ported: Search and Search Chats and Messages in the Chat
  menu, the Edit menu, Toggle Full Screen with F11. Left out on
  purpose: Reload and the developer tools. Fourth pass, rc.38: every
  function of `sidebar.js`, `thread.js`, `viewer.js`, `ui.js` and the
  renderer's `main.js` was matched to the port, and every tooltip and
  label text of the Electron app was looked for in the port. Missing
  and now ported: the emoji button beside the message box, the second
  attach button, and the tooltips of the box's buttons. Fifth pass:
  `proxy-config.js` (the core's client never asks for a proxy), the
  README's Configuration, upgrade and shortcut sections (each has its
  part here), and "Behaviours that are easy to break". That last list
  was read by its headings: the ones about the web page do not apply,
  and for the others the code they concern was found in the port. They
  were not each tested again.
- [x] 9.2 Memory and start-up measurements against the Electron app.
  Measured by the "Rust measurements" workflow (`tools/rust-measure.ps1`)
  on a GitHub Windows runner, run 49409926614, the Rust app against
  Electron 1.39.3 run from source. Five runs each after one that is not
  counted, both on the connect screen because there is no Beeper there.
  Medians:

  | App | Window (ms) | Processes | Working set (MB) | Private bytes (MB) |
  |---|---|---|---|---|
  | Rust | 134 | 1 | 56.2 | 25.1 |
  | Electron | 550 | 4 | 323.6 | 155.2 |

  Memory: the Rust app holds about a sixth of the Electron app's.
  Start-up: the Rust app has its window after about 0.13 s, the Electron
  app after about 0.55 s. The first run of this measurement said 1.3 s
  against 0.8 s; that was the measuring script, which listed every
  process on the machine at each look. The two times are not the same
  moment: the Electron app shows its window once the page is ready to be
  shown, the Rust app's window can count before it is drawn. The Rust
  app's own record (`BB_STARTUP_LOG`) puts its first frame 5 to 30 ms
  after the window. Not measured: either app on a machine with a
  graphics card, and memory with chats loaded.
- [x] 9.3 Deferred findings below are closed or reported.

Stage 10 (switch in place, remove the Electron sources) waits for Scott's
word.

## Sorting of the deferred findings (9.3)

Done on 2026-12-14. The full lists stay below as they were written. This
is how they sort. Nothing in them stops the app from being used.

### Worth fixing before the word "feature complete"

Things a person will notice where this app is worse than the Electron
app, or plainly wrong:

1. Text selection: a selection cannot be longer than what is on screen
   (rc.13). gpui-base retires a selection when the text at either end
   is no longer drawn; the way round is one selection participant for
   the whole list with stable content keys, which is a piece of work of
   its own. Fixed in rc.42: a line with a link can be selected and
   copied, and the link still opens at a click.
   Fixed in rc.46: the message list is one selection participant and
   keeps the selection as two places in the chat's text, so it can be
   longer than the screen and is copied whole.
2. Fixed in rc.42: with the sound setting on, the app plays the
   system's notification sound with a notification. Whether it sounds
   right on a real desktop is unverified.
3. Fixed in rc.45: typing no longer goes into the message box while a
   dialog or a menu is open; the box gets the keyboard back when that
   closes. Fixed in rc.41: Tab no longer types a tab character.
4. Fixed in rc.41: unsent text no longer stays across a sign-out.
5. Settings: Save closes the dialog before the write is confirmed, and
   "Clear list" clears before the save (rc.2). Fixed in rc.41: a write
   that fails is said in a toast.
6. Fixed in rc.41: a chat picture that cannot be read gives way to the
   initials.
7. AltGr characters do not start the quick filter, which matters on
   keyboards that need AltGr for letters (rc.14). The rule is the
   Electron app's (`isFilterableKey` refuses Ctrl and Alt), but Chromium
   may report an AltGr character without Ctrl and Alt, so the Electron
   app may accept it. Needs a real keyboard with AltGr to tell.
8. Conversation search reaches a far match by reading every page between,
   and gives up beyond 5000 messages (rc.16). The Electron app draws a
   window of rows around the match from its local history
   (`history.around`) and does not keep the chat as one unbroken list.
   Doing the same here means a windowed message list, which is a piece
   of work of its own.
   Better in rc.50: the way to a message is read a thousand messages at
   a time, up to twenty thousand back, and a click on a reply quote
   uses it. The chat is still one unbroken list, so every message on
   the way is loaded and stays loaded.
9. Fixed in rc.42: the network badge names its network under the
   pointer.
10. Better in rc.45: a starting copy of the app removes only files in
    the update folder that are an hour old, so another running copy's
    download in progress is left alone. A download that has waited more
    than an hour for "Restart and install" is still removed by another
    copy that starts; the update then fails with a message and is
    offered again.
11. Two sends in quick succession can interleave their messages; a send
    that fails after a sign-out is reported as arrived (slices 3a, 3c).

### Needs a look on a real Windows desktop

Only Scott can do these. Each is one glance:

- Notifications: that one appears, and that a click opens the chat.
- The taskbar button: the unread badge and the flash; one button, not
  two, for a pinned shortcut made by the installer.
- Spellcheck: the underlines and the suggestions menu.
- The window's place after a restart, on a second monitor and at 125% or
  150% scale. Full screen (F11).
- The installer's pages (a shown install was never run), and SmartScreen
  on the unsigned files.
- The updater from one build to the next: Download and install, Restart
  and install, the toast after the restart. For a portable copy too.
- The save dialog, the picture menu's Copy image, drag and drop of files,
  pasting a picture.
- Tooltips, the look of a text selection, the four hover glyphs, the
  network marks at 100% scale.
- Typing with an input method or dead keys, if one is in use.

### The same in the Electron app

Listed below with "as in the Electron app" or "the Electron app does the
same". They are parity, so they stay: the failed-message queue, pending
bubbles offering actions Beeper refuses, an edit overwriting unsent text,
the archive that can come back, the filter matching titles, folded lines
showing stored text, a GIF playing without end, sharing to a chat and the
same person twice, the empty group title, and the others so marked.

### Small differences in look or wording

Toast durations, the scope button in place of a drop-down, row styles in
the results window, paddings and sizes (the heading picture is 38 pixels,
not 46), the order of the heading's buttons, wording of a few toasts. To
be fixed on request; none changes what can be done.

### Tests and measurements that are missing

Each review lists what it could not test or did not see fail first. They
do not change the app. The two that matter most: the flaky tools test
(about 1 run in 12) and the open-chat test that timed out once under
load; neither cause is known.

### Not fixed and not planned

- `wss` cannot connect: Beeper's local address is `ws`.
- Memory limits inside gpui's picture element for animated WebP and for
  chat pictures: needs a change in gpui.
- The installer never asks for administrator rights; a per-user install
  does not need them.

## Deferred findings

From the rc.2 review:
- Save closes the settings dialog before the write is confirmed; a failed
  write is silent.
- "Clear list" clears before the save completes.
- Turning automatic update checks on takes effect at the next daily tick.
- `Service::update_check` is unused.

From the viewer review:
- `wss` cannot connect (tokio-tungstenite has no TLS feature).
- A drag stops while the pointer is over the toolbar.
- No touchpad pinch.
- No test sends a real scroll event or clicks a toolbar button.
- Whether focus returns to the main window when the viewer closes is
  unverified.

From the chat actions review (slice 3d):
- Pin is kept in this app's settings only. The Electron app also sends
  `isPinned` to Beeper, which drops it.
- An archive whose check could not reach Beeper says "Chat archived" and can
  come back at the next refresh. The Electron app does the same.
- The answer to an action that arrives after a sign-out still shows its
  toast, and an ignored archive is still saved.
- A live refresh that lands between a mark-unread request and its answer
  can mark the chat read again.
- The buttons do not show that an action is on its way (an ignored archive
  takes about two seconds).
- The tooltips are not verified on a real display; a screenshot cannot hover.
- One archive test waits the real two-second check.

From the attachments review (slice 3c):
- After a failed message the rest of its queue is lost, and a file-only
  bubble reads "[text]" with no file name. The Electron app does the same.
  The unsent files could go back as chips.
- Two sends in quick succession can interleave their messages.
- The picker attaches to the chat that is open when it closes.
- The focus does not return to the box after attaching.
- Drop: the tint covers only the message list; no hint text; a drop with no
  chat open or on the chat list does nothing. No tooltips on the paperclip or
  a chip's remove.
- The chip strip has no height limit.
- Pasted pictures are all named `pasted-image.<ending>` (the Electron app
  numbers them).
- The Paste action route, the drop route and the picker have no test; the
  methods behind them do. Which picture format Windows puts first on the
  clipboard is unverified.
- Core reads a whole file into memory to upload it (now limited to 100 MB).

From the message actions review (slice 3b):
- Escape with the focus outside the thread (in the sidebar) closes the chat
  before a message menu or the delete question.
- A pending or failed bubble (`~txn:` id) offers Reply, React and Delete,
  which Beeper refuses. The Electron app does the same.
- Starting an edit overwrites unsent text in the box for good, and a failed
  send loses its reply target. The Electron app does the same.
- The click that closes a message menu also acts on what is under it.
- The delete question's button is accent coloured, not red. No "Copied"
  notice. The cancel tips are not shown. No "Edit your message" placeholder.
- A deleted message is kept in the local history as "This message was
  deleted", not removed.
- No test drives the right click, the overlay or the key route with real
  input events.

From the message box review (slice 3a):
- Typing still goes into the box while the settings dialog or a menu is open
  (sending is refused). The dialog should take the focus and give it back.
- After a sign-out during a send, or a removed chat, a failed send is
  reported as "the message arrived".
- Tab types a tab character into the message.
- Unsent text and the box survive a sign-out into the next account.
- With sendOnEnter off, Enter then Ctrl+Enter on an empty box leaves a line
  break in it.
- No test presses real keys in the box; `enter` and `send` are called
  directly. IME confirmation with Enter is unverified on a real system.

From the rc.9 review (share):
- A run that is lost (a panic, the service shut down) closes the dialog as
  if it had succeeded, with an empty toast.
- `ShareStore::toggle` accepts the key of any chat, also a read-only,
  archived or source chat. The dialog offers none of these.
- Closing the dialog during a run would not stop the run. No path does this
  today: Cancel and Escape are Stop while a run is busy.
- A ticked chat can lose its row to a newer chat with the same title and
  network. The Electron app does the same.
- During a retry, rows that are not part of the retry read "Waiting".
- After the dialog closes the keyboard is on the window, not in the message
  box.
- Parity details: the row's second line is the bare network (Electron:
  "Chat on <network>"), rows have no avatars, the cursor starts at the start
  of the text, the text is entity-decoded, only the loaded chats (about 200)
  can be picked.
- The list is built more than once per draw (1.75 ms in a debug build with
  200 chats).
- The stop test presses Stop in the same step as Send. Missing tests:
  sharing a message with files on the app side, Escape as Stop during a run,
  input ignored while busy, a ticked chat that disappears, a second retry.
- The settings dialog probably lets Tab reach the message box behind it, as
  the share dialog did. Not checked.
- Unverified: the nested scroll areas, the layout at large text, and whether
  the real Beeper accepts the upload answer as the attachment.

From the rc.10 review (arrow keys):
- A jump to a message below the view can land short after a far jump up,
  and a jump shows the message at the edge, not in the middle. Matters for
  stage 4.4.
- The refusal toasts stay 2.6 seconds; Electron shows them for 4.5.
- Each bubble sits in a 1 px frame, so rows are 2 px taller than in rc.9.
  The frame's corners do not follow a collapsed bubble.
- The key test has one own message, so its second half cannot fail. No test
  steps with real keys or presses Down. Nothing tests the scroll in the
  view or the marks in the draw.
- The Up key under an IME and on macOS is unverified.

From the rc.12 review (hover buttons, quote click):
- A quote of a message deleted here still shows its text, and a click on it
  says the message is too far back.
- A menu that is open on a message stays open if the message is deleted
  here by another path. The buttons close the menu first.
- The toasts for hide, show and delete show at once for 2.6 seconds;
  Electron shows them after the save, for 1.4 and 1.8 seconds. A fold or a
  local delete that could not be saved is not reported.
- A folded line has no hover colour. The small "Hide this message" button
  beside a folded line in the Electron app is not ported.
- A folded line shows the stored text (`&amp;`), as the Electron app does.
- The demo switches after BB_DEMO_SHARE are missing from the comment at the
  top of `examples/demo.rs`.
- Untested: the colours of the grey edit bubble, the click wiring of the
  quote and of the folded line.
- Unverified: how the four glyphs draw on Windows, and touch input (the
  buttons need a pointer on the row).

From the rc.13 review (select text):
- A selection is dropped when either of its ends scrolls out of view, so it
  cannot be longer than what is on screen. The list draws only visible
  rows. Holding a selection handle per message in the view would fix it.
- A line with a link in it cannot be selected, and is skipped in a copy.
  Blank lines, list bullets and quote bars are not copied.
- The sender name, the time, a reply quote, a folded line and the notes
  ("This message was deleted") cannot be selected.
- After an edit, a selection stays at the same place over the new text.
- Unverified: the look of a selection, the pointer shape over text,
  scrolling by dragging to the edge of the list, and Cmd+C on macOS.

From the rc.14 review (quick filter):
- AltGr characters (reported by Windows as Ctrl+Alt) do not start the
  filter. Dead keys and input methods are unverified on a real keyboard.
- The filter matches the chat's title, not the drawn label: a note chat
  drawn as "Note" does not match "note". The Electron app does the same.
- The filter box does not follow the text size setting. The other text
  boxes do not either.
- `Sidebar::set_filter` called from code leaves the box's text as it was.
  Only a test calls it that way.
- No test has a filter and an open chat together.

From the rc.15 review (sidebar search):
- The scope is one button that goes round All, Chats, Messages. The
  Electron app has a drop-down.
- The marker (Enter, the arrows) only marks a result. Opening is by click,
  as in the Electron app.
- A message result shows initials, not the chat's picture.
- The results are built again on every draw (up to 120 rows). Cache them
  per search if the sidebar gets slow.
- Marks differ from the Electron app in rare cases: a query of one emoji is
  not marked, and a few letters fold their case differently.
- The wording of the toast for a failed search ("chat search: ...") is this
  port's; the Electron wording was not looked up.
- The test for a stale answer passes half the time without the guard. The
  fake cannot hold a request and release it later.
- After Escape takes a search off with a chat open, the keyboard is on the
  window, not in the message box. The Electron app does the same.

From the rc.16 review (conversation search):
- Going to a match reads older pages one after the other (50 messages
  each, at most 100 pages). The Electron app moves a window onto the match
  without reading what is between. A match more than 5000 messages back is
  said to be too far back. Speed on a long real chat is not measured.
- A match only Beeper knows is shown from a fetched copy when the stored
  history does not lead to it. What was round it is fetched afterwards
  (`history_refresh`), so the thread can show it next to much newer
  messages until then.
- The match the arrows are on is lit across its row for 1.2 seconds. The
  Electron app keeps a mark on it.
- A match that cannot be reached is said in a toast, not in the search row.
- Marked in the Electron app and not here: sender names, reply quotes,
  folded lines, file names.
- A query in letters whose lower case is longer or position-dependent
  (a dotted capital I, a final sigma) is counted and not marked.
- Escape closes the search before a selection is dropped and before an
  edit is cancelled; the Electron app cancels the edit first.
- A page of only hidden messages does not move the paging forward, in a
  seek and in scrolling alike. A page that fails ends a seek with the "too
  far back" wording.
- The search tests wait 400 ms of real time for the catch-up instead of
  `history_drain`. The one-word test does not prove the merge.
- The tests of the search store were not run against stubs first.

From the rc.17 review (results window):
- The window is a pop-up with a title row of its own: it is moved by that
  row and closed by its button, and it cannot be resized. gpui's floating
  kind does not stay on top on Windows; the pop-up kind does. Its place
  is not saved (`searchResultsBounds`).
- Unverified on a real desktop: moving the window by its row, and that
  opening it leaves the keyboard in the search box.
- The list empties while a new question is searched for; the Electron app
  keeps the old rows until the answer.
- A match that could not be shown is not noted in the window ("Could not
  show that match."); a toast in the app says it.
- All rows are built on every draw (up to 520). Not measured in a release
  build.
- The row style differs a little from `search-results.css` (no accent
  edge on the current row, paddings).
- Not tested: "You" for an own match, the format of the time.

From the rc.18 review (save attachments):
- A click on a file or video row opens it or shows it in its folder, and
  the small button saves it. In the Electron app the whole row saves.
- The system's save dialog is not driven in a test; a stand-in answers.
  Its title cannot be set through gpui ("Save attachment" in Electron).
- An attachment Beeper has to fetch is asked for twice (once to find it,
  once for its bytes).
- The suggested name: a name longer than 180 characters loses its ending,
  and direction-override characters are kept (`safe_file_name`, a port of
  the Electron rule).
- An error toast shows the system's own words ("No such file or directory
  (os error 2)"), as the Electron app does. An empty file is saved as an
  empty file and said to be saved.
- `assets_reupload` (sharing a message's file into another chat) still
  reads any local file a message names, without the media-folder check
  that saving now has. The Electron app has the same gap.
- The save button has no keyboard route.
- Unverified on Windows: the real dialog, and saving over the source file.

From stage 2:
- Summary refresh crossing, "Ready" during loading, numeric message ids, day
  label width, two weak tests, token hint by platform, the screenshot
  workflow stays green if the demo exits.

## Open questions for Scott

- Whether Beeper's cache files have file endings (decides whether a click on
  a picture with no ending opens it or shows its folder).
- `check:released` asks for an Electron release after each push to `main`.

From the rc.19 review (picture menu):
- Copy image has no size limit: the file is read whole and decoded. The
  Electron app has none either.
- The open menu holds the attachment as it was when it opened. It closes
  when the message goes, not when the message's attachment changes.
- The media-folder check and the read are two steps. A program that can
  write in the media folder could swap a link in between. A message
  cannot do that.
- An attachment the app has adopted into its own store is still found
  through Beeper when it is saved or shared (`locate` does not look at
  `localMediaHash`; `assets_resolve` does).
- Not tested: Open image, a click outside the menu, the menu closing on a
  chat switch or when the message goes.
- Not checked: the menu drawn over the settings and share dialogs, and
  where the keyboard is after the menu closes.

From the rc.20 review (animated GIFs):
- Chat and sender pictures still go to gpui's picture element unchecked.
  It unpacks a GIF with no limit on memory, and does not stop on a file
  that breaks off. The same holds for the viewer when it is opened on a
  GIF the thread accepted as whole. This was so before rc.20.
- The viewer plays a GIF without end, as the Electron viewer does.
- A picture's box is empty for a moment while its file is checked.
- Not seen fail first: the playback tests after the rules changed (the
  code did not build between), and the limits in `decode`. The reviewer
  saw the process stop on a frame claiming 60000 by 60000 before the fix.
- Not tested: that a frame moves on in a real window, that redraws stop
  when a GIF stops, the 16 MB rule, and the texture size a very wide
  frame needs on a given graphics card.
- The first-frame-only decode of a GIF over 16 MB still reads the whole
  file, up to 64 MB.

From the rc.21 review (chat pictures):
- A picture is checked once and its path kept. gpui reads the file a few
  milliseconds later, and keeps what it read for the whole run. A file
  rewritten in between is not checked again.
- gpui's picture element has no memory limit for an animated WebP, and
  hands bytes it does not know to its SVG reader. PNG, JPEG, BMP and
  still WebP are held to 512 MB an allocation by the image library.
  gpui never lets go of a picture it has read.
- A chat picture that fails to load shows an empty circle, not initials.
- The four bytes are read with blocking file calls on the core runtime.
- Not known: whether Beeper writes a media file in place or renames it
  into place when it is complete.

From the rc.22 review (people list):
- Names sort without case and without accents for the Latin letters of
  western and central Europe. The Electron app sorts by the system's
  rules for every script.
- The list has no close button in its heading; Close, Escape and a click
  beside it shut it.
- The record's own phone number shows at once; the Electron app waits for
  Beeper's store before it shows any.
- A `total` sent as text or as a fraction counts as not sent.
- Every row is laid out on each drawing; the list is sorted again each
  time. Fine for dozens of people, not measured for thousands.
- A list whose chat goes is hidden, not dropped; nothing removes a chat
  today.
- Zoom, refresh and quit shortcuts still run under the list, as under
  the share dialog.
- Not tested: the numbers read through the session, the wording drawn in
  a row. Not seen fail first: the accent sort test and the three session
  tests added after the review (the code did not build between).

From the rc.23 review (New chat):
- Changing the account drops what was found and picked and searches
  again. The Electron app keeps both and would ask one account for a
  chat with another account's contacts.
- A chat asked for is reported in a toast even when the dialog was
  closed; it is then not opened.
- A group whose members have no full name is asked for with an empty
  title, as in the Electron app. Not known: what Beeper does with it.
- A failed search shows the line under the box and no toast; the
  Electron app shows both. Toasts stay for the app's usual time, not the
  1.8 s and 5 s of the Electron dialog.
- The count line counts the contacts shown; the Electron app counts
  those sent, also ones without an id.
- A new chat that is not in the first pages of the chat list stays in
  the list without a title until Beeper sends it.
- After the dialog closes the keyboard is on the window, not back in the
  message box. The share dialog does the same.
- The app's `model/participants.rs` repeats `participants.rs` in the
  core, which was ported in stage 1. They should become one.
- Not tested: an answer to an earlier search arriving late (the fake
  cannot hold one request back), Cancel, sign-out while the dialog is
  open, the phase guard. Not seen fail first: the shell test of the
  dialog.

From the rc.24 review (contacts in the share dialog):
- A started chat reaches the chat list when the run ends and the list is
  loaded again. If Beeper does not list an empty chat in its first
  pages, a chat whose send failed is not shown until it does.
- The contact rows are cleared at each keystroke and "Searching
  contacts..." shows while the typing rests; the Electron app keeps the
  old rows until the search runs.
- Ticking a person's chat and the same person as a contact can send the
  message twice, as in the Electron app. Contacts are not checked against
  chats that exist.
- Contact rows have no picture.
- Not tested: Stop with a contact ticked at the store (the reviewer ran
  it: no chat is started for a contact the run did not reach), typing
  twice inside the rest.

From the rc.25 review (jobs panel):
- A chat that syncs again has to last 0.7 s again to get a row, and a
  new run no longer counts as walking the chat because an earlier one
  did (a change in the core's `announce`). The Electron app shows a row
  at once from the second time on.
- The totals are read when work that fetched something is over, in one
  reading with the jobs, not after every job. The count still walks the
  whole message table.
- A press on the caret while nothing is syncing does nothing. In the
  Electron app it is kept and folds the next work.
- Signing out clears the panel, but the core keeps its jobs, so signing
  in again in the same run reads the earlier account's jobs back.
- The list folding by itself after four seconds has no effect that can
  be seen: rows only show while there is work, and work unfolds it.
- The list has no height limit of its own; it is at most six rows and a
  line. A failed row has no red bar and the bar of a running row is
  still.
- Not tested: events reaching the session through `live.rs`, the first
  reading at sign-in, the totals being read again. Not rendered: the
  footer in a narrow sidebar.

From the rc.26 review (MCP tools, mark all read):
- "Loading MCP tools..." can last about 90 seconds when Beeper does not
  answer: three requests of 30 seconds each. The list can be closed
  meanwhile.
- The core lists the tools once a connection and gives that list again
  after it, as the Electron app does. A failing connect resets the
  session even when another connect has succeeded in the meantime.
- After a failed mark-all the first two pages of chats are read again; a
  chat deeper in the list goes on showing as read until Beeper sends it.
- Not tested: the tools answer arriving after the list was closed (the
  test passes when either guard is removed alone).

From the rc.27 review (views and filters):
- The filter button is lit while a filter other than All is on, also
  with the row hidden; the Electron app shows nothing then.
- A press on the heading while its menu is open closes the menu and
  opens it again, as in the Electron app.
- Showing the row of filters moves on to the next filter and closes the
  open chat, as in the Electron app (first press: All to Unread).
- The order of the heading's buttons differs from the Electron app's.
  The heading and the menu entries cannot be reached with Tab.
- Not tested: the menu's place under the heading, the heading giving way
  in a narrow sidebar.

From the rc.28 review (network marks):
- A mark is drawn once at 96 pixels and shown at 11 or 12. Thin lines
  (Nextcloud, Reddit) may look uneven at 100% scale. Not checked on a
  real display.
- The badge has no tooltip with the network's name; the Electron app's
  has one.
- The letters on a badge do not grow with the text size setting, like
  the chat picture's own letters.
- White on the disc of a chat whose network is exactly "X / Twitter" is
  hard to read, as in the Electron app.
- The chat heading's picture is 38 pixels; the Electron app's is 46.
- Not tested: the badge in the chat heading.

Window place (rc.29), from its review. Nothing here was run on Windows:
- A window more than half over a screen edge opens moved in until its
  middle is on the display. The window system opens a window at a size
  and place of its own otherwise. The Electron app leaves it where it
  was.
- Displays with different scales: each display and each window is
  measured in its own scale, so the displays' rectangles can overlap or
  leave gaps, and a window near the seam can open on the other display.
  The place can also shift by a pixel at 125% or 150%, and by a few when
  the window opens on a display with another scale.
- A taskbar on the top or left edge: the place is kept, but the first
  run opens lower or further right by the taskbar's thickness.
- A maximized window keeps the last place it had while it was not
  maximized, since X11 reports the whole maximized rectangle. On Wayland
  only the size comes back; the compositor places the window.
- A minimized window is known by the far-off place Windows gives it.
  Not checked: that this is what the window reports there.
- A save that finishes after the one made on closing can leave the
  older place in memory. The file is right, and the app is quitting.
- The default size is now the Electron app's 1360 by 900.
- Not tested: the wiring in `lib.rs` (closing, quitting, the display
  asked for), a maximized report through the views, more than one
  display through gpui.
- The settings are separate from the Electron app's after the first
  launch, so the two apps keep their own window places.

Desktop notifications (rc.30), with its review. They go through gpui's
own system notifications. None of this was run on a real desktop:
- The sound setting does nothing on Windows: gpui's notification there
  is always silent. Open gap against the Electron app.
- That Windows shows a notification for an application id that has a
  name in the registry but no shortcut. gpui writes
  `HKCU\Software\Classes\AppUserModelId\com.yates.better-beeper.rust`.
  Stage 8's installer should put the id on its shortcut.
- The process has an application id from this version on. A taskbar pin
  made with an older version may show a second button until pinned again.
- That a click reaches the app, brings a minimized window back and puts
  the keyboard in the message box. A click while a dialog is open opens
  the chat and leaves the keyboard in the dialog; the Electron app moves
  it to the message box behind.
- The id is not the Electron app's. Both apps running means two
  notifications for a message.
- A newer message in a chat takes the place of that chat's notification.
  The Electron app stacks them.
- The notification has no picture.
- An edit of, or a reaction to, someone else's message notifies too, as
  in the Electron app.
- Beeper is asked about the chat twice for a background message, once
  for the notification and once for the list, as in the Electron app.
- Not tested: a muted chat and changed settings through the session,
  a click with a dialog open, the wiring in `lib.rs`.

Taskbar badge and flash (rc.31). The Windows part has no test and was
not run; only the build on Windows checks it:
- The badge is drawn by the app (a red disc, the count up to 99, then
  99+) and set as the button's overlay icon. The Electron app hands the
  number to Electron. How the two look side by side is not compared.
- That the overlay icon shows, with the right colours and clear corners.
- That the button flashes until the window is in front and then stops.
- No badge on Linux or macOS; the Electron app has one there.
- From the review: the badge is drawn at 32 dots and Windows shows it at
  16 at 100% scale, so two digits get uneven strokes and "99+" is three
  dots wide a digit. Drawing at the size Windows asks for would fix it.
- After Explorer restarts the badge is gone until the count changes.
- The overlay's description is a fixed "Unread messages".
- The window counts as in front until it first reports otherwise, so an
  app started in the background does not flash or notify until then.

Spellcheck (rc.32). It uses Windows' own checker in the user's language,
through the input component's support for one. The Windows part has no
test and was not run; only the build on Windows checks it:
- That misspelled words are underlined and the box's menu offers guesses
  and "learn spelling", which adds the word to the user's Windows
  dictionary.
- One language: the first of the languages set for Windows that has a
  checker, then the regional format's, then en-US. Chromium checks every
  language set in Windows. Whether Windows takes a language without its
  region ("de") is not known.
- The checker runs on a thread of its own, since its calls may wait on
  another process. A word is underlined a moment after it is typed. The
  whole text is checked again on each change; only the newest is.
- A word said twice is not underlined.
- Guesses are fetched for at most 40 different words of a text.
- The menu's wording is the component's, not the Electron app's
  (`Add "word" to dictionary`), and a word without guesses says so.
- No spellcheck on Linux or macOS.
- The find box and the other boxes are not checked; in the Electron app
  only the message box asks for it too.

Typing marks the chat read (rc.33), from its review:
- With an input method the chat is marked when the text is committed,
  not at the first key of composing it.
- A paste with Ctrl+V while the message list has the keyboard goes to
  the box and counts as typing.
- A failed mark is left alone for a minute, for typing, returning and
  opening alike, as in the Electron app.
- The session now asks the window whether it is in front when the views
  are built, instead of taking it to be.

Re-sync button and message network badge (rc.34), from the review:
- "Already syncing this chat" is said in front of what the contact
  check found, in one toast. The Electron app shows two toasts.
- The toast lasts the app's usual 2.6 seconds; the Electron app's lasts
  4.2.
- The button is lit while the chat syncs; the Electron app spins it.
- A message's sender picture, and so its network badge, is drawn on the
  first message of a run. The Electron app draws both on every message.
- A badge of one letter has no padding at its sides.
- Opening a chat also checks its people and renames without a word, as
  in the Electron app. A sync that writes the same messages afterwards
  brings back the names Beeper has on them.
- Not known: whether Beeper's messages carry an account other than
  their chat's, which decides whether the badge ever shows.
- Not tested: the lit button in the view, the badge in the view, the
  user's own name being left out of the store's rename.
- Opening a chat asks Beeper about it once, after it is marked read.
  The answer serves the chat's record and the check of its people
  (fixed in rc.35; rc.34 asked twice).
- `tools_that_cannot_be_read_leave_an_empty_list_and_a_late_answer_is_dropped`
  fails about once in twelve full runs: the tools list comes back empty
  and no failure is said. So a reading of the MCP tools that fails can,
  rarely, show an empty list without the toast. Where it goes wrong in
  the core's MCP session is not found yet.

One request on opening (rc.35), from its review:
- Reading a chat again now keeps the people a shortened answer leaves
  out, on every path. Before, only the thread's check merged them, and
  the session had already replaced the list. The Electron app replaces
  the list when a message event reads the chat again.
- Not known: whether Beeper shortens the list of a large group when no
  limit is asked for.
- The check of the people on opening is tested through `after_open`,
  not through a whole open; the fake's messages keep the old name and a
  sync writes them back.
- The test that opening reads the chat once waits 300 ms before it
  counts.
- `opening_a_chat_loads_its_newest_messages_and_marks_it_read` timed out
  once in a full local run that took 42 seconds instead of 30, and passed
  in 22 runs after. Cause not found; the machine was probably loaded.

Divider (rc.36), from its review:
- The arrows step from the saved width, not the width drawn. In a
  window too narrow for the saved width the first presses to the left
  show nothing. The Electron app steps from the drawn width.
- The divider is a Tab stop for the whole window, also while Settings,
  the MCP tools or the people list is open. The arrows move nothing
  then.
- Escape with the keyboard on the divider goes to the window and can
  close the chat while a menu of the thread is open, as it does with
  the keyboard on the window.
- A third click in a row resets again; the Electron app would start a
  drag.
- Not checked on a real desktop: the double click's timing, and the
  order Tab goes through the window now.

Menus (rc.37), with its review:
- The Edit menu is tested with real clicks for the message box and the
  chat-list filter box. A menu opening takes the keyboard out of the
  filter box and gives it back when the menu closes.
- Not tested: Edit > Copy for text selected in a message. The bar and
  its lists are marked to keep that selection.
- The menu bar is under an open dialog, so the Edit menu cannot serve a
  dialog's box. The Electron app's menu can.
- No "Delete" entry; the Electron app's Edit menu has one.
- The Edit menu's entries are never greyed out. With the keyboard in no
  text box they do nothing.
- Not checked on a real desktop: full screen on Windows.

Message box buttons (rc.38):
- The attach button and the picture button open the same file dialog,
  as in the Electron app.
- An emoji put in with the button does not count as typing, so it does
  not mark the chat read. The Electron app's does not either.
- The picker closes on Escape, a pick, typing, a press outside, a
  second press of its button, another popup or dialog opening, and a
  change of chat. The Electron app closes it on any key; here the
  arrow keys and other keys the box binds leave it open.
- During an edit the two attach buttons are hidden and the Send
  tooltip reads "Save edit (Enter)", as in the Electron app.
- The glyphs differ: a paperclip for "+", and a "Send" label for the
  up arrow.
- Not measured: whether the picker fits at large text sizes in a
  narrow window.
- The "Update available" dialog title and "Hide this message" were the
  other texts not found; the first belongs to stage 8, the second is
  "Hide message" here.

Installer (rc.39), from the review, not fixed:
- The folder can be changed but the installer never asks for administrator
  rights. Choosing Program Files gives NSIS's plain "Error opening file
  for writing" box.
- Installing a second copy into another folder leaves the first copy's
  program behind, and the first copy's uninstaller then removes the
  second copy's shortcuts and entry.
- What a silent install returns when the program cannot be written after
  the wait passed was not found. The updater must check the installed
  version and not trust exit code 0 alone.
- The uninstaller run from Installed apps copies itself to a temporary
  folder, so its exit code says nothing.
- The program's numeric file version is 2.0.0.0 for every build; the text
  version is whole. The installer's numeric version carries the build.
- A version such as 2.0.0-rc39 (no dot) makes makensis fail. It fails
  before anything is published.
- Every release needs the Chocolatey community feed to install NSIS
  3.13.0; the package is pinned by version, not by hash.
- A shown install was never run. CI runs silent installs only. Whether
  taskbar pins survive an update needs a real desktop.

Updater (rc.40), from the review, not fixed:
- A second running copy of the app removes the first one's download when
  it starts, because the update folder is emptied at every start. There
  is no single-instance guard.
- A portable copy in a folder it may not write learns that only after
  the restart: the helper says the program cannot be replaced and starts
  the app again. Nothing checks the folder before the app quits.
- A redirect is held to https only by reqwest's `https_only`; no test
  covers redirects or the size cap.
- A check that answers while a download runs is dropped by a guard that
  has no test of its own.
- The helper is a copy of an unsigned program that runs from the app
  data folder. Whether an antivirus objects is not known.
- The first update anyone can watch from start to end is rc.40 to the
  build after it. CI runs the helper for both kinds of copy, and with
  the app running, but not the download and not the click.

Fixes of rc.41, from the review, not fixed:
- Tab still types a tab character in the note box of the share dialog.
- Tab in the message box does nothing. In the Electron app it moves to
  the emoji, picture and send buttons, which here cannot take the
  keyboard.
- A chat picture that could not be read stays as initials until the app
  is started again, also when the file is whole by then: gpui remembers
  the failed read.
- A failed settings save shows the system's own words. It is said once
  until a save works again.
- The "first frame" mark of the start-up record is taken when the frame
  is asked for, before it is drawn.


rc.42, from the review, not fixed:
- The notification sound is played by the app, not by Windows with the
  notification. It is held back during a presentation, a full-screen app
  and quiet time, as far as Windows says so. With notifications turned
  off for the app in the system's settings the sound still plays. None
  of this was heard on a real desktop.
- A colour emoji in a line with a link is drawn twice on the same spot.
- The tooltip of the network badge and a click through the badge onto
  the chat row have no test.
- Whether a screen reader reads a line with a link twice is not known.

Asked for by Scott on 2026-12-14, done in rc.43:
- "there is no scroll bar in either of the lists. Add one, and add
  scrolling when i hold down right mouse and drag in any list." Every
  list has a scroll bar (`ui/scroll.rs`). A right-button drag moves the
  list with the pointer. The message and picture menus open at the
  release of a right click, so that a drag is not a click. Right-drag
  scrolling is not in the Electron app.
- "i am unable to drag the search window around or change the size. It
  should typically dock to the lower right side of the main window, but
  be able to be pulled off, and it should remember its position." gpui
  on Windows cannot move or size a pop-up window, so the results window
  is now a normal framed window that the app makes the main window's own
  (it stays over it and has no taskbar button). It opens in the main
  window's lower right corner and follows it. Dragged away it stays and
  the place is saved under `searchResultsBounds` with a `docked` flag.
  Dropped within 24 pixels of its corner it docks again. Its size is
  kept either way. This differs from the Electron app, whose window
  opens at the top right of the display and does not dock.

Not seen on a real desktop, any of it: the look of the scroll bars, the
feel of the drag, and all of the results window's Windows part (owning,
following the main window, the snap). On systems other than Windows the
results window opens in its corner but does not follow the main window.

rc.43, from the review, not fixed:
- The results window is created shown and then hidden, made the main
  window's own and shown again. A short blink and a taskbar button that
  comes and goes are to be expected.
- On monitors with different scaling the docked place is off: gpui counts
  each window in pixels of its own scale.
- While the right button is held at the top of a chat and older messages
  arrive, the next move of the pointer goes to the top of the new page.
- No test sees a scroll bar drawn; CI's screenshot shows both. Nothing
  tests the Windows calls. The check against a feedback loop between the
  app's moves and the window's reports is a time window of one second,
  not a proof.
- The header inside the results window still names the chat and counts
  the matches under the system's title bar, which says "Matches".

Asked for by Scott on 2026-12-14, done in rc.44: "Make the scroll
direction and speed configurable". Taken to mean the right-button drag;
the wheel is the system's. Settings, under "Scrolling by dragging":
Direction (the list follows the pointer, or goes against it) and Speed
(half to triple). Saved as `dragScrollReversed` and `dragScrollSpeed`,
which the Electron app does not have and leaves alone.
From the review of rc.44, not fixed: at a speed above normal the list
jumps a little when a drag starts (the slack before a press counts as a
drag is multiplied too). A speed set by hand in the file is kept from
0.25 to 5, and its choice in the dialog is gone once another is picked.
No test checks that a Save reaches the drag; the sidebar test sets the
tuning itself.

rc.45, from the review, not fixed:
- After the New chat or the share dialog the keyboard does not go back
  to the message box: those dialogs take it themselves when they open.
- Typing reaches the message box under the message menu, the picture
  menu and the emoji picker, which then close. As before.
- A download that itself takes more than an hour could be removed by
  another starting copy on Windows, if the folder's record of the file's
  time is not kept up while it is written. Not tested.
- The downloaded file of a finished update stays until a start more than
  an hour later.

rc.46, from the review, not fixed:
- Pressing and wheel scrolling without moving the pointer selects
  nothing. One pixel of movement is enough.
- A wrapped line: the mark runs to the bubble's right edge on all rows
  but the last, and a selection that starts at the first letter of a
  wrapped row marks a block at the end of the row above.
- A double click dragged on while the list scrolls under the pointer
  goes on by letters, no longer by words.
- A press on the scroll bar drops the selection. The wheel and the
  right-button drag keep it.
- Held at the list's top edge the drag goes on asking for a scroll
  every 16 ms after the top is reached.
- Every draw of the list goes over all loaded message ids once for the
  selection. Not measured on a very long chat.
- The numbers given to message ids for the selection are kept until the
  window closes.
- A selection with an end in a message that is deleted, or whose id
  changes when it is sent, loses its mark, and one Escape is then used
  up on nothing.
- Opening another chat forgets the selection on the app's side only. It
  relies on the library dropping its own when the list is not drawn.
- Scrolling by holding the pointer at the list's edge was run by the
  reviewer in a test and not on a Windows desktop.

Usability additions asked for on 2026-12-15, in five rounds: rc.47 in a
chat; then keyboard and chat list (Alt+Up/Down, shortcuts list,
right-click menu on chat rows, filter by network); sending and settings
(failed sends kept with Retry and Delete, attachment preview, compact
density, "Saved" in Settings); search and quotes reaching far messages;
minimize to the tray. Scroll position per chat was left out by request.
Asked the same day, for after those: play video files in the media
viewer with a library, in place of the system player.
The library chosen for that is libmpv, for the widest range of formats,
with its DLL carried inside the .exe and unpacked to the app's data
folder at the first video.

rc.47, from the review, not fixed:
- The count on the jump button falls to nothing when the last row that
  was seen goes away: a message deleted on this device, or a pending
  send that gets its real id.
- The "New messages" line: a chat marked unread by hand shows it above
  the last message of others, which was read. A first unread message
  that is deleted on this device takes the line with it. With more than
  a screenful unread the line is above the view and nothing points to
  it.
- "Select all in this chat" selects what is loaded, not messages that
  were never loaded. The label does not say so.
- A click with Shift held after "Select all" drops the selection.
- Text copied with names: the time has no year, a message without a
  time gives "[]", and only the first line of a message carries the
  name.
- The hover button that opens the message menu takes a left click,
  which clears the selection first, so copying with names is offered
  from the right-click menu only.

rc.48, from the review, not fixed:
- Alt with an arrow opens each chat it stops at, which marks it read as
  a click does. In the Unread view a chat that was read leaves the
  list, so Alt+Up then goes to the last row.
- When the open chat is not among the listed rows, Alt+Down goes to the
  first row and Alt+Up to the last.
- While the search shows its results Alt with an arrow does nothing. It
  does not step through the results.
- F1 opens the list of keys on the Connect screen too, and F1 again
  does not close it. Signing out leaves it open, as it does Settings.
- A dialog opened by a key while a row's menu is open leaves the menu
  drawn under it.
- The list of keys is held to 86% of the window's height. Not tested in
  a small window. The list of people and the tools list use a share of
  a height that is not set, as the list of keys did, and were not
  measured.
- Network chips: a chat with no known network is under "Beeper", and
  one whose account is not known is under its account id. A chosen
  network is let go without a word when the view has no chat of it.
- A right click on a chat among the search results opens no menu.
- The menu of a row stays where it is when the list is scrolled under
  it with the wheel.
- On Linux the message box takes Alt+Shift with an arrow for itself.
  Not so on Windows, by reading the key bindings.
- a_send_with_no_answer_keeps_its_text_in_the_bubble_only timed out once
  in a full run and passed alone. Cause not known.

rc.49, from the review, not fixed:
- A bubble sent again goes to the end of the chat with the time of the
  new send, and does not wait behind a send that is still on its way.
- A file sent again uses the upload it had. Whether Beeper still takes
  an upload id after a failed send is not tested against Beeper.
- Cancel or Escape while the settings are being saved closes the dialog
  and the write still lands. The dialog's other controls stay live
  while it saves.
- Compact rows: two lines of text fill the row with no room to spare at
  100%. The archive button under the pointer covers part of the time.
  The rows of search results are not made lower. Message rows lose only
  the room under them.
- After a change of density the heights of message rows that are out of
  view are the old ones until they are drawn, so the scroll bar's
  measure is off for a moment, as after a change of text size.
- The small picture on a chip is made from files up to 64 MB and
  pictures up to 256 MB unpacked. Not drawn in any test.

rc.50, from the review, not fixed:
- Every message on the way to a far one is loaded into the chat and
  stays there until the app is closed. Measured in a test build: with
  10,000 messages loaded one incoming message holds the main thread for
  about 0.18 s, and reading that far takes about 1.6 s. A release build
  was not measured. A list that holds only a window of rows around the
  place being read would take this away, and is not built.
- A search result further back than 20,000 messages is not reached (it
  was 5,000). A quote that far back says how far it is.
- A far quote clicked while the chat is still catching up with Beeper
  says "Looking for that message" and goes there only when the catch-up
  has ended.
- Scrolling or typing does not give up the way to a far message. A
  click on another quote does.
- The way to a search result reads a thousand messages a step even
  when the result is just above what is loaded.

rc.51, the icon in the notification area. None of its Windows part has
been run: it is checked for types against the Windows API and built in
CI. From the review, not fixed:
- With the window in the notification area, starting the app again
  starts a second copy: nothing holds the app to one copy. A second
  copy that only brings the first one's window back was left out,
  because the updater starts a second copy on purpose and the two would
  have to be told apart.
- The picture viewer is a window of its own and stays on screen when
  the main window goes to the notification area. The results window
  goes and comes back with it.
- The count on the icon is the taskbar badge's 32-dot picture shown at
  16 dots at 100% scaling: one digit reads well, "99+" does not. The
  app's own icon is loaded at 32 dots too.
- On Windows 11 a new icon starts in the overflow list, not beside the
  clock, until it is dragged out.
- The setting is shown on every system and does something on Windows
  only.
- To look at on Windows: the icon comes back after Explorer is
  restarted; the menu closes at a click beside it; a maximized window
  comes back maximized; no dead icon is left after Quit, after closing
  the window and after "Restart and install"; the taskbar button has
  its count again after the window comes back.

rc.52, the video player.
- mpv does the playing: `platform/mpv.rs` loads libmpv from a file,
  hands it the video, and fetches each picture through mpv's software
  render interface, scaled by mpv to at most 1280 by 720. The sound is
  mpv's own.
- The Windows program carries libmpv packed with gzip (about 43 MB of
  the program; the library is 103 MB unpacked). It is unpacked to
  `mpv/<id>/libmpv-2.dll` in the app's data folder at the first video.
  A `libmpv-2.dll` beside the program is used in its place.
- Which libmpv is carried is pinned in `tools/rust-mpv/pin.txt`:
  zhongfly/mpv-winbuild release 2026-12-15-412645e6e2, the LGPL package
  for x86_64, with the SHA-256 of the package and of the library. The
  release workflow stops when either differs.
- Before a release is published the built program unpacks the library
  it carries and plays the test clip through it on the Windows runner
  (`--video-selftest`), without sound and without a window.
- Played here: mp4, mov, m4v, webm, mkv, avi, opened from a chat. Sound
  files still go to the system's app.
- Run here on Linux against Ubuntu's libmpv 0.37: the bridge, the
  player window, and a build that carries a library. Not run on a
  Windows desktop: the window with real pictures and sound.
Not done:
- Pictures are decoded and scaled on the processor. A large video on a
  slow machine may not keep up. mpv can decode on the graphics card
  with a setting that was not turned on, since it could not be tried.
- zhongfly's builds may be removed from GitHub after some weeks. The
  release workflow then stops and says to pin a newer build.
- No subtitles, no choice of sound track, no speed setting, no
  remembered volume.

rc.52, from the review, fixed before publishing:
- A video marked to be shown turned by a quarter stopped the whole
  program inside mpv's software output, and one turned by a half played
  upside down. mpv no longer turns the pictures (`video-rotate=no`);
  the app turns them. A turned clip is in the tests and in the release
  self-test.
- A file named like a video that was a playlist or an edit list had mpv
  open other files and web addresses. The file is now read as a media
  file only (`demuxer=lavf`, files only), and nothing that lies beside
  it (subtitles, sound, cover pictures) is loaded with it.
- A file that could not be played, or had sound only, left the window
  on "Opening". mpv's events are now read: the window says why the file
  cannot be played, or that it has sound and no picture.
- The first video of each run unpacked all 103 MB on the app's thread
  to compare lengths. The copy on disk is now known by its length and
  checksum from the end of the packed bytes, on another thread, with
  the window already there. A copy of the right length with other bytes
  is written again. A failure that may pass is tried again at the next
  video; without the library the file goes to the system's app.
- The thread that fetches pictures asked mpv for properties, which mpv
  forbids there and which stalled seeking and closing. It now calls the
  render functions only; sizes come from a thread that reads mpv's
  events.
- The playing tests ran nowhere in CI. The release workflow now runs
  them on Windows through the pinned library, and the build workflow
  runs them on Linux through Ubuntu's libmpv.

rc.52, from the review, not fixed:
- The player opens on the display the app's window is on only when
  that window is the active one; otherwise on the primary display.
- The right arrow close to the end of a file goes to the end.
- A drag along the bar stops following when the pointer leaves the bar.
- A double click pauses and plays again before the window fills the
  screen.
- The window's title is the name of the file in the cache, not the
  name the file had in the chat.
- The unpacked library (103 MB) lies in the roaming data folder.
  Half-written `.part` files and the folders of older copies are never
  removed.
- Pictures are fetched at 1280 by 720 at most and enlarged in a larger
  window.
- Each picture is a new allocation.
- A relative `BB_MPV_GZ` is read from `crates/app`.
- Measured here: a 1080p video at 30 pictures a second, fetched at
  1280 by 720, gave 29.3 a second at about a third of one core in the
  test build.

rc.53, one copy at a time.
- On Windows the first copy holds a named mutex of the session
  (`Local\BetterBeeperRust.OneCopy`) until its process ends. A copy
  started while it runs sends a message to the first copy's hidden
  window (the one that owns the icon in the notification area) and
  waits half a second for the answer.
- The first copy answers only when its main window is there and takes
  messages. It then shows that window as a click on the icon would: out
  of the notification area, restored if minimized, and to the front.
  The second copy ends when it has that answer.
- A copy that is ending or hangs does not answer. Neither does an older
  version or the demo. The second copy tries for about three seconds,
  taking the name if it has come free, and then runs. It holds the name
  from then on, so the next start finds it.
- The update helper (`--apply-update`) and the video self-test are not
  held to one copy. The helper starts the app with `--after-update`.
  That copy never leaves: it waits up to fifteen seconds for the name
  and then runs. The copy it replaces may still be ending when the
  helper could not wait for its file (a file that cannot be written).
  This holds from an update that starts at rc.53; the helper of an
  older copy does not pass the argument.
- A first copy that runs as administrator, or as another user in the
  same session, is not reached: a second copy runs beside it.
- Not run on a Windows desktop. The Windows calls are checked for
  types; when the second copy leaves or runs is tested
  (`model::one_copy`).
- On Linux and macOS nothing holds the app to one copy.
- To look at on Windows: start the app twice (one window, brought to
  the front); start it while the window is in the notification area;
  start it right after Quit; "Restart and install" still brings the app
  back; a start from a script may only flash the taskbar button.

Known to fail now and then:
- `refreshing_a_chat_puts_the_peoples_new_names_on_its_messages` failed
  twice on the Linux runner. Traced and fixed in rc.55. Two causes:
  - A page of stored history that was read before the new names were
    written to the store was taken into the chat afterwards, and put
    the old names back on screen until the next refresh. This was a
    fault of the app. A page now gets the names Beeper last gave for
    the chat when it is taken.
  - The test's Beeper kept the old name on its messages. The fetch that
    a refresh queues wrote those to the store after the rename. The
    test's Beeper now has the new name on the messages too. If the real
    Beeper reports an old name on messages, the store holds it until
    the chat is opened again; the screen is right either way.
  - After both: 0 failures in 400 runs on one core, from about 1 in 12
    to 1 in 40 before.

rc.54, pictures known by their bytes.
- Reported: some pictures do not show, and a click opens an Explorer
  window. The reporter's files were not seen. Found by reading: a click
  went to the viewer or the system's app only when the file on disk had
  an ending from a short list. The app's store keeps a file under its
  hash with no ending when the message gave no name or an ending the
  store does not know, and keeps endings the list lacked (`jfif`,
  `heif`, `apng`). Those files were shown in their folder.
- What a file is now comes from its first bytes.
  - PNG, JPEG, BMP and a WebP that does not move open in the app's
    viewer, whatever the file is called. The app only reads the file.
    This also holds for a row (a picture sent as a file), which went to
    the system's app or to its folder before.
  - HEIC and AVIF, which the app cannot draw, and a GIF or a moving
    WebP, which the viewer would unpack without a limit, go to the
    system's app. Under the file's own name when that ends like media.
    Otherwise as a copy among the temporary files
    (`BetterBeeperRust-opened`), under a name the app makes with the
    ending of what the file is. A program's name is never launched.
  - A whole GIF the chat is playing opens in the viewer whatever its
    file is called.
  - Any other file goes by its name as before.
- The likely case behind the report is a phone's HEIC photo with no
  file name: the chat shows a box with a name in it, because the app
  has no decoder, and the click showed the folder. The click now opens
  the system's app, which shows it when Windows has the HEIF extension.
  The chat still shows the box. Not confirmed with the reporter.
- From the review, fixed: the viewer and the player, opened from a row,
  came up on the primary display and not the app's (`active_display`);
  "Open image" in a picture's menu went by the name.
- From the review, not fixed:
  - HEIC and AVIF are not drawn in the chat or the viewer.
  - TIFF, ICO and SVG files under names that are not media are shown in
    their folder.
  - A picture whose file was short or missing when first read stays a
    box or a row until the chat is opened again.
  - When the viewer cannot read a file it says so and offers no way to
    the file.
  - The file's first bytes are read on the app's thread at the click,
    up to three times.
  - The copies among the temporary files are never removed.
  - The chat's own picture element unpacks a moving WebP without a
    limit, as before this change.
  - No test clicks a picture in the chat, and none covers what
    `system_open` does with `View`.

rc.55, the file name of a picture.
- Asked for after rc.54, to find out which pictures are not drawn.
- The box that stands for a picture the app cannot draw shows the name
  the message gave and, when it is another, the name of the file on
  disk: "IMG_0042.HEIC (stored as 5b1c9e.heic)".
- The picture menu (right click) has "Copy file name", which copies the
  same text. The entry is on every picture, drawn or not.
- A row for an attachment that has no file yet shows the message's name
  only and has no menu.
- Not reviewed by a second reader: two small functions with tests.

rc.56, window places.
- Reported: the main window does not keep its place and size, and
  reopens at another size. Not reproduced: no Windows desktop here.
  Found by reading gpui's Windows code: the rectangle the app saved is
  the one Windows gives as the window's "normal position". For a window
  snapped to a side or a corner of the screen that is the rectangle
  from before the snap. A snapped window was therefore saved at its old
  size and reopened at it.
- A window whose size on screen differs from that rectangle is now kept
  as it is seen (`model::window::windowed_rect`). It reopens as a plain
  window at the snapped place and size; Windows does not treat it as
  snapped then. A window that is not snapped is kept as before.
- If the reporter's window was not snapped, the cause is another one
  and is still open.
- Asked for with it: the media windows keep their place too.
  - The video player's window is kept under `playerBounds`: once it
    has stayed still for 0.4 s after a move or a change of size, and
    when it closes. It opens there the next time, on that display, if
    the place is still on a display. A player that fills the screen, or
    is maximized, is not kept.
  - The picture viewer has no place of its own to keep. It has no
    frame, cannot be moved or sized, and covers the work area of the
    display the app is on. Making it a window with a frame is a change
    of design, asked of the reporter.
- Not reviewed by a second reader. `save_settings_now` has no test of
  its own; it follows `flush_window`, which has.

rc.57, the size of a window on another display.
- rc.56 did not help the reporter. Looked at on his machine: the place
  is written when the window closes (`windowBounds` held x 631, y -749,
  972 by 746, not maximized). He has a display above the primary one,
  at 100%, with the window in its lower left corner. The window reopens
  in about the right place at another size.
- Cause, from gpui's Windows code, not run here: a window is made
  where Windows puts it (the primary display) and then placed. When the
  two displays are scaled differently Windows sends a change of scale
  with a rectangle of its own, sized by the ratio of the two scales,
  and gpui takes that rectangle. The size asked for is lost.
- After the main window or the video player is made at a kept place,
  the app compares its size with the one asked for, then and for three
  frames, and sets it when it differs by more than two points
  (`model::window::wrong_size`, `ui::window::hold_size`). A maximized
  window is left alone.
- The search results window is not covered.
- Not confirmed on the reporter's machine yet. The primary display's
  scale was not given.

rc.58, exact places, and a viewer with a frame.
- rc.57 helped the reporter, and the window then came back a little
  larger. Read from his settings: 972 by 746 at x 631 became 978 by 767
  at x 628 after one close and open. gpui adds the frame as it measured
  it when the window was made, on the primary display; on the other
  display the frame is thinner. So the window came out 6 by 21 points
  larger and 3 points to the left, each time.
- On Windows the app now puts the window at its place itself
  (`platform::window::move_to`, which measures the frame as it is) when
  it is off by more than a point in place or size, at the opening and
  for eight frames (`model::window::off_place`). On other systems only
  the size is asked of gpui, less what the window added the time before
  (`next_request`).
- A plain window is now always kept as it is seen on screen, snapped or
  not (`windowed_rect`). Windows gives its own rectangle in other terms
  when the taskbar is at the top or the left; since the window is put
  back in the screen's terms, those are the ones kept.
- The picture viewer has the system's frame. It is moved by its title
  bar, sized by its edges, and keeps its place under `viewerBounds` as
  the player does. With no place kept it takes 85% of the room on the
  display the app is on. This departs from the Electron app, where it
  covers the display; the reporter asked for it. A click on the picture
  still closes it.
- The player and the viewer share the keeping of a place
  (`ui::window::PlaceKeeper`, `Places`, `opening_at`).
- Not run on a Windows desktop. Not reviewed by a second reader.
- The search results window is still not covered by the correction.

rc.59, the heading of the chat list.
- Reported: the dropdown that shows the current view does not show
  properly. Seen in pictures taken on the Windows runner at the
  reporter's text size (1.3): the heading read "Inb..." because the
  buttons beside it kept their room and the heading gave way. With six
  buttons (one more when something is unread) there is no room for both
  in a list of the usual width.
- The heading now keeps its width. When it and the buttons do not fit
  side by side the buttons go to a line of their own under it, at the
  right. The mark that says the heading opens a menu is larger and
  sits in the middle of the line.
- The menu itself was not changed. Whether the cut heading is what the
  reporter meant is not confirmed.
- The demo opens the view menu four seconds after it starts. Opened at
  once, before the chats were listed, the picture showed an empty list;
  that was the demo and not the app (tested: the list stays under the
  open menu).
- Not reviewed by a second reader.
- With it, a test that failed now and then was traced
  (`tools_that_cannot_be_read_leave_an_empty_list_and_a_late_answer_is_dropped`,
  about 1 run in 12, and every run on one core). It was a fault of the
  app. When the list of Beeper's tools was asked for on a session that
  was open and held no tools, a listing that failed was taken for an
  empty list, and the tools window showed no tools without saying why.
  The failure is now the answer (`Mcp::connect`), and the window says
  it.

Twelve additions asked for on 2026-12-17, in five rounds (rc.60 on).
Each round is published when its build is green. One reader goes over
all of them after the last round.

rc.60, round A.
- Mute for a time. The menu of a chat's row offers "Mute for 1 hour"
  and "Mute for 8 hours" beside "Mute notifications". Beeper mutes
  without an end, so the app keeps the end under `muteUntil` and
  unmutes the chat when it has come. It looks every 30 seconds while
  the app runs, and at the start. A chat unmuted by hand, here or in
  Beeper, only has its end forgotten. With the app closed nothing
  unmutes; the chat is unmuted at the next start.
- Start at sign-in (`startWithWindows`, off by default, Windows only).
  The app writes one value under the user's own Run key,
  `"<program>" --start-minimized`, and takes it out when the setting
  goes off. The value is written again at each start, so a portable
  copy that was moved is found. Started that way the window opens
  minimized; with the icon in the notification area on it goes there.
  The demo does not touch the key. The registry calls are checked for
  types and not run here.
- The search results window is looked at 0.3 s after it is made and
  put at its place again when it is off (a display scaled otherwise
  than the primary one).

rc.61, round B.
- Go to a chat (Ctrl+T, Chat menu). It opens the box that narrows the
  chat list by name, with or without a chat open. Enter opens the
  first chat left and takes the filter off. This is the list's own
  filter with a key and with Enter; there is no separate palette and
  no stepping through the matches with the arrows.
- Drafts view: a fifth filter chip and an entry in the heading's menu.
  It lists the chats that have text in their message box, archived
  ones too. A draft of blanks does not count.
- Go to a date (Ctrl+G, Chat menu), with a chat open. A dialog takes
  2026-11-03, 11/3/2026, 11/3/26, 11/3 (the latest such day not after
  today), today or yesterday. It goes to the first stored message of
  that day, or the first after it, by the path a click on a reply
  quote takes. That path reads at most 20 000 messages back, so a day
  further back than that is refused with the same words. A day after
  the last stored message is said to have nothing.

rc.62, round C.
- Asked for: paste a picture from the clipboard and drop a file on
  the window. Both were there already (rc.17 on): Ctrl+V takes text,
  pictures and files, and files dropped on the open chat are attached.
  Offering them as new was a mistake in the list. Nothing was changed.
- The picture viewer steps through the open chat's pictures. Left and
  Right (or Page Up and Page Down, or the two marks at the sides) go to
  the picture before and after, fitted to the window, and a pill says
  which of how many. The pictures are those of the messages the chat
  has loaded whose files are known and whose names end like a picture
  the viewer draws, oldest first; at most 400 around the clicked one.
  Older pictures that were not loaded, or not fetched, are not among
  them. A picture opened from a row or from "Open image" stands alone.

rc.63, round D.
- The player has a speed: 0.5, 0.75, 1, 1.25, 1.5 and 2 times. `[` and
  `]` go down and up; the button beside the sound goes up and round. A
  sped-up voice keeps its pitch.
- Hardware decoding: mpv is asked for `hwdec=auto-copy`, decoding on
  the graphics card with the pictures copied back, since the app
  fetches them from memory. mpv falls back to software by itself. Not
  measured: the runners have no such card.
- HEIC and AVIF pictures are drawn in the chat. The app has no decoder
  for them, so the first picture of the file is read through the
  libmpv the program carries (`platform::mpv::still`), at 640 dots at
  most, off the app's thread, and kept as a drawable picture (48 at
  most). The file is opened as the player opens one: as media only.
  - A file is taken for one of these by its first bytes.
  - A picture that comes out shaped unlike the size the message gave
    is not shown, and the box with the name stays. An iPhone photo is
    stored as a grid of tiles; whether the carried library puts those
    together is not known. If it gave one tile, this keeps it off the
    screen. With no size in the message there is no such check.
  - AVIF is read in the tests here. HEIC is not: the libmpv here is too
    old for it. The release workflow reads one HEIC and one AVIF of 64
    by 48 through the carried library on Windows and stops if either
    fails. That HEIC is one picture, not a grid.
  - The viewer does not show them: a click still opens the system's
    app.
- Found while doing this, and fixed: a file opened paused, or one of a
  single picture, could show nothing. Its only picture was announced
  before its size was known, fetched small and thrown away, and no
  other came. The picture is now asked for again when the size is
  known, and a file at its end is given three seconds for its picture
  before it is called unshowable.

rc.64, round E.

- Each chat has a notification mode of the app's own, beside Beeper's
  mute: every message, only when the user is named, without sound, or
  never. The chat's menu in the list shows the mode and a click goes to
  the next one. The modes are kept in the settings under `chatNotify`;
  the usual mode is not kept.
  - Beeper does not say who a message mentions. The text is read for
    the user's names: the full name, its first word and the user name
    of each account, as whole words, in any case, with or without an @.
    Names shorter than three letters are not looked for. A mention made
    with a name the app does not know (a nickname, a phone number) is
    missed. A first name that is also a common word ("Will") is found
    in sentences that only use the word.
  - The general settings still decide first: notifications turned off,
    a muted chat, or the window in front stop a notification as before.
  - A sound of its own for each chat was not built. The system plays
    the sound of a notification; the app only says silent or not.
- A chat's menu has "Export chat". It writes what is stored of the chat
  on this device, oldest first and by day, to a file the user names: a
  name ending in .txt gives plain text, any other name one HTML page.
  - Only stored messages are written. A chat whose history is not all
    fetched yet gives a shorter file; the file's first lines say how
    many messages it holds.
  - Messages deleted at Beeper or on this device are left out. Files
    and pictures are named, not carried. Reactions and replies are not
    written.
  - The page has no script and fetches nothing. What people wrote is
    escaped.
  - The whole chat is read into memory before it is written. Not
    measured on a very long chat.
- Found by the release run of round D: the carried library read the
  HEIC of 64 by 48 as 64 by 64. The file stores 64 by 64 and says the
  upper 48 rows are the picture; the library does not cut the rest off.
  The app now reads that part from the file (`model::heif`) and asks
  mpv for it. A file that turns or mirrors its picture before the cut
  is not cut. If a later library cuts by itself, a part that does not
  start at the corner would be cut twice; the pinned one does not.

Reading of rounds A to E, 2026-12-17. One reader went over the five
rounds. Fixed, each with a test that failed first:

- A timed mute that ended while the app was closed was never ended,
  and its end was erased. The first look came before the chats were
  read and took an unknown chat for a gone one. An end now waits for
  its chat, for thirty days at most, and due mutes are ended when the
  chat list is read.
- The Drafts view only knew drafts that Beeper reports. Text left in
  this app's own box in another chat now counts and is shown in the
  row. The text in the box of the open chat counts once the chat is
  left. Such texts last until the app closes, as before.
- The text export let a file name, a chat title or a message with an
  unusual line break write lines that read as other messages. Names
  are now put on one line, every kind of line break ends a line, text
  that goes on is set in by eight and a file by four.
- Mention reading: a name inside a mail or site address is no mention;
  a title or small word at the front of a full name is not taken for
  the first name; accents, final sigma and sharp s compare equal;
  names in Japanese, Chinese, Korean and Thai are found without
  spaces round them.

Left as they are, from the same reading:

- Go to date reads the store on the app's thread; a large sync write
  can hold it up.
- A mute answer that comes after a sign-out still saves its end. A
  timed mute asked for while another mute action on the chat is under
  way is dropped. The end is saved after Beeper answers. A chat
  unmuted and muted again by hand before the old end is unmuted at
  that end. The end follows the system clock.
- Export counts the messages on the app's thread before the dialog,
  still writes after a sign-out during the dialog, and includes
  messages folded on this device.
- Autostart: the Run value is removed at each start with the setting
  off; quick on and off may land in either order; the uninstaller
  leaves the value behind.
- Stills: no limit on how many are read at once; failed ones are not
  tried again; hardware decoding applies to stills too. The player's
  event thread waits up to three seconds at a file's end.
- Go to date takes two-digit and very large years.
- No test fails if the notification call goes back to the old
  function, if the autostart observer is removed, or for the results
  window's second placement. The gallery is tested with one picture.

rc.65. Pictures in a chat export, asked for on 2026-12-17.

- An export saves the chat's pictures in a folder beside the file,
  named after the file with `_files` at the end. The page draws them
  from there; the text file says where each was saved.
- A picture is fetched the way "Save" fetches a file, so one that is
  not on this device yet is fetched from Beeper.
- What a file is is decided by its first bytes, not by what the message
  calls it. A file sent as a picture that is none is not kept. The
  saved name is a number and the ending its bytes give; nothing of the
  sender's name for it is used as a file name.
- PNG, JPEG, GIF, WebP, BMP and AVIF are drawn in the page. HEIC is
  saved and linked, since most browsers do not draw it.
- The message at the end says how many pictures were saved and how
  many could not be.
- Videos and other files are still only named.
- A folder of that name that is there already is used, and files in it
  with the same numbers are replaced. Nothing in it is removed.
- Pictures are fetched one after the other. Not measured on a chat
  with thousands of them.
- The first lines of the unverified list still hold: the page was read
  as text in the tests, not opened in a browser.

rc.66. Pictures inside an exported page, asked for on 2026-12-17.

- Settings has "Put pictures inside an exported page", off at first
  (`exportPicturesInline`). With it on, an HTML export holds each
  picture in the page itself and makes no folder.
- A text export still saves the pictures in the folder: a text file
  cannot hold them.
- The pictures are fetched to a folder of the app's own among the
  temporary files, one at a time, and that folder is taken away.
- HEIC is held in the page as a link that saves the file.
- The page grows by about a third more than the pictures' own size,
  and the whole page is built in memory before it is written. Not
  measured on a chat with many large pictures.
- Found by the build of this round: a video marked as turned could
  show its first picture lying down. The turn is told a moment after
  the size, and a picture fetched in between was kept as it lay. The
  test for it failed 2 times in 40 here. No picture is kept now until
  the turn is known; a file that never tells is taken as not turned
  after half a second. 120 runs here passed.

rc.67. Three things reported on 2026-12-17.

- A reaction of one's own sometimes showed as 2. Beeper lists one
  entry for each person who reacted, with that person's id. The app
  read the list as one entry for each emoji with a count (the Electron
  app does the same). When the live event for our own reaction came
  before the answer to our request, our entry was not known as ours
  and was counted a second time. Also, two people giving the same
  emoji showed as two chips.
  - Our entry is known by its participant id. The id is the one on the
    message's account, or else the one the chat marks as the user.
    That these match what Beeper puts on a reaction was read from
    Beeper's API reference, not seen against a running Beeper.
  - Ours is added as an entry of its own. The chips count the people
    for each emoji; the same person and emoji twice counts once.
  - The older shape with a count is still read.
- Favourite reactions. Alt+1 to Alt+9 give the favourite of that
  number to the newest message of the open chat; the same key again
  takes it away. The list is kept in the settings under
  `favoriteReactions`, six to begin with, nine at most.
  - In the reaction picker a favourite shows its number. A right click
    on an emoji makes it a favourite or takes it off.
  - Only the sixteen emoji of the picker can be made favourites from
    the app. Others can be written into the settings file.
  - The newest message is the newest one Beeper has that is shown
    here: not one deleted, and not one still on its way.
  - AltGr with a digit is left alone: it types a character on many
    keyboards.
- The chat list showed HTML tags such as `<br>` in the line under a
  chat's name. A text written as HTML is now shown as its words there,
  in a reply's quote, in a notification, in a copied text, in an
  exported chat and where mentions are read.
  - What counts as HTML is the test the thread already used: a `<`
    followed by a letter, `/` or `!`, with a `>` later. A text such as
    `<last>` is read as a tag and shows nothing, in the thread as
    before and now in these places too.

rc.68. Reported on 2026-12-17 after rc.67: a reaction given with the
key showed at once with a 2.

- What rc.67 assumed and what is taken to be wrong: that Beeper lists
  our reaction under the id on the account, or the id the chat marks
  as the user. When it lists us under another id, its entry was not
  known as ours, the app added its own beside it, and the two were
  counted as two people. This is the reading that fits the report; it
  was not seen against a running Beeper.
- The answer to our request is now settled against the list as it was
  when Beeper was asked. One entry with that emoji that was not there
  before, from an id not known as ours, is ours: nothing is added, and
  the id is noted as ours.
- When the answer comes first, the app's own entry stands until
  Beeper's list comes; the id is noted then.
- Ids noted this way are kept while the app runs. They are used with
  the account's id and the chat's to tell whose a reaction is.
- Our own entries for an emoji count as one person whichever of our
  ids they stand under.
- Not taken for ours: an entry that was there before, two new entries
  at once, or a new entry when another is already listed under an id
  known as ours.
- If someone else gives the same emoji between our request and its
  answer, and Beeper's list with ours has not come yet, theirs is
  taken for ours until the app is started again. Not guarded against.

rc.69. Reactions on Google Voice, asked for on 2026-12-21.

- Google Voice carries text messages and has no reactions of its own.
  In a Google Voice chat a reaction goes out as a text message, the
  way Android phones write one: the emoji, `to`, and the message's
  words in quote marks. Words past 80 characters are cut and end in an
  ellipsis. Beeper's reaction call is not used there.
- Such texts are read in those chats, ours and other people's. Each is
  shown as a reaction on the message it quotes, and not as a bubble of
  its own. Both ways of writing are read: Android's, and the iPhone's
  verbs (Loved, Liked, Disliked, Laughed at, Emphasized, Questioned,
  and "Reacted" with an emoji).
  - The quoted message is the newest earlier one with those words, at
    most 300 messages back. A shortened quote matches a message that
    starts with it, from 8 characters on.
  - A text that quotes nothing found in the chat stays a message. So
    does a send of ours that failed.
  - The iPhone's "Removed a heart from" texts take the reaction away.
- A reaction of ours cannot be taken back once sent: pressing it again
  says so. A message with no words (a picture alone) cannot be quoted,
  and that is said too.
- The chat list shows the carrying text as the chat's last message.
- Which chats these are is told by the network's name, "Google Voice".
  Other text-message networks are left as they were.
- Not seen against a running Beeper: what Beeper answers to a reaction
  on Google Voice today, and how the other side's phone shows our
  text. A phone that understands the form shows a reaction; one that
  does not shows the text.

Additions asked for on 2026-12-22, in four rounds F to I, with one
reader after the last. Two of the twelve listed were there already and
listing them was a mistake: forwarding a message to another chat is
"Share with..." in a message's menu, and a chat opened with unread
messages already shows a line at the first one. Link previews were
asked not to be built.

rc.70, round F.

- Quiet hours. Settings has a switch and two times, moved by half an
  hour at a click, 22:00 to 07:00 to begin with. In that part of the
  day no notification is shown. Messages arrive and are counted.
  - "Pause or Resume Notifications (1 Hour)" is in the Chat menu and
    in the tray icon's menu. The end of the pause is kept in the
    settings, so it outlasts a restart.
  - The tray entry is Windows code that was compiled but not run.
- Reminders. A message's menu offers four times: in 1 hour, in 3
  hours, tomorrow at 9:00, next Monday at 9:00. A message with a
  reminder offers to cancel it. When the time comes a notification is
  shown, also in quiet hours, and a click on it opens the chat at the
  message. Reminders are kept in the settings; one that came due while
  the app was closed is shown at the next start. 200 at most.
  - The times are looked at every half minute.
  - There is no list of the reminders that wait.
- Snooze. A chat's menu offers three hours, tomorrow at 9:00, and a
  week. A snoozed chat leaves every view but "Snoozed" and the
  archive. It comes back when its time is up, when someone else
  writes in it, or from its menu.
  - A snoozed chat that is open stays open.
  - Whether a snoozed chat notifies was not changed: a message from
    someone else brings it back and is shown like any other.

rc.71, round G.

- The dialog the members button opens now starts with what is known
  about the chat: its network, whether it is one person or a group,
  how it notifies (muted and until when, or the app's own mode),
  whether it is pinned, archived or snoozed, and how many of its
  messages are stored on this device with the dates of the oldest and
  the newest. The people follow as before.
  - Two buttons were added: copy the chat's ID, and export the chat.
  - The count is read when the dialog opens and is not kept up while
    it is open.
- The line at the first unread message was there already (see above),
  so nothing was built for it.

rc.72, round H.

- Quick replies, Ctrl+; or the Chat menu. A dialog lists the saved
  replies and, under "Often sent", the short texts the user has sent
  most often, with how often. Typing narrows both lists. A click or
  Enter puts the reply in the message box at the caret; nothing is
  sent. A saved reply can be removed and an often-sent one saved. What
  was in the message box when the dialog opened can be saved.
  - Often sent: the user's own stored messages of one line and 2 to 60
    characters that were sent three times or more, in any chat, the
    most frequent first, twelve at most. Saved ones and texts that
    only carried a reaction are left out. Read from the history each
    time the dialog opens; on a very large history this was not timed.
  - Fifty saved replies at most, kept in the settings.
- The emoji picker of the message box was there already; listing it as
  missing was a mistake. What is new: Ctrl+E, or the Chat menu, opens a
  search over 173 emoji by name ("heart", "laugh", "popper").
  Enter puts the first one in the box.
- Send later. A clock button beside Send opens four times: in 1 hour,
  in 3 hours, tomorrow at 9:00, next Monday at 9:00. The text leaves
  the box and waits in a line above it, with "Send now" and "Discard".
  - The app sends it, so the app has to be running. The times are
    looked at every half minute.
  - A message whose time passed more than an hour before the app
    looked is not sent by itself: its line says so and offers the two
    buttons.
  - A send that fails is held the same way and is said.
  - Text only: attached files are not kept for later, and a reply's
    link to its message is not kept.
  - A hundred waiting messages at most, kept in the settings.

rc.73, round I.

- Starred messages. A message's menu stars it or takes the star away.
  A starred message shows a star by its time. "Starred Messages" in
  the Chat menu lists them from every chat, the last starred first,
  narrowed by typing; a click or Enter opens the chat at the message,
  and each can be removed. 500 at most, kept in the settings with the
  chat's name, the sender and the first 200 characters, so the list
  shows before a chat is loaded.
  - A star on a message that has since been deleted stays in the list
    and leads to its chat only.
- Pictures and videos. One list of the pictures and videos stored on
  this device, the newest first, 60 messages at a time with "Show
  older ones". It is of all chats, or held to one chat by the chips
  at its top: "All chats", and the chat that is open or that it was
  opened for. It opens from the Chat menu (all chats), from a chat's
  menu in the list, and from the chat details.
  - A click on a picture opens it in the viewer, with the other
    pictures of the list to step through. A click on a video plays it.
    The line under each goes to its message.
  - Pictures are drawn by the rules of the thread: a GIF within the
    app's limits, HEIC and AVIF through libmpv, others by the window.
    A file that is not on this device yet is fetched when its tile is
    drawn.
  - Only messages in the history kept on this device are listed. The
    read looks at every stored message; not timed on a large history.
  - Not seen on a real desktop: how the tiles look, and how fast a
    page of sixty pictures comes in.
- Several messages at once. "Select messages" in a message's menu
  starts it: each row gets a box to tick, and a bar above the message
  box copies, forwards or exports what is picked. Escape or Cancel
  ends it.
  - Copy: each message on a line with when and who, files named.
  - Forward: the texts go out as one message through "Share with";
    files are not carried, and that is said.
  - Export: the same file as a chat's export, of those messages only.
- Favourite reactions in Settings. The favourites are listed with
  their keys; a click takes one off. Below, 173 emoji can be
  clicked to add one, and a button adds an emoji from the clipboard,
  for any that is not among them. Saved with the other settings.
- One test failed once in a full run of this round. The cause is in
  the rc.74 section.

## rc.74, review of rounds F to I

One reviewer read rc.70 to rc.73. Fixed here, each with a test that
failed first:

- A message set for later could be sent twice. Three ways were found:
  the settings write that removed it failed, the user signed out
  during the send, or the app stopped between the send and the write.
  Now the message is marked held in the file before it is given to
  Beeper, it is removed whoever is signed in when the answer comes,
  and one that was sent is not sent again if it comes back from the
  file. A message that is being sent cannot be discarded, and its line
  says "Sending".
- A settings write that failed is written again with the next save.
  Before, the next save that worked put the older file's values back:
  a fired reminder fired again, a removed star came back.
- Signing out holds every message that waits. Another account does
  not send it by itself. It also closes the starred list, the picture
  list and the quick-reply dialog.
- A snoozed chat came back only when a notification could be shown.
  With the window in front it stayed hidden. Now any message from
  someone else brings it back. A message that arrived while the app
  was closed still does not.
- "Tomorrow at 9:00" and "Next Monday at 9:00" were a day off near
  midnight when the clocks changed on the way. Days are now counted on
  the calendar.
- The picture list lost messages that shared a time with the last one
  of a page. Pages now continue after a message, not after a time.
- Send later is refused while a reply or files are in the box. Before,
  the text went to wait and the reply stayed for the next message.
- Picking ends when another chat is opened.
- An ordinary notification for a chat clears the reminder that a
  click would have gone to.
- The test that failed once: the test set-up returned when the chats
  were listed, which can be before the start-up answer. Until then
  snooze and pause do nothing. The set-ups now wait for both. The
  reviewer saw this 7 times in 600 runs under load.

Left as they are:

- Stars, reminders, snoozes and saved replies are kept for the device,
  not for the account. After signing in as someone else they are still
  listed.
- A held message is announced only in its own chat. There is no list
  of waiting messages across chats.
- A message hidden on this device still shows in the picture list.
- Quiet hours and the pause do not stop the taskbar flash.
- The tray's pause entry gives no feedback while the window is hidden.
- The chat details can say "Counting" for good when the count fails.
- The favourites editor refuses keycap emoji and takes any symbol.
- Copied text of picked messages keeps line breaks inside a message,
  so a message can look like two lines of the copy.
- Two reminders due at once in one chat show as one notification.
- The picture list and the often-sent texts read the whole store; not
  timed on a large one.
- Nothing tests that the half-minute loop calls the three checks; the
  tests call them directly.

## rc.75

- In Settings, the emoji that can be made favourites were in a box four
  rows high that scrolled by itself and had no scroll bar, so the list
  looked cut off. The whole list is now laid out and the dialog
  scrolls.

## rc.76

- In the chat list, a last message or a draft of several lines was
  drawn on several lines. The row has room for one, so the text
  spilled over the row above and below. Plain text is now put on one
  line there, as text with tags already was. The same holds for reply
  quotes and notifications, which use the same one-line form.
- A test draws the list at several text sizes and checks that a row's
  words lie inside the row.

## rc.77, history in two parts

Before, a chat with nothing stored said "Loading" until its whole
history had been walked, which is up to 500 requests. A fourth such chat
also waited for one of the three walks to end before its own began.

- The newest messages of a chat with nothing stored are fetched at
  once, three pages of twenty, whatever else is running. This does not
  take one of the three slots.
- When they are stored the job says so (`Job::recent`). The open chat
  reads its newest fifty from the store and is used as usual: reading,
  writing, reacting.
- The rest is queued as the same job and walked in the background. Its
  count goes on from the first part. A chat whose end is reached in the
  first part is finished there.
- While a walk runs, each report lets the reader ask for older messages
  again, so scrolling up follows the walk.
- A refresh asked for during the first part runs after it, as it does
  during a walk.
- A chat with messages stored opens from the store as before.

Not measured on a real account: how long the first part takes with
Beeper, and how the list behaves while a long walk runs.

The app's tests turn the two parts off in their set-up
(`Service::history_recent_first`). Most of them wait for a chat to show
and then count on its whole history being stored. Two tests in
`store/thread.rs` and the tests in `history/sync_tests.rs` run with the
two parts on.

## rc.78, blank lines in a message

Plain text already kept its blank lines. Text that Beeper hands over
with tags lost them:

- Two paragraphs (`<p>`) were drawn as two lines with nothing between.
  They now stand apart by a blank line, as in a browser.
- A paragraph or a division that holds only a line break was dropped.
  It is now one blank line.
- A line end in the source right beside a `<br>` counted as a second
  break. It no longer does.
- A message does not start or end with blank lines.

A blank line is a paragraph with no runs. Copy and export give it as an
empty line. The text that is sent was already trimmed at its ends only.

Not checked against a running Beeper: which of these forms Beeper uses
for a message sent with blank lines on each network.
