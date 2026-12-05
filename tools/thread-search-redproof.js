/**
 * Red proof for check:threadsearch.
 *
 * A check that has never been seen to fail is not evidence of anything. This
 * reintroduces each part of the feature one at a time and asserts that the
 * NAMED check fails. A mutation that leaves the suite green is reported as a
 * hole, because it means that rule is not load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay green.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/thread-search-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('child_process');

const ROOT = path.join(__dirname, '..');
const FILES = {
  module: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  highlight: path.join(ROOT, 'src', 'renderer', 'js', 'search-highlight.js'),
  nav: path.join(ROOT, 'src', 'renderer', 'js', 'search-nav.js'),
  thread: path.join(ROOT, 'src', 'renderer', 'js', 'thread.js'),
  main: path.join(ROOT, 'src', 'renderer', 'js', 'main.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const hashOf = (text) => crypto.createHash('sha256').update(text).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
 *
 * `from` and `to` may be arrays, for a mutation that needs more than one
 * piece changed.
 *
 * The repository is mostly LF with a few CRLF files, so a literal written with
 * \n would silently not match a CRLF file, every mutation would report SKIP, and
 * the suite would look green for the wrong reason.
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
    what: 'the matching rule accepts anything',
    file: 'highlight',
    from: '  return terms.every((term) => haystack.includes(term));',
    to: '  return true;',
    expect: 'a word that is not there does not match',
  },
  {
    what: 'a message both sides know about is drawn twice',
    file: 'module',
    from: '    if (!normalised.id || seen.has(normalised.id)) continue;',
    to: '    if (!normalised.id) continue;',
    expect: 'a message both sides know about appears once',
  },
  {
    what: 'the hits are ordered newest first',
    file: 'module',
    from: '  out.sort((a, b) => a.ts - b.ts || a.id.localeCompare(b.id));',
    to: '  out.sort((a, b) => b.ts - a.ts || a.id.localeCompare(b.id));',
    expect: 'hits are ordered oldest first, so stepping forward walks down the thread',
  },
  {
    what: 'the remote copy wins over the local one',
    file: 'module',
    // The whole two-line block in one edit. Swapping the lines one at a time
    // would duplicate one of them rather than trade places, because the
    // second replacement would then find its pattern twice.
    from: "    ...(localHits || []).map((hit) => [hit, 'local']),\n"
      + "    ...(remoteHits || []).map((hit) => [hit, 'remote']),",
    to: "    ...(remoteHits || []).map((hit) => [hit, 'remote']),\n"
      + "    ...(localHits || []).map((hit) => [hit, 'local']),",
    expect: 'the local copy wins, so a known message is not fetched again',
  },
  {
    what: 'stepping past the last hit stops instead of wrapping',
    file: 'nav',
    from: '  if (next >= total) return 0;',
    to: '  if (next >= total) return total - 1;',
    expect: 'stepping past the end wraps to the first',
  },
  {
    what: 'only the first match in a message is marked',
    file: 'highlight',
    from: '    count += 1;\n    cursor = index + matched.length;',
    to: '    count += 1;\n    break;',
    expect: 'every match is marked, not only the first',
  },
  {
    what: 'clearing the search removes marks it did not make',
    file: 'highlight',
    // The line is in two places, so the loop under it is part of the anchor.
    from: '  const marks = [...root.querySelectorAll(`mark.${HIT_CLASS}`)];\n'
      + '  for (const mark of marks) {',
    to: "  const marks = [...root.querySelectorAll('mark')];\n"
      + '  for (const mark of marks) {',
    expect: 'CONTROL: a mark that was not ours is left alone',
  },
  {
    what: 'a message arriving during a search wipes the marks',
    file: 'thread',
    from: '  // The list was just replaced, so the search marks have to be put back.\n'
      + '  // This rebuild is separate from renderAll, and a message arriving during a\n'
      + '  // search comes through here: without this, the first new message wiped\n'
      + '  // every mark on screen.\n'
      + '  applyThreadSearchHighlights();\n',
    to: '',
    expect: 'a message arriving during a search does not wipe the marks',
  },
  {
    what: 're-opening the conversation wipes the marks',
    file: 'thread',
    from: '    // The thread rebuilds itself, so the search marks have to be put back.\n'
      + '    applyThreadSearchHighlights();\n',
    to: '',
    expect: 're-opening the same conversation keeps the marks',
  },
  {
    what: 'the marks are left behind when the conversation changes',
    file: 'thread',
    from: '    // The marks belong to the conversation that was open, so they go with it.\n'
      + '    closeThreadSearch();\n',
    to: '',
    expect: 'CONTROL: opening another conversation clears the marks',
  },
  {
    what: 'Escape in the search closes the conversation as well as the row',
    file: 'main',
    from: "      if (event.target?.id === 'thread-search-input') return;\n",
    to: '',
    expect: 'the global Escape handler leaves the conversation search alone',
  },
  {
    what: 'a reveal for an id the search does not hold moves the search',
    file: 'module',
    from: '  const index = hits.findIndex((hit) => hit.id === String(id ?? \'\'));\n'
      + '  if (index < 0) return false;\n'
      + '  currentIndex = index;',
    to: '  const index = hits.findIndex((hit) => hit.id === String(id ?? \'\'));\n'
      + '  currentIndex = index;',
    expect: 'CONTROL: an id the search does not hold is ignored',
  },
  {
    what: 'a reveal that cannot be drawn is not reported',
    file: 'module',
    from: '    markCurrent(index);\n    reportState(hit.id);\n    return false;',
    to: '    markCurrent(index);\n    return false;',
    expect: 'a hit that cannot be shown is said so, and nobody is moved',
  },
  {
    what: 'the hits are never handed to the results window',
    file: 'module',
    from: "  call(() => api.search.resultsShow(payload), { context: 'search results', fallback: null, silent: true });",
    to: '',
    expect: 'the search hands its hits to the results window',
  },
  {
    what: 'the reader\'s own hits are not marked as theirs',
    file: 'module',
    from: '  return Boolean(selfID && hit.senderID && hit.senderID === selfID);',
    to: '  return false;',
    expect: 'a hit the reader wrote is marked as theirs',
  },
  {
    what: 'closing the search leaves the results window open',
    file: 'module',
    from: '  closeResults();\n  deps.focusComposer();',
    to: '  deps.focusComposer();',
    expect: 'closing the search closes the results window',
  },
  {
    what: 'stepping does not tell the results window where the search is',
    file: 'module',
    from: '  deps.scrollToMessage(hit.id);\n  markCurrent(index);\n  reportState(null);',
    to: '  deps.scrollToMessage(hit.id);\n  markCurrent(index);',
    expect: 'stepping tells the results window where the search is',
  },
  {
    what: 'clearing the query leaves the results window open',
    file: 'module',
    from: '    closeResults();\n    return;',
    to: '    return;',
    expect: 'clearing the query closes the results window',
  },
  {
    // Not a bug. The same value, read without optional chaining.
    what: 'TOLERATED: the current hit id is read without optional chaining',
    file: 'module',
    from: '  return hits[currentIndex]?.id ?? null;',
    to: '  const hit = hits[currentIndex];\n  return hit ? hit.id : null;',
    expect: 'stepping tells the results window where the search is',
    expectGreen: true,
  },
  {
    // Not a bug. The same rule, written the other way round.
    what: 'TOLERATED: the match is compared against true',
    file: 'highlight',
    from: '  return terms.every((term) => haystack.includes(term));',
    to: '  return terms.every((term) => haystack.includes(term) === true);',
    expect: 'a fragment of a word matches',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync('npm.cmd', ['run', 'check:threadsearch', '--silent'], { windowsHide: true,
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
