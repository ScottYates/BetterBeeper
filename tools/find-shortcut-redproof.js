/**
 * Red proof for check:findshortcut.
 *
 * A check that has never been seen to fail is not evidence of anything. This
 * reintroduces each rule of the shortcut one at a time and asserts that the
 * NAMED check fails. A mutation that leaves the suite green is reported as a
 * hole, because it means that rule is not load-bearing.
 *
 * The last one is the other direction: a neutral rewrite that must stay green.
 *
 * The suite is started through npm, so the Electron it runs is the one the
 * repository runs, with its window never shown.
 *
 * Every file is restored in a finally, verified by content hash.
 *
 * Run with: node tools/find-shortcut-redproof.js
 */
const path = require('node:path');
const fs = require('node:fs');
const crypto = require('node:crypto');
const { execFileSync } = require('child_process');

const ROOT = path.join(__dirname, '..');
const FILES = {
  find: path.join(ROOT, 'src', 'renderer', 'js', 'find-shortcut.js'),
  search: path.join(ROOT, 'src', 'renderer', 'js', 'thread-search.js'),
  sidebar: path.join(ROOT, 'src', 'renderer', 'js', 'sidebar.js'),
  main: path.join(ROOT, 'src', 'main', 'main.js'),
  renderer: path.join(ROOT, 'src', 'renderer', 'js', 'main.js'),
};

const hash = (p) => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const hashOf = (text) => crypto.createHash('sha256').update(text).digest('hex');

/**
 * Replace `from` with `to`, requiring it to appear exactly once.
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
  const result = replaceOnce(original, from, to);
  return result;
}

const MUTATIONS = [
  {
    what: 'the shortcut always searches the list',
    file: 'find',
    from: "  return activeChatID ? 'conversation' : 'list';",
    to: "  return 'list';",
    expect: 'a conversation open: the shortcut means the conversation search',
  },
  {
    what: 'the shortcut always searches the conversation',
    file: 'find',
    from: "  return activeChatID ? 'conversation' : 'list';",
    to: "  return 'conversation';",
    expect: 'no conversation open: the shortcut means the list search',
  },
  {
    what: 'an empty conversation id counts as a conversation',
    file: 'find',
    from: "  return activeChatID ? 'conversation' : 'list';",
    to: "  return activeChatID === null ? 'list' : 'conversation';",
    expect: 'the rule is a pure function of the conversation that is open',
  },
  {
    what: 'the conversation box is not selected',
    file: 'find',
    from: "    document.getElementById('thread-search-input')?.select();\n",
    to: '',
    expect: 'the conversation box has its text selected',
  },
  {
    what: 'the conversation row is never opened',
    file: 'search',
    from: '  box.hidden = false;',
    to: '  box.hidden = true;',
    expect: 'a conversation open: the shortcut means the conversation search',
  },
  {
    what: 'the list box is not selected',
    file: 'sidebar',
    from: '  input.select();',
    to: '',
    expect: 'the list box has its text selected',
  },
  {
    what: 'the Ctrl-F menu item goes back to the list search',
    file: 'main',
    from: "          click: send('menu:find'),",
    to: "          click: send('menu:focusSearch'),",
    expect: 'the Ctrl-F menu item sends the find channel',
  },
  {
    what: 'the menu label is renamed',
    file: 'main',
    from: "          label: 'Search',\n          accelerator: 'CmdOrCtrl+F',",
    to: "          label: 'Find',\n          accelerator: 'CmdOrCtrl+F',",
    expect: 'the menu label is still Search',
  },
  {
    what: 'the renderer ignores the menu channel',
    file: 'renderer',
    from: '  window.beeper.on.menuFind(() => runFind());\n',
    to: '',
    expect: 'the renderer answers that channel with the rule',
  },
  {
    what: 'the renderer ignores Ctrl-F',
    file: 'renderer',
    from: "    if ((event.metaKey || event.ctrlKey) && event.key === 'f') {\n      event.preventDefault();\n      runFind();\n      return;\n    }\n\n",
    to: '',
    expect: 'the renderer answers Ctrl-F itself',
  },
  {
    what: 'the list search row is left collapsed',
    file: 'sidebar',
    from: "  $('#search-row')?.classList.add('is-open');\n",
    to: '',
    expect: 'the list search row is on screen, not collapsed',
  },
  {
    what: 'escape in the list box only clears the text',
    file: 'sidebar',
    from: "      event.preventDefault();\n      cancelSearch();\n      return;\n",
    to: "      input.value = '';\n      state.searchQuery = '';\n      runSearch();\n",
    expect: 'escape in the list box cancels the search',
  },
  {
    what: 'the global Escape handler leaves the list search running',
    file: 'renderer',
    from: "      if (hasSearch()) {\n        event.preventDefault();\n        cancelSearch();\n        return;\n      }\n",
    to: '',
    expect: 'the global Escape handler cancels a running list search',
  },
  {
    what: 'the global Escape handler leaves the conversation search open',
    file: 'renderer',
    from: "      if (isThreadSearchOpen()) {\n        event.preventDefault();\n        closeThreadSearch();\n        return;\n      }\n",
    to: '',
    expect: 'the global Escape handler cancels an open conversation search',
  },
  {
    // Not a bug. The same call, with the id passed explicitly.
    what: 'TOLERATED: the open conversation is passed to the rule',
    file: 'find',
    from: '  const target = findTarget();',
    to: '  const target = findTarget(state.activeChatID);',
    expect: 'a conversation open: the shortcut means the conversation search',
    expectGreen: true,
  },
];

function runCheck() {
  try {
    const out = execFileSync('npm.cmd', ['run', 'check:findshortcut', '--silent'], { windowsHide: true,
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
// process is killed. So the files are held as they were, and a SIGINT or a
// SIGTERM puts them back before the process goes.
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
