Better Beeper 1.38.0

A Windows desktop chat client for Beeper, built on Beeper's own Desktop REST API,
its WebSocket event stream, and the built-in MCP server.

## Install

Download `Better Beeper-1.38.0-x64-setup.exe` and run it. It installs per-user, so no
administrator rights are needed, and it leaves Beeper Desktop itself alone: both can run
at the same time.

Beeper Desktop must be running and you must already be signed in to Beeper. Better Beeper
signs in through Beeper's own OAuth flow, so it never sees or stores your Beeper password.

This build is **not code-signed**, so Windows SmartScreen will warn you on first run
("Windows protected your PC"). Choose "More info" then "Run anyway".

## What changed

- fix(thread): the quote lookup stops scanning the conversation, and the docs match the code (`e91ff66`)
- fix(thread): the proofs observe the rules they claim (`03e5ecf`)
- fix(thread): what the sweep found (`b09d62f`)
- docs: Task 7 owns the reconnect hint, which may be a renderer defect (`3641d15`)
- docs: Task 7 takes the harness items Task 8's reviews found (`1def282`)
- test(thread): the harness cannot open a dialog or a browser (`c84e6d7`)
- test(thread): a hit the renderer does not hold is read from the real store and drawn (`b2a942f`)
- docs: Task 8 closes the gap between the store's read and the renderer's (`4ec5bdb`)
- docs: the store mutation's anchor and witness match the source (`9d8257e`)
- test(thread): the window rules are load-bearing, and the docs say what they prove (`6f3109d`)
- fix(thread): the signature covers the message a reply quotes (`dca4899`)
- docs: the signature also covers the message a reply quotes (`d5e17ec`)
- docs: the signature carries the scroll-up hint, and two bounds follow (`1732ef4`)
- test(composer-edit): the red proof follows the signature onto the drawn window (`8821969`)
- perf(thread): the signature covers the drawn window, not the conversation (`275e488`)
- test(thread): a hit the renderer does not hold is read from the store and drawn (`525aac7`)
- docs: prove the bounded read brings a hit into the renderer (`f3034a8`)
- feat(search): a hit re-centres the drawn window instead of paging back to it (`1c4fee2`)
- docs: the chat Task 4's cases start from (`6dbcf34`)
- docs: what the task reviews parked in the check file, and in the sweep (`ea58084`)
- fix(thread): bound the window case by the rows it may draw, not the two halves (`458bd78`)
- docs: the drawn-row bound after the window has moved (`9978e6c`)
- feat(history): read the rows around a timestamp instead of walking back to it (`7b5a67c`)
- fix(thread): keep the window on its own messages, and point the reconnect case at the top (`77241e5`)
- docs: prove what Task 2 added, and re-point the case the window invalidated (`73400c0`)
- feat(thread): draw a window of rows, and move it as the reader scrolls (`84427cb`)
- fix(thread): a case that makes the already-matches rule load-bearing (`d89c02e`)
- docs: the window check can fail for the rule it names (`162c9b8`)
- feat(thread): the rule for which rows of a conversation are drawn (`5c89171`)
- docs: the plan covers both draw paths, and the results window stops waiting (`c426537`)
- docs: design and plan for drawing a window over a large conversation (`c2558f7`)

Full notes and known limitations: <https://github.com/ScottYates/BetterBeeper>.
