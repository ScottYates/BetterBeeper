/**
 * Red proof for check:scrollanchor.
 *
 * The bug: reading further up a conversation, the view kept jumping back to
 * the newest message - on every socket reconnect, and on every step through a
 * search hit the app had not loaded. Clicking a search result did the same
 * thing in a quieter way: it opened the chat at its newest message and asked
 * for a hit that had never been drawn. The rules that stop all of that are
 * small, and small rules rot quietly: a fallback that is reintroduced "just
 * for now", a cap that is lowered, a place that is re-read from the screen
 * instead of remembered, all look like nothing.
 *
 * Every mutation below breaks one of those rules in the source and asserts
 * that the named case in check:scrollanchor fails. A mutation that leaves the
 * suite green is reported as a hole, because it means that rule is not
 * actually load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay
 * green. The check measures the screen, so it has to survive the code
 * changing shape.
 *
 * The baseline is asserted. A mutation "caught" against a case that was
 * already red proves nothing, so the suite has to be green and every named
 * case has to be PASS in it, or the proof refuses to run.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/scroll-anchor-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');

const ROOT = path.join(__dirname, '..');
const ELECTRON = require('electron');

const FILES = {
  thread: path.join(ROOT, 'src', 'renderer', 'js', 'thread.js'),
  main: path.join(ROOT, 'src', 'renderer', 'js', 'main.js'),
  search: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  sidebar: path.join(ROOT, 'src', 'renderer', 'js', 'sidebar.js'),
  modals: path.join(ROOT, 'src', 'renderer', 'js', 'modals.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
 *
 * The repository is mostly LF with a few CRLF files, so a literal written with
 * \n would silently not match a CRLF file, every mutation would report SKIP,
 * and the suite would look green for the wrong reason.
 */
function applyEdit(original, from, to) {
  for (const pattern of [from, from.replace(/\n/g, '\r\n')]) {
    if (pattern !== from && !original.includes('\r\n')) continue;
    const count = original.split(pattern).length - 1;
    if (count === 1) return { ok: true, text: original.replace(pattern, to) };
    if (count > 1) return { ok: false, why: 'pattern appears ' + count + ' times' };
  }
  return { ok: false, why: 'pattern not found' };
}

const MUTATIONS = [
  {
    // The bug the user reported, in the place it actually lived.
    what: 'a reconnect opens the chat again instead of refreshing it in place',
    file: 'main',
    from: '    if (state.activeChatID) refreshActiveChat();',
    to: '    if (state.activeChatID) openChat(state.activeChatID);',
    expect: 'the reconnect handler refreshes the open chat in place rather than opening it',
  },
  {
    // The same mistake one layer down: a refresh that pins the view.
    what: 'refreshing the open chat opens it, which pins the view to the newest message',
    file: 'thread',
    from: '  onMessageUpserted();\n}\n\nexport function closeThread() {',
    to: '  onMessageUpserted();\n  await openChat(chatID);\n}\n\nexport function closeThread() {',
    expect: 'a reconnect leaves the reader where they were',
  },
  {
    what: 'a reconnect takes the caret',
    file: 'thread',
    from: '  onMessageUpserted();\n}\n\nexport function closeThread() {',
    to: '  onMessageUpserted();\n  focusComposer();\n}\n\nexport function closeThread() {',
    expect: 'a reconnect does not take the caret',
  },
  {
    // The hint is drawn by both render paths. Drawn by one, the content above
    // the reader changes height on every redraw that goes through the other.
    what: 'the redraw that follows a page load does not draw the scroll-up hint',
    file: 'thread',
    from: '  if (drawn.start > 0 || hasMore) {\n    rebuilt.push(el(\'div\', { class: \'search-loading\', text: \'Scroll up for earlier messages\' }));\n  }\n',
    to: '',
    expect: 'the scroll-up hint is still there after a page loads',
  },
  {
    // Without this the hint coming back shifts the conversation under the
    // reader by its own height.
    what: 'the redraw that follows a change does not put the reader back',
    file: 'thread',
    from: '  const anchor = stick ? null : currentViewportAnchor();\n  const rebuilt = [];',
    to: '  const anchor = null;\n  const rebuilt = [];',
    expect: 'a reconnect that brings earlier history back leaves the reader where they were',
  },
  {
    // Measured: 2.71px of drift over the sixty counted redraws of a deep
    // search, where the code that remembers the place measured 0.33px over the
    // same redraws.
    //
    // The witness is the case that parks a reader and then redraws the
    // conversation under them sixty times. That is the rule this mutation
    // breaks: the place is remembered, so the redraws put the reader back
    // where they were. Read from the screen each time, the browser's own
    // snapping walks them a fraction of a pixel at a time.
    what: 'the reader\'s place is read from the screen on every redraw instead of remembered',
    file: 'thread',
    from: 'function currentViewportAnchor() {\n  if (!viewportAnchor) viewportAnchor = captureViewportAnchor();\n  return viewportAnchor;\n}',
    to: 'function currentViewportAnchor() {\n  return captureViewportAnchor();\n}',
    expect: 'the reader\'s place is remembered across many redraws',
  },
  {
    // The full redraw replaces every row, so the reader's place has to be
    // remembered before it and put back after it. The witness is the case
    // that moves the drawn window under a parked reader: the window grows
    // upwards, everything it adds is above the reader, and only a redraw
    // that puts the reader back keeps them there.
    what: 'the full redraw does not put the reader back',
    file: 'thread',
    from: '  const anchor = stick ? null : currentViewportAnchor();\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();\n  clear(listEl);',
    to: '  const anchor = null;\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();\n  clear(listEl);',
    expect: 'a full redraw puts the reader back where they were',
  },
  {
    // The arithmetic only cancelled out for a reader at the very top, where
    // the row under the hint is the one the hint's height displaces.
    what: 'paging back restores the scroll position with the old arithmetic',
    file: 'thread',
    from: '  onMessageUpserted();\n}\n\n/**\n * Put the drawn window on a timestamp, reading only the rows around it.',
    to: '  const listEl = $(\'#message-list\');\n  const previousHeight = listEl.scrollHeight;\n  onMessageUpserted();\n  listEl.scrollTop = listEl.scrollHeight - previousHeight;\n}\n\n/**\n * Put the drawn window on a timestamp, reading only the rows around it.',
    expect: 'paging back keeps the message the reader was on in the same place',
  },
  {
    // The search reaches a hit that is further back than the drawn window by
    // reading the rows around the time the hit was sent. The time it reads
    // has to be the hit's own: a read around any other time finds nothing,
    // and the hit is never drawn.
    what: 'the search reads the rows around the wrong time',
    file: 'search',
    from: '    await deps.centreOn(hit.ts);',
    to: '    await deps.centreOn(hit.ts + 1000000);',
    expect: 'the search lands on the first hit even when it is far behind the window',
  },
  {
    what: 'the search does not look for the hit again after paging back',
    file: 'search',
    from: '    await deps.centreOn(hit.ts);\n    node = document.querySelector(`[data-message-id="${CSS.escape(hit.id)}"]`);',
    to: '    await deps.centreOn(hit.ts);',
    expect: 'the search lands on the first hit even when it is far behind the window',
  },
  {
    what: 'a hit that cannot be drawn is not said so',
    file: 'search',
    from: '    if (note()) note().textContent = \'This match is further back than this chat has loaded.\';',
    to: '    if (note()) note().textContent = \'\';',
    expect: 'a hit that cannot be reached says so rather than moving the reader',
  },
  {
    // A jump to a hit used to leave the thread believing it was still at the
    // bottom, so the next redraw pinned the reader there.
    what: 'a jump to a message does not tell the thread where the reader now is',
    file: 'thread',
    from: '      viewportAnchor = captureViewportAnchor();\n      appScrollTop = listEl.scrollTop;\n      settleUntil = 0;\n      atBottom = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;',
    to: '      viewportAnchor = captureViewportAnchor();\n      appScrollTop = listEl.scrollTop;',
    expect: 'a message arriving right after a jump to a hit keeps the reader on the hit',
  },
  {
    // scrollToBottom re-pins to the bottom on every frame while the list is
    // still growing, so a jump inside that window has to close it. The re-pin
    // only runs on a frame, and a window that is never shown draws frames
    // slowly, so this needs the case that pumps them by hand.
    what: 'a jump to a message leaves the re-pin running',
    file: 'thread',
    from: '      appScrollTop = listEl.scrollTop;\n      settleUntil = 0;\n      atBottom = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;',
    to: '      appScrollTop = listEl.scrollTop;\n      atBottom = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight < 120;',
    expect: 'a jump to a hit while the chat is still settling is not undone by the re-pin',
  },
  {
    // With the hint drawn by this path, a chat that is empty but has older
    // history has one node in it - so emptiness has to be read from the
    // messages, not from what was built.
    what: 'emptiness is decided from the nodes that were built',
    file: 'thread',
    from: '  if (!messages.length) {\n    listEl.append(el(\'div\', { class: \'empty-note\', text: \'No messages here yet.\' }));\n  }\n\n  // The list was just replaced',
    to: '  if (!rebuilt.length) {\n    listEl.append(el(\'div\', { class: \'empty-note\', text: \'No messages here yet.\' }));\n  }\n\n  // The list was just replaced',
    expect: 'a chat whose last drawn message is deleted still says it is empty',
  },
  {
    // A search result is nearly always further back than the page a chat
    // opens with, so the thread has to page back to it - and paging is what
    // draws the conversation around the hit, not just the hit.
    what: 'opening a chat from a search result does not move the window onto the hit',
    file: 'thread',
    from: '  let node = find();\n  if (!node && ts) {\n    await centreOn(ts);\n    // The reader may have moved to another chat while this read.\n    if (state.activeChatID !== chatID) return;\n    node = find();\n  }\n',
    to: '  let node = find();\n',
    expect: 'a search result deeper than the opening page opens the chat on that message, with the conversation around it',
  },
  {
    // Only Beeper knows a hit the store will not page to, so the message
    // itself has to be fetched before it can be drawn at all.
    what: 'a search result the store does not hold is not fetched',
    file: 'thread',
    from: '    const message = await call(\n      () => api.messages.get(chatID, id),\n      { context: \'message\', fallback: null },\n    );',
    to: '    const message = null;',
    expect: 'a search result the store does not hold is fetched and drawn',
  },
  {
    // The old behaviour was to scroll somewhere else, which read as "the
    // search took me to the bottom" rather than "this could not be reached".
    what: 'a search result that cannot be reached is not said so',
    file: 'thread',
    from: '    toast(\'That message is further back than this chat has loaded.\', \'info\', 4500);',
    to: '',
    expect: 'a search result that cannot be reached says so rather than moving the reader',
  },
  {
    // The timestamp is what the thread pages back to. Without it the hit is
    // either fetched on its own, with no conversation around it, or not drawn.
    what: 'the sidebar search result does not hand over the time its message was sent',
    file: 'sidebar',
    from: '      onClick: () => onSelectChat(message.chatID, {\n        focusMessageID: message.id,\n        focusMessageTs: message.ts ?? message.timestamp,\n      }),',
    to: '      onClick: () => onSelectChat(message.chatID, { focusMessageID: message.id }),',
    expect: 'a search result hands the thread the timestamp it pages back to',
  },
  {
    what: 'the message-search result does not hand over the time its message was sent',
    file: 'modals',
    from: '            bus.emit(\'chat:open\', message.chatID, {\n              focusMessageID: message.id,\n              focusMessageTs: message.ts ?? message.timestamp,\n            });',
    to: '            bus.emit(\'chat:open\', message.chatID, { focusMessageID: message.id });',
    expect: 'a search result hands the thread the timestamp it pages back to',
  },
  {
    what: 'main.js drops the time a search result was sent on the way to the thread',
    file: 'main',
    from: '      if (opts?.focusMessageID) {\n        openChat(chatID, {\n          focusMessageID: opts.focusMessageID,\n          focusMessageTs: opts.focusMessageTs,\n        });\n      } else {\n        openChat(chatID);\n      }',
    to: '      if (opts?.focusMessageID) openChat(chatID, { focusMessageID: opts.focusMessageID });\n      else openChat(chatID);',
    expect: 'a search result hands the thread the timestamp it pages back to',
  },
  {
    // A debounce outlives a chat switch, so without this the chat that was
    // just opened is paged behind the reader's back - and loses its own
    // scroll-up hint to a page load that was never theirs.
    what: 'a page load asked for in one chat happens in the chat just opened',
    file: 'thread',
    from: '  const maybeLoadOlder = debounce((chatID) => {\n    if (chatID !== state.activeChatID) return;\n',
    to: '  const maybeLoadOlder = debounce((chatID) => {\n',
    expect: 'a page load asked for in one chat does not happen in the chat just opened',
  },
  {
    // Not a bug. The same shift written in two statements, so this must stay
    // green: the check measures the screen, not the shape of the code.
    what: 'TOLERATED: the row is put back with the same shift in two statements',
    file: 'thread',
    from: '    listEl.scrollTop += (node.getBoundingClientRect().top - top) - anchor.offset;',
    to: '    const shift = (node.getBoundingClientRect().top - top) - anchor.offset;\n    listEl.scrollTop = listEl.scrollTop + shift;',
    expect: 'paging back keeps the message the reader was on in the same place',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync(ELECTRON, ['tools/run-check.js', 'tools/scroll-anchor-check.js'], {
      cwd: ROOT, encoding: 'utf8', timeout: 900000, windowsHide: true,
    });
    return { code: 0, out };
  } catch (err) {
    return {
      code: typeof err.status === 'number' ? err.status : 1,
      out: String(err.stdout || '') + String(err.stderr || ''),
    };
  }
}

/** The verdict for the one named check, ignoring every other line. */
function verdictFor(out, name) {
  for (const line of out.split(/\r?\n/)) {
    const clean = line.replace(/\x1b\[[0-9;]*m/g, '').trim();
    if (!clean.startsWith('PASS') && !clean.startsWith('FAIL')) continue;
    const rest = clean.slice(5).trim();
    const detail = rest.indexOf('  [');
    const printed = detail === -1 ? rest : rest.slice(0, detail);
    if (printed === name) return clean.startsWith('FAIL') ? 'FAIL' : 'PASS';
  }
  return null;
}

const before = {};
for (const [k, p] of Object.entries(FILES)) before[k] = hash(p);

const holes = [];

// ---------------------------------------------------------------------------
// The patterns
// ---------------------------------------------------------------------------
// Every mutation is tried against the real files before anything is run, so a
// pattern that no longer matches is found in a second rather than after the
// whole proof has been round the loop. `--dry-run` stops here.

const unmatched = [];
for (const m of MUTATIONS) {
  const edit = applyEdit(fs.readFileSync(FILES[m.file], 'utf8'), m.from, m.to);
  if (!edit.ok) unmatched.push(`${m.what} -- ${edit.why}`);
}
if (unmatched.length) {
  console.log('PATTERNS FAILED');
  for (const u of unmatched) console.log(`  - ${u}`);
  process.exit(1);
}
console.log(`${MUTATIONS.length} mutation patterns match the source exactly once`);
if (process.argv.includes('--dry-run')) process.exit(0);

// ---------------------------------------------------------------------------
// The baseline
// ---------------------------------------------------------------------------

const baseline = runCheck();
const counts = baseline.out.match(/(\d+)\/(\d+) checks passed/);
if (!counts) {
  console.log('BASELINE FAILED\n      the suite did not print a count');
  process.exit(1);
}
if (baseline.code !== 0 || counts[1] !== counts[2]) {
  console.log(`BASELINE FAILED\n      it printed ${counts[1]}/${counts[2]} checks passed`);
  process.exit(1);
}
console.log(`baseline  ${counts[1]}/${counts[2]} checks passed`);

for (const m of MUTATIONS) {
  const verdict = verdictFor(baseline.out, m.expect);
  if (verdict === 'PASS') continue;
  const state = verdict === null ? 'not in the baseline' : 'already ' + verdict;
  holes.push(`${m.what} -- "${m.expect}" is ${state}`);
  console.log(`HOLE  ${m.what}\n      "${m.expect}" is ${state}`);
}

if (holes.length) {
  console.log('\nThe baseline does not prove these mutations, so the proof cannot run.');
  process.exit(1);
}
console.log('');

let caught = 0;
let tolerated = 0;
const expected = MUTATIONS.filter((m) => !m.expectGreen).length;

for (const m of MUTATIONS) {
  const key = m.file;
  const target = FILES[key];
  const original = fs.readFileSync(target, 'utf8');
  let applied = false;
  try {
    const edit = applyEdit(original, m.from, m.to);
    if (!edit.ok) {
      holes.push(`${m.what} -- ${edit.why}`);
      console.log(`SKIP  ${m.what}\n      ${edit.why}`);
      continue;
    }
    fs.writeFileSync(target, edit.text, 'utf8');
    applied = true;

    const { out } = runCheck();
    const verdict = verdictFor(out, m.expect);
    if (verdict === null) {
      holes.push(`${m.what} -- "${m.expect}" never printed`);
      console.log(`HOLE  ${m.what}\n      the named check never printed`);
    } else if (m.expectGreen) {
      if (verdict === 'PASS') {
        tolerated++;
        console.log(`TOLERATED  ${m.what}\n      stayed green, as it should`);
      } else {
        holes.push(`${m.what} -- went red on a neutral rewrite, so it is pinned to the code`);
        console.log(`HOLE  ${m.what}\n      went red on a neutral rewrite`);
      }
    } else if (verdict === 'FAIL') {
      caught++;
      console.log(`RED   ${m.what}\n      "${m.expect}" failed as it should`);
    } else {
      holes.push(`${m.what} -- "${m.expect}" stayed green`);
      console.log(`HOLE  ${m.what}\n      "${m.expect}" stayed green`);
    }
  } finally {
    if (applied) fs.writeFileSync(target, original, 'utf8');
    const now = hash(target);
    if (now !== before[key]) {
      console.log(`\nRESTORE FAILED for ${path.basename(target)}`);
      process.exit(1);
    }
  }
}

console.log(`\n${caught}/${expected} mutations caught by the check they were written for`);
console.log(`${tolerated}/${MUTATIONS.length - expected} neutral rewrites tolerated (not re-pinned)`);
if (holes.length) {
  console.log('\nHoles:');
  for (const h of holes) console.log(`  - ${h}`);
  process.exit(1);
}
process.exit(0);
