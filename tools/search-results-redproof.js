
/**
 * Red proof for check:searchresults.
 *
 * The results window is a second window that opens by itself while a query is
 * being typed, and a list that must never disagree with the counter in the
 * thread. Both of those are small rules that rot quietly: a `show()` where a
 * `showInactive()` was, a row built from markup, a current row that is never
 * moved, a relay that stops relaying.
 *
 * Every mutation below breaks one of those rules in the source and asserts
 * that the named case in check:searchresults fails. A mutation that leaves the
 * suite green is reported as a hole, because it means that rule is not
 * load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay green.
 *
 * The baseline is asserted. A mutation "caught" against a case that was
 * already red proves nothing, so the suite has to be green and every named
 * case has to be PASS in it, or the proof refuses to run.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/search-results-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');

const ROOT = path.join(__dirname, '..');
const FILES = {
  page: path.join(ROOT, 'src', 'renderer', 'js', 'search-results.js'),
  preload: path.join(ROOT, 'src', 'preload', 'search-results.js'),
  main: path.join(ROOT, 'src', 'main', 'main.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const hashOf = (text) => crypto.createHash('sha256').update(text).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
 *
 * The repository is mostly CRLF, so a literal written with \n would silently
 * not match, every mutation would report SKIP, and the suite would look green
 * for the wrong reason.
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
    what: 'a new search adds its rows to the old ones',
    file: 'page',
    from: '  clear(listEl);\n  const hits = Array.isArray(payload.hits) ? payload.hits : [];',
    to: '  const hits = Array.isArray(payload.hits) ? payload.hits : [];',
    expect: 'a new search replaces the rows',
  },
  {
    what: 'a row is built from the message as markup',
    file: 'page',
    from: "  const text = el('div', { class: 'result-text', text: hit.text ?? '' });",
    to: "  const text = el('div', { class: 'result-text', html: hit.text ?? '' });",
    expect: 'CONTROL: message markup is drawn as text, not as elements',
  },
  {
    what: 'the current row is never marked',
    file: 'page',
    from: "    row.classList.toggle('is-current', row.dataset.hitId === wanted);",
    to: "    row.classList.remove('is-current');",
    expect: 'the row the conversation is showing is marked',
  },
  {
    what: 'a reveal that failed is not said so',
    file: 'page',
    from: "  noteEl.textContent = state.failedID ? FAILED_NOTE : '';",
    to: "  noteEl.textContent = '';",
    expect: 'a reveal that failed is said so',
  },
  {
    what: 'a state push for another conversation is applied',
    file: 'page',
    from: '  if (!payload || !state || state.chatID !== payload.chatID) return;\n',
    to: '',
    expect: 'CONTROL: a state push for another conversation is ignored',
  },
  {
    // The plan renames the exposure outright. That leaves the page with no
    // bridge at all, and the suite then dies on its own unguarded click
    // before it has printed a single case, so the named case never appears.
    // Giving the dialog the app's name as well keeps the page working and
    // still breaks the rule: the dialog must not reach the app bridge.
    what: 'the dialog is given the app bridge',
    file: 'preload',
    from: "contextBridge.exposeInMainWorld('searchResults', {",
    to: "contextBridge.exposeInMainWorld('beeper', { chats: () => [] });\n"
      + "contextBridge.exposeInMainWorld('searchResults', {",
    expect: 'the dialog cannot reach the app bridge',
  },
  {
    what: 'the results window takes the focus when it opens',
    file: 'main',
    from: '    if (!win.isDestroyed()) win.showInactive();',
    to: '    if (!win.isDestroyed()) win.show();',
    expect: 'it never takes the focus when it opens',
  },
  {
    what: 'the results window remembers the main window\'s bounds',
    file: 'main',
    from: '  const saved = services?.settings?.read().searchResultsBounds;',
    to: '  const saved = services?.settings?.read().windowBounds;',
    expect: 'the bounds are remembered under a key of their own',
  },
  {
    what: 'the relay to the main window is dropped',
    file: 'main',
    from: "    mainWindow.webContents.send('search:results:reveal', {",
    to: "    mainWindow.webContents.send('search:results:reveal:dropped', {",
    expect: 'the relay reaches the main window',
  },
  {
    // That line is in two places: the bridge's own close() and the main
    // window's closed handler. A pattern has to match exactly once, so the
    // line under it is part of the anchor, and it is the closed handler the
    // named case is about.
    what: 'the dialog is left open when the main window closes',
    file: 'main',
    from: '    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();\n'
      + '    resultsWindow = null;\n',
    to: '    resultsWindow = null;\n',
    expect: 'the dialog goes when the main window closes',
  },
  {
    // The shape of the message between the two processes is a contract: the
    // dialog matches on its kind and reads the two ids out of it. The page in
    // the check is driven by hand-made fixtures, so nothing else in the suite
    // would notice a rename here.
    what: 'the state push says something the dialog does not recognise',
    file: 'main',
    from: "      kind: 'state',",
    to: "      kind: 'st8te',",
    expect: 'the state push says what kind of push it is',
  },
  {
    what: 'the state push does not say which hit is current',
    file: 'main',
    from: '      currentID: payload.currentID ?? null,',
    to: '      currentID: null,',
    expect: 'the state push carries the current hit',
  },
  {
    what: 'the state push does not say which reveal failed',
    file: 'main',
    from: '      failedID: payload.failedID ?? null,',
    to: '      failedID: null,',
    expect: 'the state push carries the failed hit',
  },
  {
    what: 'a search with no hits opens a window of its own',
    file: 'main',
    from: '    if (!(resultsPayload.hits || []).length) return false;',
    to: '    if (!resultsPayload) return false;',
    expect: 'a search with no hits opens no window',
  },
  {
    // Not a bug. The same string, built with a template literal. The space
    // after the count has to go: the original runs the count straight into
    // the word, and the word carries a leading space of its own, so a space
    // in the literal would make it two.
    what: 'TOLERATED: the summary is built with a template literal',
    file: 'page',
    from: "  return count + (count === 1 ? ' match' : ' matches') + ' for \"' + p.query + '\"';",
    to: "  return `${count}${count === 1 ? ' match' : ' matches'} for \"${p.query}\"`;",
    expect: 'the summary counts the hits and names the query',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync('npm.cmd', ['run', 'check:searchresults', '--silent'], {
      cwd: ROOT, encoding: 'utf8', timeout: 300000, shell: true, windowsHide: true,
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
