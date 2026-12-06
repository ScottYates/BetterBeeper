/**
 * Red proof for check:threadwindow.
 *
 * A check that has never been seen to fail is not evidence of anything. This
 * reintroduces each rule of the drawn window one at a time and asserts that
 * the NAMED check fails. A mutation that leaves the suite green is reported
 * as a hole, because it means that rule is not load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay green.
 *
 * The suite is started through npm, so the Electron it runs is the one the
 * repository runs, with its window never shown.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/thread-window-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('child_process');

const ROOT = path.join(__dirname, '..');
const FILES = {
  window: path.join(ROOT, 'src', 'renderer', 'js', 'thread-window.js'),
  thread: path.join(ROOT, 'src', 'renderer', 'js', 'thread.js'),
  search: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  store: path.join(ROOT, 'src', 'main', 'message-store.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const hashOf = (text) => crypto.createHash('sha256').update(text).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
 *
 * `from` and `to` may be arrays, for a mutation that needs more than one
 * piece changed.
 *
 * The source files under src/ are CRLF, so a literal written with \n would
 * silently not match one of them, every mutation would report SKIP, and the
 * suite would look green for the wrong reason.
 */
function replaceOnce(original, from, to) {
  for (const pattern of [from, from.replace(/\n/g, '\r\n')]) {
    if (pattern !== from && !original.includes('\r\n')) continue;
    const count = original.split(pattern).length - 1;
    if (count === 1) return { ok: true, text: original.replace(pattern, to) };
    if (count > 1) return { ok: false, why: 'pattern appears ' + count + ' times' };
  }
  return { ok: false, why: 'pattern not found' };
}

function applyEdit(original, from, to) {
  const froms = Array.isArray(from) ? from : [from];
  const tos = Array.isArray(to) ? to : [to];
  if (froms.length !== tos.length) return { ok: false, why: 'mismatched edit counts' };
  let text = original;
  for (let i = 0; i < froms.length; i++) {
    const result = replaceOnce(text, froms[i], tos[i]);
    if (!result.ok) return { ok: false, why: result.why };
    text = result.text;
  }
  return { ok: true, text };
}

const MUTATIONS = [
  {
    what: 'the window keeps no rows above the reader',
    file: 'window',
    from: '    start: Math.max(0, top - above),',
    to: '    start: top,',
    expect: 'the window keeps rows above the reader',
  },
  {
    what: 'a window that already matches still moves',
    file: 'window',
    from: '  if (current.start === wanted.start && current.end === wanted.end) return false;\n',
    to: '',
    expect: 'a window that already matches does not move at the top edge',
  },
  {
    what: 'the thread draws the whole conversation',
    file: 'thread',
    from: '  return { all, messages: all.slice(drawn.start, drawn.end) };',
    to: '  return { all, messages: all };',
    expect: 'a ten-thousand-message conversation draws at most the window',
  },
  {
    what: 'the reader is not anchored when rows are dropped',
    file: 'thread',
    // The anchor line is written in onMessageUpserted() as well, so the
    // anchor carries the line that follows it in renderAll() only.
    from: '  const anchor = stick ? null : currentViewportAnchor();\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();',
    to: '  const anchor = null;\n  // The window is worked out before the list is emptied, because it is\n  // worked out from the rows the reader can see.\n  const { all, messages } = drawnWindow();',
    expect: 'rows dropped above the reader leave them where they were',
  },
  {
    what: 'a message arriving in front of the window moves it off its messages',
    file: 'thread',
    // The id lookup that keeps the window's top edge on the message it was on.
    from: '      const at = all.findIndex((m) => m.id === drawnFrom);\n      if (at >= 0) drawn.start = at;\n',
    to: '',
    expect: 'the window still starts on the message it started at',
  },
  {
    what: 'a message outside the drawn window cannot be drawn on',
    file: 'thread',
    from: '  drawn = windowRange(all.length, at, at);',
    to: '  return false;',
    expect: 'a message outside the drawn window can be drawn on',
  },
  {
    what: 'a timestamp the conversation does not hold falls back to the newest message',
    file: 'thread',
    from: '  if (at < 0) return false;',
    to: '  if (at < 0) at = all.length - 1;',
    expect: 'CONTROL: a timestamp after every message is not drawn on',
  },
  {
    what: 'the store is never paged at the top of the drawn window',
    file: 'thread',
    from: '    if (drawn.start === 0 && messageList.scrollTop < 200 && hasMore && !loadingOlder) loadOlder();',
    to: '    if (false) loadOlder();',
    expect: 'reaching the top of the drawn window pages the store',
  },
  {
    what: 'the signature covers the whole conversation',
    file: 'thread',
    from: '  const signature = threadSignature(messages);',
    to: '  const signature = threadSignature(all);',
    expect: 'a change outside the drawn window does not redraw',
  },
  {
    what: 'the signature does not cover the message a reply quotes',
    file: 'thread',
    // The one entry in the per-message parts array that signs the quoted
    // message, as Task 5 wrote it.
    from: '      quotedSignature(m, lookups),\n',
    to: '',
    expect: 'a quoted message edited outside the window redraws the quote',
  },
  {
    what: 'the results window waits for the thread to be moved',
    file: 'search',
    from: '  showResults();\n  if (hits.length) await goTo(0);',
    to: '  if (hits.length) await goTo(0);\n  showResults();',
    expect: 'the results window is asked for before the thread is moved',
  },
  {
    what: 'a hit further back is never centred on',
    file: 'search',
    from: '    await deps.centreOn(hit.ts);\n',
    to: '',
    expect: 'a hit further back than the drawn window is reached',
  },
  {
    what: 'the read around a timestamp returns nothing',
    file: 'store',
    // The witness is the store's own case, not the renderer-facing one.
    //
    // "a hit the renderer does not hold is read from the store and drawn" is a
    // harness case, and the harness stubs window.beeper.history.around, so it
    // never reaches this file: with the read emptied it stayed green, and the
    // proof reported a hole. "the read around a timestamp returns the rows
    // either side of it" calls the real store, and it goes red when the read
    // returns nothing, which is the rule this mutation breaks.
    from: '          ...older.slice(0, before).reverse().map((row) => safeParse(row.payload)),\n'
      + '          ...newer.slice(0, after).map((row) => safeParse(row.payload)),',
    to: '          ...[],\n          ...[],',
    expect: 'the read around a timestamp returns the rows either side of it',
  },
  {
    // Not a bug. The same comparison, bracketed.
    what: 'TOLERATED: the top edge is compared with brackets',
    file: 'window',
    from: '  const nearTop = Number(first) - current.start < margin;',
    to: '  const nearTop = (Number(first) - current.start) < margin;',
    expect: 'the window moves when the reader nears its top edge',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync('npm.cmd', ['run', 'check:threadwindow', '--silent'], { windowsHide: true,
      cwd: ROOT, encoding: 'utf8', timeout: 300000, shell: true,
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

// The files as they were, and their hashes. The hashes are how a restore is
// checked; the text is how a proof that was killed puts them back.
const originals = {};
for (const [k, p] of Object.entries(FILES)) originals[k] = fs.readFileSync(p, 'utf8');
const before = {};
for (const [k, text] of Object.entries(originals)) before[k] = hashOf(text);

// ---------------------------------------------------------------------------
// A killed proof still puts the files back
// ---------------------------------------------------------------------------
//
// The restore in the loop is in a finally, and a finally does not run when the
// process is killed. This branch already paid for that: a proof left running
// by a timed-out suite kept rewriting a source file for about 25 minutes. So
// the files are held as they were, and a SIGINT or a SIGTERM puts them back
// before the process goes.
//
// A signal that arrives while a check is running is handled as soon as that
// check returns: the run of a check is synchronous, so the event loop that
// runs this handler is busy until it is done.

function putFilesBack() {
  for (const [k, p] of Object.entries(FILES)) {
    try {
      fs.writeFileSync(p, originals[k], 'utf8');
    } catch {
      /* the file is gone or locked; there is nothing to put back */
    }
  }
}

let puttingBack = false;
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    if (puttingBack) return;
    puttingBack = true;
    console.log(`\n${signal} - the files are put back before the proof goes`);
    putFilesBack();
    process.exit(1);
  });
}

const holes = [];

// ---------------------------------------------------------------------------
// The patterns
// ---------------------------------------------------------------------------
//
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
//
// A mutation "caught" against a case that was already red proves nothing, so
// the suite has to be green and every named case has to be PASS in it.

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
  const target = FILES[m.file];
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
    if (now !== before[m.file]) {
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
