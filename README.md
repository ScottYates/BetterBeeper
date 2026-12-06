# Better Beeper

A desktop chat client for [Beeper Desktop](https://beeper.com), built on Beeper's
[Desktop API](https://developers.beeper.com/desktop-api/).

The chat UI talks to Beeper's REST API and its live WebSocket event stream. Beeper's built-in
**MCP** server is also connected at startup, and the tools it publishes can be listed from Settings.

> No screenshots in this repository. The development captures of this app show real contact
> names, phone numbers and private message text, so they are not published. The one image below
> is a synthetic sheet of the hand-drawn network glyphs and contains no user data.

---

## Features

**Chat**

- Sidebar across every connected network, with unread counts, pins, mutes, drafts and archive
- The header is a view switcher. Clicking "Inbox" opens a menu of Inbox, Unread and Archive,
  the current one is marked, and the label follows the view you pick
- There is no Voice calls row. Beeper's Desktop API has no calls endpoint at all; the v1 spec
  covers chats, messages, contacts, assets, search and setup. A call history entry could never
  list anything, so it was built once to check the live spec and then removed
- Note chats are pinned to the top of the list and are otherwise ordinary rows: same height,
  same padding, same preview line as every other chat, with a pin marking why they are up
  there. Clicking one opens the note. Its avatar is your profile picture, so it does not open
  the image viewer. The pin is a real pin, so a note can be unpinned from the header and it
  moves down with everything else
- Each avatar carries a brand glyph for its source network: Signal, Google Voice, Facebook,
  WhatsApp, Instagram, Telegram, Discord and about 20 more, drawn as inline SVG on a
  brand-coloured disc. An unmapped bridge falls back to a monogram, so a new network still
  reads correctly. Google Voice uses its real green-gradient mark on a near-black disc, because
  a green glyph on a green disc is invisible. Facebook and Messenger use the lowercase `f`,
  which is the part of the logo that survives being shrunk to 16 px on a coloured disc
- A bubble in a multi-network chat carries its own network badge, so you can see which bridge a
  message arrived on
- Drag the divider between the list and the thread to resize the conversation list (200-620px).
  Double-click the divider to reset it, or focus it and use the arrow keys
- The window is freely resizable, and both the window size and the list width are remembered
  between runs
- Text size is adjustable and remembered, in five steps from 90% to 150%. It scales the whole
  UI, so type, icons, bubbles and spacing grow together, and it is reapplied before the first
  paint so the window never opens at one size and then jumps to another
- Thread view with day dividers, read receipts, reply quoting, and per-message hover actions
- Beeper-style bubbles: the timestamp sits inside the bubble at its trailing edge, and sender
  names are hidden in one-to-one chats because the header already says who you are talking to
- Send, edit, delete, and emoji-react to messages
- Searching inside a conversation opens a second window listing every match, oldest first. Clicking one
  scrolls the conversation to that message; the counter, the arrows and Enter in the thread keep working
  exactly as they did. It opens by itself as soon as a search has hits, never takes the focus, stays on
  top, and closes with the search
- Share a message with several people at once. Ticking a row picks a person and
  sends nothing; the Send button sends to everyone ticked, one after another,
  and says how many messages that will be - Beeper takes one file per message,
  and every destination needs its own copies of every file. A refusal for one
  person does not stop the others, the picker says what happened to each of
  them, and a failure can be sent again without sending the messages that
  already arrived a second time
- The Share picker offers the Inbox's chats, all of them. It used to stop
  after twenty and keep a list of its own; now it is the same list the
  sidebar shows - not archived, not merged, pinned first - and it fills in as
  you scroll, asking Beeper for the next page when it runs out. The count
  under the list says how many chats there are, not how many happen to be on
  screen
- Attach files, which are uploaded to Beeper and then referenced by the message
- Paste an image straight into the composer with Ctrl+V. A pasted screenshot is a clipboard
  file with no text beside it, so there is nothing for the textarea to insert; it is uploaded
  and chipped onto the message instead. Works wherever focus happens to be in the thread, and
  an ordinary text paste is left completely alone
- Right-click any image in a message to open it, copy it, or copy its address. "Copy image"
  puts a real picture on the system clipboard rather than a path or a URL, so it pastes as a
  picture into this app and into anything else on the desktop
- Hide any message behind an arrow to get it out of the way, and delete one "on this device"
  only, for when you want a message gone for you without it disappearing for everyone else.
  Neither tells Beeper anything. A local delete leaves a tombstone you can click to bring the
  message back, because a delete that silently throws the text away is not one to do by accident
- Animated GIFs animate. They did not, for a long time, and the reason was not
  anything to do with images: the thread used to be cleared and rebuilt on every
  incoming event, and a detached `<img>` loses its playback and restarts at frame
  0. A typing indicator or a read receipt was enough to restart every GIF on
  screen, so in a busy chat they never appeared to move, while in a quiet chat
  they played fine
- An animated GIF in a thread plays three times and then stops on its own. The app draws
  the frames itself, with WebCodecs, because a GIF in an `<img>` cannot be paused: pausing
  freezes the picture on the exact frame that was showing, not on the first one, and
  pressing play again runs it until pause is pressed. The play and pause is in the
  right-click menu on the picture, because a left click on a picture opens it in the
  viewer and a button sitting on top of that would be a second thing to aim at. Opening a
  GIF in the full-screen viewer is left alone: that is an explicit request to watch it,
  so it plays as long as the window is open
- A GIF that turns out not to be an animation, or that cannot be decoded, stays an ordinary
  picture: still visible, still saveable from the right-click menu, and with no play item
  pretending it can be played
- Independent vertical scrolling for the chat list and the message thread, with infinite
  scroll backwards through history
- Type to narrow the chat list. With no conversation open, the first key you press opens a
  filter above the list and narrows it to the chats whose name contains what you typed, in
  the view you are already looking at. The count says how many of them are left, and Escape
  takes the filter back off. It is a filter over the list on screen, not a search: the
  magnifier still searches every conversation and every message
- Search inside the conversation that is open. The magnifier in the thread header opens a search
  row under the header, the matches are highlighted in the conversation itself rather than listed
  beside it, and Enter and Shift+Enter step through them. A fragment of a word finds the word, so
  "batt" finds "battery". The search reaches the whole conversation rather than only the part that
  happens to be on screen: a match further back is paged in, and a match Beeper has but this
  machine has never stored is fetched and drawn. The sidebar's search is a different thing and is
  unchanged: it searches every conversation at once
- Opening a chat always lands on its newest message, even when you were scrolled up in the
  previous one and even when images are still decoding
- Hover any row to archive it without opening it. The button becomes "Move back to inbox" on
  the same row once archived, so the Archive view is a two-way door. Archiving is confirmed
  against Beeper rather than assumed, and the one chat Beeper refuses to archive stays archived
  here anyway (see "Beeper accepts isPinned and then ignores it" below)
- Mute, pin, archive and mark-unread from the thread header
- Everyone in a conversation is one click away, listed by name with their phone number beside
  it. Beeper does not send that number with the people in a chat, so it is read out of Beeper
  Desktop's own store, where it lives keyed by the very id Beeper hands out. A person whose name
  is their own number is not given it twice, and a person who has no number is not given one
- Pinning is kept in this app rather than at Beeper. Beeper's Desktop API accepts
  `isPinned` on `PATCH /v1/chats/{id}` and then drops it, so the pin set lives in
  `settings.json` and the list is ordered by it
- `Esc` closes the open chat and returns you to the list
- Desktop notifications for messages that arrive while the window is in the background, with a
  full preference set under Settings > Notifications, including a master switch to turn them
  off entirely

**Tooltips**

- Every icon button has a hover tooltip, drawn by the app rather than the browser's native
  `title`, so it matches the rest of the styling and never flashes late
- Tooltips flip above or below the button depending on available space, and appear after a
  420 ms dwell so they do not fire as the pointer crosses the toolbar
- Labels follow state: the archive button reads "Archive chat" until you archive, then
  "Move back to inbox". The same applies to mute and pin

**Updates**

- The app checks GitHub for a newer release once a day, on launch, and **asks** before
  downloading anything. There is no silent path. Turn it off under Settings > About, or press
  **Check for updates** to ask on demand
- Accepting shows a small progress bar while the installer downloads, then the app closes,
  installs silently, and reopens by itself. Chat history, settings and the Beeper connection are
  all untouched by an update
- Declining is remembered, so a version you said no to is not offered again on every launch. Newer
  versions still are
- The install has to straddle a restart. The NSIS installer cannot replace the executable of a
  running process, so the downloaded file is stashed and the installer is spawned detached on the
  next launch, before any window is created. This is why the update is not applied in place
- A small window says what is happening while the installer runs, and it has a **Stop** button if
  the installer is hanging. If the install fails, the app comes back on the old version and says
  why, in words rather than an exit code. If something is holding the app's files, it says that
  too, because that is the one case where Windows has to be restarted
- Version comparison is numeric and pre-release aware: 1.10.0 is newer than 1.9.0, and 1.4.0 is
  newer than 1.4.0-beta.1, so an app on a final release is never offered a beta as an "update"

**Chat list layout**

- Collapsible search and filter rows under the Inbox header, matching Beeper's compact header
- Rows are ordered pinned first, then by recency. Notes to self count as pinned, which is what
  keeps them at the top by default, so unpinned they drop back into the recency order like any
  other chat. Archived chats drop out of the main list. Ordering is the only thing pinning
  changes; it never resizes a row

**Unread rows**

- A chat with new entries now announces itself on the row, not only through the count badge. It
  used to be the badge and nothing else, and an 18px pill at the end of a 300px row is easy to skim
  straight past, so finding what was new meant reading every badge rather than seeing it
- The row carries the state on four independent axes: a left accent bar, a heavier title, a brighter
  preview line lifted from `--text-dim` to `--text`, and the timestamp in the accent colour. Plus a
  faint accent wash, so a row is findable while scanning the list
- Nothing about it changes the row's height, so the list does not reflow when a message arrives.
  The avatar sets the row height; the preview line and the badge are both shorter than it
- Hover and the open row still win over the unread wash. All three states share one specificity, so
  source order is what decides it, and the unread rules are written before both
- The row class and the badge read one `isUnread()` predicate. Styling the row from a second,
  separately written condition is how a tinted bold row ends up beside a badge saying the chat is
  read, or the reverse

**Message width**

- A message uses the whole chat pane. It used to stop at `max-width: min(620px, 72%)`, which
  left a dead column down the right of any window with room to spare - the percentage, not the
  620px, was doing the damage at normal sizes. Short messages still hug their text, because the
  wrap is sized by content up to the cap
- The cap is now `min(100%, 880px)`. The 880px only matters on a very wide window, where a
  bubble stretched across 2000px would run to about 150 characters a line
- Inline images stay at their original 340px, and that is deliberate. Widening the cap to
  `min(100%, 520px)` looks correct and does nothing: the image sits *inside* `.msg-bubble`,
  which is `fit-content`, so the percentage resolves against a width the image itself is
  deciding and the browser answers with roughly the intrinsic size. Giving an image real room
  means letting the text bubble containing it grow to the full row, which changes the text
  layout as well. That is a bigger change than this one, and it is the obvious next step if
  the preview still reads as too small
- `check:layout` measures the rendered boxes against the real stylesheet, so a cap written as a
  percentage, a pixel value or a `calc()` all fail it. It drops from 6/6 to 2/6 on the old rule

**Image viewer**

- Click any image or avatar and it opens in its own frameless window on top of the app, sized
  to fill the same monitor the Better Beeper window is on, so it never appears over a different
  screen
- The window is always on top at `screen-saver` level and visible on all workspaces, so it stays
  put over full-screen apps. Only one viewer exists at a time, and closing it hands focus back
  to the chat
- Mouse wheel or trackpad zooms, anchored on the pointer so the pixel under the cursor stays put
- Click and drag pans once zoomed in (10% to 1200%)
- Double-click toggles between fit and 2.5x, `+` and `-` step, `0` resets, and `Fit` re-fits
  after the screen changes
- Click without dragging, `Esc`, or the close button closes the viewer

**Search**

- One box for both chat titles and full message history
- Scope filter (All, Chats, Messages), with the query highlighted in results
- Clicking a result jumps to that exact message in its thread

**New chat**

- Search contacts on any account and start single or group conversations

**Live**

- WebSocket event stream with automatic reconnection and backoff
- Messages, reactions and chat state update in place. The open chat is always subscribed, even
  when it is not one of the most recent

**Background work**

- Every chat has a refresh button, next to mute/pin/archive in the thread header. It re-syncs that
  one chat from Beeper, re-checking a chat the app previously believed complete - which is the way
  back from a chat that is quietly missing its older messages
- Refresh never blocks the window. The click queues the work and returns; the walk runs in the main
  process and the panel is how you watch it. It also jumps the queue, because you are looking at
  that chat
- A panel above the sidebar footer shows every job at once: what is running, what is waiting, and
  how many pages and messages each has done. It collapses by itself a few seconds after the work
  stops, and still shows the totals when idle
- Progress is announced a few times a second rather than once per page, and the walk hands the event
  loop back every 25 pages, so a chat with thousands of messages is background work rather than a
  stall
- The panel is rebuilt from a single status call at startup as well as from the live events, so a
  reload does not show an empty panel beside work that carries on regardless

**Sidebar**

- Rows are reused between renders. The list used to be cleared and rebuilt on every chat event and
  on the inbox timer, which destroyed each avatar image and repainted it from initials once its
  round trip landed - so every picture in the inbox blinked. A row is rebuilt only when something it
  draws changes, which also removes the per-chat `assets:resolve` call that came with every repaint

**MCP**

- Connects to Beeper's built-in MCP server at `http://localhost:23373/v0/mcp` on startup, and reports
  its status in the connect banner
- Settings lists the tools the server publishes, with their names and descriptions

**Security**

- OAuth 2.0 + PKCE with dynamic client registration, so there is no manual token copy-paste
- Access token encrypted at rest through Electron `safeStorage` (DPAPI on Windows)
- `contextIsolation` on, `nodeIntegration` off, strict CSP
- Message HTML passes through a DOM-based allowlist sanitizer, so a chat cannot inject markup
- Local media is served over a dedicated `beeper-file://` protocol instead of disabling
  `webSecurity`. That scheme is scoped to the two directories that actually hold chat media -
  this app's `history-media` folder and Beeper Desktop's own cache - and resolves `..` and
  symlinks before deciding, so it cannot be turned into a reader for the rest of the disk

---

## Requirements

- Beeper Desktop running on this machine, with the Desktop API enabled (Beeper > Settings >
  Integrations > Desktop API). It listens on `http://localhost:23373`.
- Node.js 20 or newer to build and run from source.

## Run from source

```bash
npm install
npm start
```

On first launch the app detects Beeper and walks you through approval. It registers itself as an
OAuth client, opens Beeper's own consent dialog, and exchanges the result for a token. You click
**Approve** once; the token is stored encrypted and reused on every later launch.

To paste a token yourself, use **Use a token instead** on the connect screen. Create one in
Beeper > Settings > Integrations > Approved connections, then **+**.

## Build and install

```bash
npm run dist           # build the installer, then silently replace the installed app
npm run dist:only      # build only, leave the installed app alone
npm run deploy         # re-run just the install, using the installer already in release/
npm run deploy:check   # report what would happen, install nothing
npm run pack           # unpacked build -> release/win-unpacked/
npm run icon           # redraw the app icon from build/icon.svg

npm run check:notify   # notification preference logic
npm run check:send     # optimistic-send bubble absorption
npm run check:rich      # message HTML sanitizing keeps the markup's structure
npm run check:pin       # pinning moves the row and flags it, notes included
npm run check:unread    # an unread row reads louder than a read one, in both themes
npm run check:update    # version comparison and installer selection, no network needed
npm run check:updatefailure # the update failure path, running the real handoff helper end to end
npm run check:archive   # archiving survives a Beeper that accepts and ignores it
npm run check:layout    # message bubbles use the full width of the chat pane
npm run check:composer  # the composer placeholder names one person and stays one line
npm run check:paste     # a pasted or dropped file becomes an attachment; a text paste is not swallowed
npm run check:threadopen # opening a chat keeps what the window already had, and focuses the composer
npm run check:scrollanchor # a reader scrolled up keeps their place through redraws, reconnects and search, and a search result opens on its message
npm run check:scrollanchorredproof # each of those rules is load-bearing: break one in the source and its case goes red
npm run check:searchresults # the results window lists what the search found, and a click reveals that hit
npm run check:searchresultsredproof # each of those rules is load-bearing: break one in the source and its case goes red
npm run check:threadsearchredproof # each of those rules is load-bearing: break one in the source and its case goes red
npm run check:threadwindow # a ten-thousand-message conversation draws a window of rows, and the reader keeps their place
npm run check:threadwindowredproof # each of those rules is load-bearing: break one in the source and its case goes red
npm run check:notificationclick # a notification click opens that chat and puts the cursor in it
npm run check:imagecopy # which image URLs may be copied, and how they map back to bytes
npm run check:api       # the preload surface, the IPC handlers and the renderer agree
npm run check:settings  # a save keeps unknown settings and drops the retired ones
npm run check:sidebar   # rows are reused rather than repainted, and jobs are visible
npm run check:refreshchats # the chat list refresh tells the truth about what arrived
npm run check:participants # everyone in a conversation is named and ordered properly
npm run check:participantnumbers # the phone numbers are read out of Beeper's own store
npm run check:people # the people list shows the number beside the name
npm run check:visibility # hiding and locally deleting a message, and surviving a restart
npm run check:gif       # an animated GIF really advances frames on screen
npm run check:gifplayer # a GIF plays three times, then stops, and the menu over it works
npm run check:gifrebuild # the thread is only rebuilt when what it draws changed
npm run check:syntax    # every JS file parses, so a broken check cannot pose as an app crash
npm run check:bump      # the semver level chosen from a commit message is right
npm run check:released  # every push to main has a release, and the old ones are gone
npm run check:prune    # the cleanup check goes red when the old builds come back (new)
npm run check:releasedlock  # a build held open by another program is not a build on the disk (new)
npm run check:icons     # network glyphs, including the self-coloured Google Voice mark
npm run check:appicon  # the icon files still match the artwork, and the app uses them
npm run check:ascii     # documentation and code comments stay ASCII
npm run check:live     # send a real message, then assert the thread and the list are intact
```

Two of the clipboard checks need the app running and a real clipboard, because only a real
clipboard can answer whether something is pasteable. They attach and remove an attachment in the
Note to self chat and never send a message:

```bash
"Better Beeper.exe" --remote-debugging-port=9222
npm run check:paste-live
npm run check:imagecopy-live   # copies an image, then pastes it straight back
```

## The app icon

The artwork is one file: `build/icon.svg`. Everything else is drawn from it.

The mark is a white speech balloon on the app's accent blue with "BB" knocked out of it in
the plate colour. The letters are drawn as paths rather than set as text, so the icon never
depends on a font being installed on the machine that builds it.

```bash
npm run icon        # redraw build/icon.ico and src/assets/icon.png from build/icon.svg
```

| file | who uses it |
|---|---|
| `build/icon.svg` | the artwork, and the only file edited by hand |
| `build/icon.ico` | electron-builder puts it in the executable, the installer and the shortcuts |
| `src/assets/icon.png` | packed into the app, and handed to the windows so they carry the icon too |

The `.ico` is written by hand rather than by a library, because a file format this small does not
need a dependency: a six byte header, a sixteen byte directory entry per size, and the images.
It holds all seven sizes Windows asks for (16, 24, 32, 48, 64, 128 and 256), drawn at each size
rather than shrunk, which is the difference between an icon that looks sharp in the taskbar and
one that looks like a smudge.

`npm run check:appicon` redraws the artwork and compares the result with the files in the
repository, byte for byte, so an edited artwork that was never regenerated is caught instead of
quietly shipping the old picture. `node tools/app-icon-redproof.js` breaks the files on purpose
in a copy of the tree and insists the check notices.

The drawing is in device pixels, one for one. A capture is the size of the window **times the
display's scale factor**, so on a display set to 150% a 16 pixel window captures 24 pixels and the
icon would come out at the wrong size - the same artwork giving a different file on every
machine. The renderer forces the scale factor to one, so the files are the same size everywhere
and the check reproduces the repository's files wherever it runs.

## Releasing

**Every push to `main` gets a release.** `npm run release` does the whole thing, and the
version number is not a judgement call - it is derived from the commit messages since the last
tag:

| commits since the last tag | bump |
|---|---|
| `fix:` or `perf:` | patch |
| `feat:` | minor |
| a `!` after the type, or a `BREAKING CHANGE:` trailer | major |
| anything else, including `docs:` and `chore:` | patch |

It never declines to cut a release, because `check:released` would then fail forever on a push
that semver says needs nothing. Semver picks how big, not whether. `--bump=<level>` overrides
the derived level, and `--dry-run` prints the decision without changing anything.

The steps, in order: bump `package.json`, build to a scratch directory, install over the
existing copy, `gh release create` tagged on `main`, then **fetch the published asset back and
compare SHA-256 against what was built**. That last step is not ceremony. A CLI reporting
success is not evidence that 90 MB arrived intact, and a truncated upload looks exactly like
success until somebody tries to install it.

`check:released` is the enforcement. It fails when `main` is ahead of the newest tag, and when
`package.json` and that tag disagree, which is the usual way a version bump gets lost between
the commit and the upload. It is read-only, so it is safe to run at any time.

### Keeping the disk clean

A release leaves two large things behind: a 91 MB installer on GitHub and a 427 MB build
directory in the workspace. Nothing used to remove either, and 101 releases had turned into
9 GB of assets before this was swept.

- `npm run prune` keeps the three most recent releases and the three most recent build
  directories, and removes the rest.
- `npm run prune:dry` says what it would remove and stops.
- The release script runs the prune itself, after the published asset has been hashed and
  verified, so the cleanup happens as the work goes rather than in a sweep somebody has to
  remember.

The git tags are never touched: `gh release delete` without `--cleanup-tag` leaves them, so
the version history, `git describe` and the release script's next version all keep working.
A file that something else has open is reported and left for the next run rather than
failing a release that is already published.

`check:prune` is the proof that the rule is load-bearing: it makes an old build appear on
the disk, shows `check:released` going red for it, removes it again, and shows the check
green. The tool half runs on a temporary folder, so the proof never costs anything real.

`check:releasedlock` covers the other half of the same rule. A build directory that could
not be removed because one file in it is open - the desktop app running out of the build
folder, or a file indexer with a handle on it - is not a build sitting on the disk, so
those bytes are reported rather than counted. The split is measured by asking the
operating system, the same question the shell asks: a file can only be deleted if every
handle on it was opened with `FILE_SHARE_DELETE`, so asking for DELETE access to it
answers exactly "could this be removed?". Nothing is renamed, moved or deleted to find
out. The proof holds a file open for real, with an exclusive handle, and shows the check
stop counting it.

Two details worth knowing if you run this by hand:

- `gh` creates the tag on the remote only. Both scripts `git fetch --tags` first, because
  otherwise the repo you just released looks unreleased forever.
- The breaking-change trailer is matched case-sensitively, as the spec defines it. Bodies
  routinely say "not a breaking change", and reading that as a major would be worse than
  missing an unlabelled one.

`npm run dist` is the one command you need. It builds the NSIS installer and then runs it with
`/S`, so the copy in **Start menu -> Better Beeper** is replaced for you. You never run the setup
file by hand.

`tools/install-update.js` does the install side:

1. Finds the existing install through the per-user uninstall registry key, so a custom install
   directory still works. Falls back to `%LOCALAPPDATA%\Programs\Better Beeper`.
2. Closes any running copy. The app runs as 4 processes, and the installer cannot replace locked
   files, so an open window would otherwise fail the install.
3. Runs the installer silently through NSIS `/S` and waits for it.
4. Verifies by content, comparing the SHA-256 of the installed `resources/app.asar` against the
   freshly built one. Timestamps do not work here: the installed exe carries the timestamp of
   the build inside it, which is older than the setup.exe that carries it. Comparing content
   also makes a repeat `npm run deploy` a no-op that still passes.

To stop the installer closing your window, use `npm run dist:only` and update by hand.
`node tools/install-update.js --keep-running` skips step 2 as well.

---

## Configuration

Open **Settings** from the gear icon in the sidebar.

| Setting | Notes |
| --- | --- |
| Theme | `system`, `dark`, `light` |
| Text size | `Small` through `Largest` (90% to 150%). Scales the whole UI and is restored before the first paint |
| Enter to send | Off to use `Ctrl/Cmd+Enter` instead |
| Mark read on open | Applies when you open a chat |
| Show desktop notifications | Master switch; off means no notifications at all |
| Show in the notification | `Sender and message text`, `Sender only`, or `Nothing` |
| Also notify for muted chats | Off by default, so muted chats stay quiet |
| Play a sound | Silent notifications when off |
| Notify while focused | Off by default, so you only hear about messages when the window is in the background |
| Check for updates automatically | Once a day; always asks before downloading. Settings > About also has a manual check |

Notifications never fire for your own outgoing messages, and clicking one restores and focuses
the window. The logic lives in `src/main/notify.js` as pure functions, so it can be checked
without a live message:

```bash
npm run check:notify    # 18 cases across every preference combination
```

The conversation list width, and the window size, position and maximized state, are remembered
automatically and need no setting. Stored bounds are clamped to whichever display currently
owns them, so unplugging a monitor cannot strand the window off-screen.

Data lives in Electron's `userData` directory, which is `%APPDATA%\Better Beeper` on Windows.
The directory is named after `productName`, not the npm package name.

- `auth.json` holds the OAuth client and access token, encrypted
- `settings.json` holds preferences, the AI endpoint and the encrypted key

**Disconnect** in Settings revokes the token at Beeper and deletes the local copy.

### Upgrading from "Beeper Desktop Chat"

The app was renamed to **Better Beeper**. Preferences migrate automatically: `settings.json` is
copied out of the old `%APPDATA%\Beeper Desktop Chat` folder on first launch.

The stored Beeper token does not migrate. Electron's `safeStorage` binds its ciphertext to the
app name, so a token encrypted as "Beeper Desktop Chat" cannot be decrypted as "Better Beeper".
You will be asked to approve the connection once more in Beeper. After that the token is stored
and reused like any other.

The previous install folder at `%LOCALAPPDATA%\Programs\Beeper Desktop Chat` is left on disk
after the first install under the new name. It is unused and safe to delete.

---

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl/Cmd + N` | New chat |
| `Ctrl/Cmd + F` or `Ctrl/Cmd + K` | Focus search |
| `Enter` / `Shift+Enter` | Send / newline |
| `Esc` | Close the open chat; close menus, popovers, modals and the image viewer first |
| Wheel | Scroll the list under the cursor; zoom inside the image viewer window |
| Drag | Pan inside the image viewer window |

---

## Architecture

```
src/
  main/            Node side. Owns the Beeper token; the renderer never sees it.
    main.js          app lifecycle, window, beeper-file:// protocol, notifications
    config.js        endpoint map, OAuth constants, page sizes, timeouts
    auth.js          OAuth 2.0 + PKCE, RFC 7591 client registration, loopback redirect
    token-store.js   encrypted token persistence
    settings.js      preferences
    beeper-client.js REST client (chats, messages, assets, contacts, search)
    beeper-ws.js     WebSocket event stream with backoff reconnection
    mcp-client.js    MCP client for Beeper's built-in server
    ipc.js           the whole renderer-facing IPC surface
    participant-numbers.js  read the phone numbers out of Beeper Desktop's own store
  preload/
    preload.js       contextBridge: the only surface the renderer can reach
  renderer/
    index.html       app shell
    styles.css       design tokens, dark/light themes
    js/              main, sidebar, thread, modals, state, api, ui, util, gif-player
    viewer.html      the image-viewer window's own shell
    viewer.css       viewer chrome: zoom badge, toolbar, hint
    js/viewer.js     viewer zoom / pan / close, standalone (no preload, sandboxed)
  tools/
    cdp.js           dev helper: evaluate JS in the running renderer, capture screenshots
    click.js         dev helper: dispatch a real mouse click on an element
    wheel.js         dev helper: dispatch a real wheel event, assert the target scrolled
    drag.js          dev helper: dispatch a real press-move-release, assert the drag landed
    hover.js         dev helper: move the real mouse onto an element, assert hover-only UI shows
    press-key.js     dev helper: send a real key press, assert keyboard shortcuts
    verify-asar.js    dev helper: hash every src/ file against a packaged app.asar
    install-update.js post-build: silently replace the installed copy, then verify it
    notify-check.js   check: notification preferences, no app or message needed
    send-check.js     check: optimistic-bubble absorption in the live state module
    send-harness.html page that hosts send-check.js (a data: URL cannot import ES modules)
    rich-text-check.js  check: the message HTML sanitizer keeps lists, links and emphasis
    rich-harness.html   page that hosts rich-text-check.js, for the same reason
    live-send.js      check: drive the running app's composer end to end
    pin-check.js     check: pin and unpin move the row and its flag, notes included
    pin-harness.html page that hosts pin-check.js, for the same reason
    archive-check.js  check: an archive survives a Beeper that accepts and ignores it
    archive-harness.html  page that hosts archive-check.js, for the same reason
    layout-check.js   check: a message bubble fills the chat pane, measured not grepped
    layout-harness.html  page that hosts layout-check.js, against the real stylesheet
    syntax-check.js   check: every JS file parses, so a broken check cannot look like a crash
    harness-guard.js  dev helper: a check harness expires on its own instead of being killed
    thread-search-check.js  check: searching inside the conversation that is open
    thread-search-redproof.js  prove the search check fails when the rules are broken
    release.js        bump the version from the commits, build, install, publish, verify by hash
    released-check.js check: every push to main has a release
    released-locked-redproof.js  prove a build held open is not counted as a build
    locked-bytes.ps1  ask Windows which of those bytes could be deleted right now
    bump-check.js     check: the semver level a commit message produces is the right one
    icon-check.mjs    check: every network glyph still renders, self-coloured or not
    build-icon.js     draw the app icon from build/icon.svg into the .ico and the png
    icon-render.js    the renderer that draws the artwork at every size Windows wants
    icon-format.js    the .ico container, written and read back in plain JavaScript
    app-icon-check.js check: the icon files still match the artwork, and the app uses them
    gif-writer.js     build a GIF byte by byte, for the checks that need a known file
    gif-player-check.js check: a GIF plays three times, then stops, and the button works
    gif-player-harness.html  page that hosts gif-player-check.js
    gif-player-redproof.js  prove the player check fails when the player is broken
    people-check.js    check: the people list shows the number beside the name
    people-harness.html  page that hosts people-check.js
    people-redproof.js  prove the people checks fail when the feature is broken
    participant-numbers-check.js  check: the phone numbers are read out of Beeper's store
    app-icon-redproof.js  prove the icon check fails when the files are broken on purpose
    update-failure-check.js  check: run the real handoff helper against real executables, and see what it leaves behind
    update-failure-redproof.js  prove the failure-path checks fail when the rules are broken
    ascii-check.js    check: markdown and code comments stay ASCII
    badge-probe.js    dev helper: prove glyph badges stay square and monograms stay pills
    glyph-sheet.js    dev helper: render every shipped glyph large, on real badge colours
    glyph-candidates.js  dev helper: render one network's candidate marks side by side
    gv-preview.js     dev helper: compare Google Voice mark candidates side by side
    msg-dump.js       dev helper: dump raw message records behind the last few bubbles
    window-bounds.js  dev helper: report real browser-window bounds (Browser domain)
    probe-bounds.js   dev helper: seed settings.json windowBounds to test restore clamping
```

### Matching Beeper's behaviour

A few things had to be worked out rather than read off the spec, because the API returns data
that Beeper's own UI interprets on the client side:

- **Note to self** is detected structurally, as a chat where every participant has `isSelf` set,
  rather than by matching the title. That way it covers both Beeper's "Note to self" and
  Signal's "Signal Note to Self". It is a Signal chat, so it also carries a Signal network badge
  and can legitimately contain a second note chat. The list shows each as its own row.
- **Timestamps sit inside the bubble** at its trailing edge, and sender names are suppressed in
  one-to-one chats. Both match Beeper.
- **A read receipt is somebody else's read.** Beeper's `seen` map names every account that has read a
  message, and on a message of yours it names *you* first, with the time your own window marked the
  conversation read - a second or two after you hit send, because the message is on screen in your
  window as you send it. That is not a delivery, so the receipt on your messages is the read time of
  somebody **else**, and a message nobody else has read carries no receipt at all - just the tick
  that says it was sent. The rules live in `read-receipts.js` and are checked under plain node by
  `npm run check:readreceipts`.
- **Network glyphs are hand-drawn.** Beeper reports network names but never ships artwork, so
  `network-icons.js` holds a mark per network on a 16x16 grid, rendered white on the
  brand-coloured badge. Unknown networks fall back to a monogram.

  ![Network glyphs](docs/network-glyphs.png)

- **Google Voice is the exception.** Its real mark is a green gradient, and its brand disc is
  also green, so a self-coloured glyph on the usual disc renders as a flat green circle with an
  invisible speck. That was verified, not assumed. It ships its own near-black disc through
  `badgeBackground()` and paints itself, like the real app icon. Every other mark stays
  monochrome so the list still reads as one set.
- **A round badge needs a square box.** The badge carried `padding: 0 3px` with
  `box-sizing: content-box`, because a two-letter monogram needs horizontal room. That padding
  applied to every badge, making them 23x21, and `border-radius: 50%` on a non-square box draws
  an oval rather than a circle, so all 87 badges were subtly squashed. Glyph badges are now a
  fixed 21x21 circle and the monogram fallback has its own `.is-mono` pill. `check:live` asserts
  the square-ness, and that assertion was confirmed by reintroducing the bug (87 ovals at
  31x25).
- **`markRead` runs on every re-render**, so a message Beeper refuses to mark read would retry
  forever and bury the thread under identical error toasts. Failures are remembered per
  `chat/message` for a minute before being retried.

### Behaviours that are easy to break

Each of these caused a real bug here.

- **Rebuilding the thread kills every animated image in it.** `clear()` followed by a fresh
  build detaches each `<img>`, and a detached image stops playing and restarts at frame 0. The
  thread was rebuilt on every incoming event, so a read receipt was enough to restart the GIFs
  several times a second. The rebuild is now skipped when `threadSignature` says nothing drawn
  has changed, and the `<img>` elements are cached so a rebuild that really is needed disturbs
  them as little as possible. Adding a field to `messageNode` without adding it to the signature
  is the regression to watch for: `check:gifrebuild` fails on exactly that.
- **A rebuild that looks identical is not free.** It is easy to assume re-rendering the same
  rows is harmless. Measured on this app, ten updates that changed nothing on screen produced
  220 DOM mutations, and the same ten produce none now.

- **A socket reconnecting is not the user asking to see the newest message.** The live event
  socket reconnects on its own, and the handler used to re-open the open chat to catch up on
  what it had missed - which pins the view to the newest message and takes the caret with it.
  A reader halfway up a long conversation was thrown to the bottom every time. The chat is
  now re-read in place, and `openChat` keeps its own meaning: show me its newest message.
- **"I could not put you where you asked" is never answered with "here is the newest
  message".** A search hit further back than the thread had drawn used to fall back to
  scrolling to the bottom, so stepping through hits looked like the search had gone to the
  newest message instead of to the match. The search now pages back until the hit is drawn,
  and a hit that still cannot be drawn is said so in the search note and leaves the reader
  where they were.
- **A reader's place is a message and its offset, remembered - not read back from the
  screen.** A redraw changes the height of everything above the viewport (the scroll-up hint
  appearing or going, an image that has not decoded yet), so a pixel offset alone shows a
  different message afterwards. The anchor is the message at the top of the viewport and
  where it sits, and it is kept across redraws: the browser snaps scroll positions, so
  putting a row back lands a fraction of a pixel short, and re-reading the screen let that
  error accumulate - measured at 4.6px over the sixty redraws of a deep search, one twelfth
  of a pixel at a time. `check:scrollanchor` measures a named row's offset before and after,
  because "the scroll position did not change" and "the reader is looking at the same
  message" are different claims, and only the second one matters.
- **A jump to a hit has to close the window `scrollToBottom` leaves open.** For 1.5s after a
  chat opens, the thread re-pins the view to the newest message on every frame while images
  decode, and treats the scroll events that causes as its own. A jump to a search hit inside
  that window closes it, or the next frame puts the reader back at the newest message.
  `check:scrollanchor` pumps those frames by hand instead of waiting in milliseconds: a window
  that is never shown draws them slowly - about one a second, and none at all with 3000 rows
  drawn - so a case that waits on the clock cannot see the re-pin at all.
- **A search result is nearly always further back than the page a chat opens with.**
  `openChat(chatID, { focusMessageID })` drew the newest page and then asked `scrollToMessage`
  for a hit that had never been drawn, so clicking a result opened the chat at its newest
  message and said nothing about it. The result now carries the time its message was sent -
  the store calls it `ts` and Beeper calls it `timestamp` - and the thread pages back to that
  time before it jumps. Paging rather than fetching is the point: a message drawn on its own,
  with nothing either side of it, is not what somebody clicking a search result asked to see.
  Only when the store will not page that far is the message fetched from Beeper by itself,
  and one that cannot be drawn at all is said so rather than answered with a move somewhere
  else.
- **A debounced page load outlives a chat switch.** The scroll handler debounces the history
  page by 140ms, so scrolling up in one chat and then opening another paged the chat that had
  just been opened, and took its scroll-up hint away with it. The debounced call now carries
  the chat it was asked for and does nothing if that is not the chat that is open when the
  timer fires.
- **A second window that opens by itself must not take the focus.** The results window is shown with
  `showInactive()` on `ready-to-show`, never with `show()`: the query is being typed into the thread,
  and a window that stole the caret would take the next keystroke out of it. `check:searchresults`
  reads the window's own source for that, because opening the real window to see whether it took the
  focus would put a window on the desktop.
- **A list that keeps state of its own drifts from the counter it belongs to.** The results window
  draws the payload it was given and nothing else: the rows are the search's own hits in the search's
  own order, and the current row arrives as a push. It keeps no count of its own - the number in its
  summary is the payload's own hit count, and the rows are in the order the payload gave them - so the
  list and the `3 of 12` in the thread cannot disagree about how many there are or which is which.

- **A GIF in an `<img>` cannot be paused.** There is no way to stop a native animated GIF,
  and drawing one onto a canvas always gives frame 0, so the current frame cannot be
  snapshotted either. The app therefore decodes the file itself with the WebCodecs
  `ImageDecoder` and draws the frames onto a canvas. That is the whole reason the play and
  pause exists: pausing freezes the picture on the exact frame that was showing, which the
  browser would not let anyone do.
- **A GIF that is decoded but never drawn still passes a counter.** The counters the player
  keeps say how many frames went past, so a player that decoded every frame and threw the
  pictures away would look correct to them. `check:gifplayer` samples the canvas itself and
  compares the colours it finds, and the red proof breaks the drawing on purpose to prove
  the check notices.
- **Three loops is the automatic playthrough, not a limit.** The GIF stops by itself after
  three loops because that is what a reader in a busy chat wants. Pressing play afterwards
  runs it until pause is pressed, because a reader who asks to watch a GIF wants to watch it.
- **A picture cannot have two left-click meanings.** A left click on a picture opens it in
  the viewer, so the play and pause is in the right-click menu rather than a button over the
  picture. The menu item has to say what the press will do, and the label is built from the
  player's own state, so a picture that has stopped by itself says "Play animation" and a
  picture that is still going says "Pause animation".
- **A scheme that is allowed to show a picture is not allowed to read it.** The player has
  to `fetch()` the bytes to decode them, and `connect-src` is the directive that governs
  `fetch()`. `beeper-file:` was in `img-src` but not in `connect-src`, so the request was
  refused, the GIF fell back to an ordinary `<img>`, and the menu had no play item on it at
  all. The symptom was "the feature does not work", and the cause was a one-word policy
  in the page's `<meta>` tag. The red proof breaks that policy on purpose now.
- **The bridge does not send the phone number of the people in a chat.** A chat's
  participants arrive as an id, a name, a picture and a few flags, and the bridge's schema
  says the number is "omit if unknown" - which for most of a phone network's contacts it is.
  Measured on the live account: not one of the 492 participants across 200 chats carried
  one, and the bridge's own contact list is empty for the Google Voice account, where most of
  those chats live. The number is read out of Beeper Desktop's own store instead, where it is
  keyed by the very id the bridge hands out. The check that proves it uses the shape the
  bridge really sends, so a fixture that claims a number arrives would pass forever.

- **The HTML sanitizer must nest, not just filter.** The allowlist walk appended each
  cleaned element and then appended that element's children as its *siblings*, so every
  permitted tag rendered empty with its content hoisted beside it. A plain `<p>` still looked
  right because the text survived, which is exactly why this went unnoticed, but a bulleted
  message arrived as an empty `<ul>` followed by loose `<li>`s: bullets out in the margin,
  no hanging indent, and a large gap between items. `<em>` and `<strong>` lost their emphasis
  and `<a>` stopped being a link. The children now go inside the element. `check:rich` covers
  it, and was confirmed by putting the two lines back the wrong way round: 9 of 19 assertions
  fail, reporting `ul had siblings: UL,LI,LI`.
- **Message bodies need `white-space: pre-wrap`, which turns source formatting into blank lines.**
  That rule is what makes a plain-text message keep the line breaks the user pressed. It also means
  the newlines a sender's *HTML* is indented with become visible: a list arriving as
  `<ul>\n<li>a</li>\n<li>b</li>\n</ul>` rendered with an empty line under every bullet, even after
  the nesting was fixed. The sanitizer now drops whitespace-only text nodes, but only where they
  are clearly formatting: the parent is a list, or an element sibling is a block-level element.
  Inline spacing is left alone, because the single space in `<strong>a</strong> <em>b</em>` is
  content, and removing it would run the words together. `check:rich` asserts both directions.
- **Unpinning a note chat appeared to do nothing.** The note-to-self rows were built by their own
  `noteItem()` that hard-coded the pin flag, and were appended from a partition of the list ahead
  of everything else. So a note could be unpinned with the header button and nothing on screen
  would change: the button said off while the row kept its paperclip and stayed at the top. Note
  chats are now pinned by default because `isPinned()` treats them that way, and they go through
  the same sort and the same flag builder as every other row. `check:pin` covers the round trip
  for both kinds of chat, and drops from 11/11 to 2/11 if the hard-coded flag comes back.
- **Two copies of the app can both be running, and only one owns the debug port.** A dev run that
  fails to bind `:9222` leaves the installed copy answering every `tools/cdp.js` evaluation, so a
  change looks like it did nothing. `cdp.js` now prints the URL it attached to on every call,
  which is the fastest way to notice. `check:rich` also runs against a throwaway profile, since
  Chromium caches `file://` modules in `userData` and a check that inherits that cache is not a
  check.
- **A broken check looks exactly like the app crashing.** A comment containing backticks was
  written inside the template literal holding a check harness's page script. The backticks
  closed the string early and the file became a `SyntaxError`, which under `electron` is an
  uncaught exception in the main process: a modal "A JavaScript error occurred" dialog on the
  desktop, naming `tools/layout-check.js` and not the app. The app was fine the whole time.

  Two things now stop that recurring. `check:syntax` runs `node --check` over every JS file in
  plain Node, with no window and therefore no possible dialog, and it also extracts each
  harness's page script out of its template literal and parses that - a file can be perfectly
  valid and still be broken inside the string. It caught both mistakes made here: a comment
  with backticks, and a parameter shadowed by a `const` in the same function. Each harness also
  installs `harness-guard.js`, so a stalled check exits on its own instead of waiting to be
  killed from outside - being killed is what turns a bad moment into a dialog. Neither would
  have helped if the mistake had been made inside the renderer, but the renderer is loaded and
  exercised by the app itself on every launch.
- **Beeper accepts `isPinned` and then ignores it.** `PATCH /v1/chats/{id}` answers 200 and
  returns the value from before the change, and a fresh `GET` a second later confirms nothing
  moved. Verified on 4.3.160 across Signal, Google Voice and Matrix, while `isMuted` and
  `isLowPriority` on the same endpoint do apply, so it is the field and not the call. The pin
  set is therefore kept in this app, as a map of chatID to the user's choice. It is a map and
  not a set of pinned ids because Beeper does report some chats as pinned on its own, the
  note-to-self rows, and a set could add those but never remove them. The client still sends the
  PATCH, so that the two sources agree if Beeper ever starts honouring the field, but it never
  merges the response: that response carries the pre-change value and would undo the pin.
- **Beeper also ignores `isArchived` for its own built-in "Note to self" chat.** Same shape as
  the pin: `PATCH /v1/chats/{id}` answers ok, and a fresh `GET` still reports `isArchived`
  false. It is specific to that one chat, though - ordinary chats and the Signal note-to-self
  chat archive and restore fine, which is why this went unnoticed for so long.

  The old code set the flag optimistically and trusted it. That made the archive look broken:
  the row would leave the list for a moment and the next chat event would merge Beeper's stale
  value straight back in. Archiving now reads the chat back afterwards and compares. Only when
  Beeper disagrees is the user's choice recorded locally, and the list filters on the resolved
  value rather than on the raw field.

  Two details matter. Nothing is recorded when the confirming `GET` itself fails, because a
  request that could not be checked is not evidence that it was ignored. And the read is
  retried a few times, because the `GET` is not ordered behind the `PATCH` - Beeper can report
  the old value for a moment after accepting a write, and a single read made an ordinary
  archive look ignored. Only `true` is ever stored, with restoring deleting the entry, so the
  override map stays limited to the chat that needs it and an archive made in another Beeper
  client is not shadowed here.

  `check:archive` drives this against a stub that can be told to ignore the request, or to
  apply it late. It drops from 11/11 to 6/9 if the confirmation is removed.
- **Construction-time window bounds are wrong on a mixed-DPI desktop.** The width and height
  passed to the `BrowserWindow` constructor are converted using the *primary* display's scale
  factor, so on a second monitor at a different scale the window arrives at the wrong size. A
  window asked for 720x520 opened at 480x347 on a primary display set to 150%. Position was
  unaffected, which made it look like a clamping bug. Re-applying the same bounds with
  `setBounds()` once the window exists uses the scale of the display it actually landed on, and
  the size then holds. The position has to be guarded with `Number.isFinite` the same way the
  constructor guards it, because `setBounds` converts its arguments eagerly and throws on
  `undefined` on a first run with nothing stored.
- **Pick the viewer's display from the window, not from a rectangle.** The viewer opens full-size
  on one monitor, so getting this wrong drops an always-on-top window over whatever the user is
  working in. It first used `screen.getDisplayMatching(mainWindow.getBounds())`, which answers
  "which display overlaps this rect" and returned the primary display on a multi-monitor setup.
  It now asks `mainWindow.getDisplay()`, which is the question being asked, and keeps
  `getDisplayMatching()` only as a fallback.
- **Text size uses page zoom rather than a CSS `font-size` override.** Three things in this UI
  convert between pointer coordinates and CSS pixels: the sidebar splitter, which sets the width
  from `event.clientX`; the tooltip placement; and the popover clamping. The sidebar also carries
  a 200-620px clamp. Scaling only the type would grow the words while every box, every pointer
  calculation and that clamp kept describing the old size, so the splitter would drift out of
  step with the divider it is supposed to be dragging. Page zoom scales type, boxes and hit
  targets together and keeps all of it in one coordinate space. It is also the mechanism the View
  menu's `zoomIn` / `zoomOut` / `resetZoom` roles already used.
- **Chromium restores its own page zoom after you set one.** Page zoom is persisted per origin,
  so a zoom set through the View menu, or by an earlier version of the app, comes back on the
  next launch and overwrites anything applied before the document loaded. The symptom is
  confusing: the setting is stored correctly and the Settings dialog shows the right value while
  the window is not that size. Both windows re-apply the saved scale on
  `did-finish-load`, so the stored value wins.
- **The optimistic bubble must be inserted before the send round trip, not after.** Beeper can
  deliver the authoritative copy over the WebSocket while `sendMessage()` is still awaiting its
  response; the Signal bridge does this reliably. The placeholder was originally created from the
  response, so it did not exist yet when the echo arrived, could not be absorbed, and the real
  message landed beside it. The placeholder then sat on "Sending" forever, because a placeholder
  only ever leaves by being absorbed. It now goes in first under a local `~txn:` id, and once the
  response returns, `rekeyMessage()` adopts the `pendingMessageID` Beeper hands back so the
  authoritative message merges into that same bubble. Re-keying is a no-op when the echo already
  absorbed it, which is the good case.
- **A reaction is its own message row.** A `REACTION` event carries its own `id` and
  `linkedMessageID`, and it renders inside the row of the message it reacts to. Anything that
  counts rendered rows by `data-message-id` will double-count every message that has a reaction
  on it; count the `.msg-bubble` text instead. `tools/live-send.js` was wrong this way and
  reported a phantom duplicate that did not exist.
- **Some Beeper endpoints answer 204 with no body.** Unarchiving a chat succeeds but resolves to
  `null`, so `if (!ok) return` silently discards a successful call. Callers that must tell
  success from failure use `callOk()` from `api.js` and compare against the exported `FAILED`
  sentinel instead of testing the result for truthiness.
- **Chrome's scroll anchoring fights "scroll to bottom".** When an image above the viewport
  finishes loading, Chrome shifts `scrollTop` to keep the anchored node still, and that fires a
  scroll event, which the app would otherwise read as the user scrolling up and abandon the
  pending re-pin. `thread.js` suppresses scroll-driven `atBottom` updates for a short window
  after `scrollToBottom()`, and any real input (wheel, touch, click, key) ends that window
  immediately.
- **An optimistic bubble and its confirmed message can both be empty.** A send drops a `pending`
  placeholder into the thread immediately, and the real message arrives later over the WebSocket
  or the send response. `absorbPendingPlaceholder()` folds the second into the first instead of
  appending a duplicate, but it used to bail out on `if (!incoming.isSender || !incoming.text)`,
  and an attachment-only send has no text on either side. The result was a second bubble that
  never resolved, sitting on "Sending" forever. Both texts are now normalised to `''` before
  comparison, and text-less matches get a 60 s window instead of 3 minutes so an unrelated media
  message cannot swallow the placeholder later:

  ```bash
  npm run check:send    # 8 cases: text, attachment-only, older/newer, foreign sender, re-key
  ```

  The check runs the real `state.js` in a harness page (`tools/send-harness.html`), so it needs
  neither a running app nor a network.

  `npm run check:send` covers the module in isolation. `npm run check:live` covers the whole
  path: it drives the real composer in a running app, sends one uniquely tagged message to Note
  to self, waits for the REST round trip and the WebSocket echo, then asserts the thread holds
  exactly one copy of it and nothing on "Sending". It also guards the list itself: no ghost
  reaction rows, no oval network badges, and note rows no taller than ordinary ones.

  ```bash
  "Better Beeper.exe" --remote-debugging-port=9222   # or: npm start -- --remote-debugging-port=9222
  npm run check:live
  ```

### Why REST for the UI, and MCP alongside it

The REST API is cheaper and typed: it returns the exact schemas the UI needs, and the WebSocket
gives real-time push. MCP is designed for agents, and it already declares Beeper's whole
capability surface as tools that Beeper evolves independently. This app does not drive a model, but
it still connects so the tool catalogue stays visible and honest.

### IPC contract

Every main-process handler returns `{ ok: true, data }` or `{ ok: false, error }`. The `handle()`
wrapper in `ipc.js` normalises this automatically, so a handler can return a raw payload or an
explicit envelope. `src/renderer/js/api.js` unwraps it and funnels failures to a single toast
channel.

---

## Development

```bash
npm run dev      # same as start, with DevTools detached
```

Useful while the app is running (`--remote-debugging-port=9222`):

```bash
node tools/cdp.js "document.getElementById('thread-name').textContent"
node tools/cdp.js --shot=out.png "window.beeper.events.debug()"
node tools/cdp.js --page=oauth "document.body.innerText"
node tools/click.js '#message-list img.att-image'       # real click -> opens the viewer window
node tools/wheel.js '#message-list' -500                 # real wheel event, asserts the pane scrolled
node tools/wheel.js --page=viewer.html '#stage' -500    # same, but zooming the image instead
node tools/drag.js --page=viewer.html '#stage' -150 -90  # real press-move-release, asserts it panned
```

`cdp.js`, `wheel.js` and `drag.js` all take `--page=<url-substring>`, which matters now that the
image viewer is a second renderer target of its own: `viewer.html` for the viewer, `index.html`
(the default) for the app.

---

## Notes and limitations

- The Beeper WebSocket is documented as experimental. Its event stream covers subscribed chats
  only, and not every bridge emits every event type.
- Message search only sees history that Beeper has indexed for that bridge, so results vary by
  network.
- Beeper returns local media inconsistently: attachments as `file:///...` URLs and chat avatars
  as bare filesystem paths. Both are normalised in `localMediaUrl()`.
- This client is for your own account on your own machine. It talks to `localhost` only, apart
  from any AI endpoint you configure yourself.
