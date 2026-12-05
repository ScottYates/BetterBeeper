Better Beeper 1.37.0

A Windows desktop chat client for Beeper, built on Beeper's own Desktop REST API,
its WebSocket event stream, and the built-in MCP server.

## Install

Download `Better Beeper-1.37.0-x64-setup.exe` and run it. It installs per-user, so no
administrator rights are needed, and it leaves Beeper Desktop itself alone: both can run
at the same time.

Beeper Desktop must be running and you must already be signed in to Beeper. Better Beeper
signs in through Beeper's own OAuth flow, so it never sees or stores your Beeper password.

This build is **not code-signed**, so Windows SmartScreen will warn you on first run
("Windows protected your PC"). Choose "More info" then "Run anyway".

## What changed

- fix(search): pin the message shape, and correct what the docs claim (`baa0551`)
- docs(search): the results window, what proves it, and the refinements (`76e4555`)
- test(search): both red proofs, and the thread one now asserts its baseline (`ceb8edd`)
- test(search): the results window is told when the search ends (`beef8a4`)
- feat(search): a click in the results window reveals that hit (`561dee6`)
- feat(search): the main process owns the results window (`ab62e5f`)
- feat(search): the results window has a page and a bridge of its own (`d76bf78`)
- refactor(search): the highlighter moves to a module the list window can import (`9bdaf88`)
- docs: design for search results in their own window (`f33962e`)

Full notes and known limitations: <https://github.com/ScottYates/BetterBeeper>.
