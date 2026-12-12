# Rust port stage 2: checklist for Windows

Stage 2 is the main window: sign-in, the chat list, a read-only thread, and
live updates. It was developed on Linux and built for Windows by CI. This
list is what has to be seen on a real Windows machine with Beeper Desktop
running and the Electron app installed.

Get the build from the "Rust release" workflow run (the zip is attached to
the run) or from the pre-release once one is published. Unzip it and run
`Better Beeper Rust.exe`.

To see the window without Beeper Desktop, on any machine with Rust:
`cargo run -p better-beeper-app --example demo`.

## Side by side

1. Start the app while the Electron app is installed. Expect: both run. The
   Rust app's data is in `%APPDATA%\Better Beeper Rust`.
2. Compare `%APPDATA%\Better Beeper` before and after a session. Expect: no
   new or changed files.
3. First launch with an Electron folder present. Expect: the theme and the
   sidebar width match the Electron app, and a chat opened in the Electron
   app before shows its stored messages at once.

## Connect

4. Start with Beeper Desktop running and no sign-in. Expect: the connect
   screen, with a green dot and "Beeper <version> detected".
5. Press "Connect to Beeper". Expect: the browser opens Beeper's approval
   page. After approving, the chat list appears.
6. Quit, start again. Expect: the chat list, with no connect screen.
7. Quit Beeper Desktop, start the app. Expect: the app says it cannot reach
   Beeper Desktop. The window does not hang.
8. "Use a token instead", then a wrong token. Expect: "Beeper rejected that
   token." With a real token: the chat list.

## Chat list

9. Compare the Inbox with the Electron app. Expect: the same order, titles,
   previews, times, unread counts, and pin, mute and draft marks.
10. The Unread and Archive chips. Expect: the same chats as the Electron
    app's Unread and Archive views.
11. Scroll the whole list quickly. Expect: no stutter, and pictures appear
    for chats that have them.
12. Drag the bar between the list and the thread. Expect: the list resizes
    between 200 and 620 pixels. The width is kept after a restart.

## Thread

13. Open a chat. Expect: the same messages as the Electron app, newest at
    the bottom, and the chat's unread count clears.
14. Scroll up. Expect: older messages load above with no jump.
15. Find messages with bold, italic, a link, a quote, a list and code.
    Expect: they are drawn as in the Electron app. The link opens the
    browser.
16. A very long message and a long word with no spaces. Expect: they wrap
    inside the bubble.
17. A message with an attachment. Expect: a row with the file name and
    size. Pictures and video are not shown yet.
18. Press Escape, or the X in the header. Expect: the thread closes to
    "Select a chat".

## Live updates

19. Send a message to the open chat from a phone. Expect: it appears at
    the bottom, and the chat moves to the top of the list.
20. Send a message to another chat. Expect: that chat's unread count rises
    and its preview changes.
21. With the app behind another window, send a message to the open chat,
    then bring the app forward. Expect: the chat is marked read only when
    the app comes forward.
22. Quit Beeper Desktop. Expect: the status at the bottom of the list
    leaves "live". Start Beeper again. Expect: it returns to "live" and the
    open chat catches up.

## Footprint

23. With five chats opened in turn, read the memory of
    `Better Beeper Rust.exe` and of the Electron app (all its processes)
    in Task Manager. Write both numbers down.
24. Time from double-click to the chat list for both apps.

## Not in this stage

Sending, editing, reactions, replies and attachments (stage 3). Search and
filters (stage 4). Pictures, GIFs, video and downloads (stage 5). Settings,
people, new chat, the jobs panel, menus and tooltips (stage 6).
Notifications, the taskbar badge, spellcheck and window position (stage 7).
The installer and updates (stage 8).
