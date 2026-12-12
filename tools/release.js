/**
 * Cut a release: bump the version, build, install, tag, publish, verify.
 *
 * The magnitude comes from the commit messages since the last tag, following
 * the conventional-commit mapping:
 *
 *   fix, perf                                   -> patch
 *   feat                                        -> minor
 *   anything with a breaking-change marker       -> major
 *   anything else, including docs and chores    -> patch
 *
 * Scott's rule is "a release after every push", so this never declines to
 * cut one: an unrecognised or docs-only commit still gets a patch release,
 * because check:released would otherwise fail forever on a push that semver
 * says needs nothing. Semver picks how big, not whether. Pass --bump to
 * override the derived level.
 *
 * The published asset is then fetched back and hashed against the file that
 * was built. A CLI reporting success is not evidence that 90 MB arrived
 * intact, and a silent truncation would be indistinguishable from success
 * until somebody tried to install the thing.
 *
 * Usage:  node tools/release.js [--dry-run] [--skip-install] [--bump=patch|minor|major]
 *
 * --skip-install publishes without replacing the installed copy. `npm run
 * release` passes it, which is the project's default as of 1.19.2: Scott
 * installs updates by hand so the in-app update path gets exercised on a real
 * account, and a release that silently overwrites the installed copy makes that
 * impossible. An app can only ever be offered a release that is strictly newer
 * than the one it is running, so to exercise the download you need a published
 * tag with the local install left behind on purpose. Publishing 1.17.2 while
 * 1.17.1 is installed is otherwise impossible, because an install would
 * overwrite 1.17.1 with 1.17.2 and there would then be nothing to be offered.
 *
 * Running this file directly, without npm, still installs. The flag lives on the
 * npm script rather than on the default so that installing stays available at
 * all, but it is not the path to use.
 */
const { execFileSync } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const https = require('node:https');
const os = require('node:os');
const path = require('node:path');

const ROOT = path.join(__dirname, '..');
const PKG = path.join(ROOT, 'package.json');
const REPO = 'ScottYates/BetterBeeper';

// A `!` before the colon, or a breaking-change trailer in the body, is a major.
// The scope comes before the bang, as in `feat(api)!: ...`, so the order of
// these groups is load-bearing: putting `!` first silently fails to match every
// scoped breaking commit and ships it as an unclassified patch.
//
// The trailer is matched case-sensitively, as the Conventional Commits spec
// defines it, and deliberately so: commit bodies routinely contain the phrase
// "not a breaking change", and treating that as a major would be worse than
// missing an unlabelled one.
const CONVENTIONAL = /^(?<type>[a-z]+)(?<scope>\([^)]*\))?(?<bang>!)?:\s+(?<subject>.+)$/s;

function run(cmd, args, opts = {}) {
  // windowsHide comes after the spread on purpose: git and gh are console
  // programs, and a console program started from a process with no console of
  // its own is given one - which is a window on the user's desktop. The flag
  // is not something a caller may turn off.
  return execFileSync(cmd, args, { cwd: ROOT, encoding: 'utf8', ...opts, windowsHide: true });
}

function git(args) {
  return run('git', args).trim();
}

function fail(message) {
  console.error(`\n${message}\n`);
  process.exit(1);
}

/** The newest tag reachable from HEAD, by commit date. */
function lastTag() {
  // gh creates the tag on the remote only. Without this the script would see
  // no tag at all after a release it just made, and re-release on the next run.
  try {
    run('git', ['fetch', '--tags', '--quiet', 'origin']);
  } catch {
    console.error('warning: could not fetch tags from origin, using what is local');
  }
  try {
    // Only the Electron app's own tags (v1.2.3). The Rust version is tagged
    // rust-v<version> on the same branch and has its own release workflow.
    return git(['describe', '--tags', '--abbrev=0', '--match', 'v[0-9]*']);
  } catch {
    return null;
  }
}

/** Commit subjects since the last tag, newest first. */
function commitsSince(tag) {
  const range = tag ? `${tag}..HEAD` : 'HEAD';
  const out = git(['log', range, '--pretty=format:%H%x1f%s%x1f%b%x1e']);
  return out
    .split('\x1e')
    .map((chunk) => chunk.trim())
    .filter(Boolean)
    .map((chunk) => {
      const [sha, subject = '', body = ''] = chunk.split('\x1f');
      return { sha, subject, body };
    });
}

/** Map a commit list to a semver bump, or null when nothing is worth releasing. */
function bumpFor(commits) {
  let level = null;
  const rank = { patch: 1, minor: 2, major: 3 };
  for (const c of commits) {
    const m = CONVENTIONAL.exec(c.subject);
    const type = m ? m.groups.type : null;
    const breaking = Boolean(m && m.groups.bang) || /^BREAKING[ -]CHANGE/m.test(c.body);
    let thisLevel = null;
    if (breaking) thisLevel = 'major';
    else if (type === 'feat') thisLevel = 'minor';
    else if (['fix', 'perf'].includes(type)) thisLevel = 'patch';
    // docs, chore, test, refactor, style, build, ci: not user-visible.
    if (thisLevel && (!level || rank[thisLevel] > rank[level])) level = thisLevel;
  }
  return level;
}

function bumpVersion(version, level) {
  const [major, minor, patch] = version.split('.').map(Number);
  if (level === 'major') return `${major + 1}.0.0`;
  if (level === 'minor') return `${major}.${minor + 1}.0`;
  return `${major}.${minor}.${patch + 1}`;
}

function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex').toUpperCase();
}

/** Download to a temp file and hash it, so the published bytes are compared. */
function fetchSha256(url, dest) {
  return new Promise((resolve, reject) => {
    const file = fs.createWriteStream(dest);
    const hash = crypto.createHash('sha256');
    https
      .get(url, { headers: { 'User-Agent': 'better-beeper-release-check' } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          fetchSha256(res.headers.location, dest).then(resolve, reject);
          return;
        }
        if (res.statusCode !== 200) {
          reject(new Error(`HTTP ${res.statusCode}`));
          return;
        }
        res.on('data', (chunk) => hash.update(chunk));
        res.pipe(file);
        file.on('finish', () => file.close(() => resolve(hash.digest('hex').toUpperCase())));
      })
      .on('error', reject);
  });
}

function releaseNotes(version, commits) {
  const lines = [
    `Better Beeper ${version}`,
    '',
    'A Windows desktop chat client for Beeper, built on Beeper\'s own Desktop REST API,',
    'its WebSocket event stream, and the built-in MCP server.',
    '',
    '## Install',
    '',
    `Download \`Better Beeper-${version}-x64-setup.exe\` and run it. It installs per-user, so no`,
    'administrator rights are needed, and it leaves Beeper Desktop itself alone: both can run',
    'at the same time.',
    '',
    'Beeper Desktop must be running and you must already be signed in to Beeper. Better Beeper',
    "signs in through Beeper's own OAuth flow, so it never sees or stores your Beeper password.",
    '',
    'This build is **not code-signed**, so Windows SmartScreen will warn you on first run',
    '("Windows protected your PC"). Choose "More info" then "Run anyway".',
    '',
    '## What changed',
    '',
  ];
  for (const c of commits) lines.push(`- ${c.subject} (\`${c.sha.slice(0, 7)}\`)`);
  lines.push('', 'Full notes and known limitations: <https://github.com/' + REPO + '>.', '');
  return lines.join('\n');
}

/** Is this tag already published? */
function releaseExists(gh, tag) {
  try {
    run(gh, ['release', 'view', tag, '--repo', REPO, '--json', 'tagName', '--jq', '.tagName'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/**
 * Find the GitHub CLI.
 *
 * winget installs it to Program Files, which is not always on PATH for a
 * non-interactive shell, so fall back to the documented location rather than
 * failing with ENOENT at the last step.
 */
function findGh() {
  const candidates = [
    'gh',
    path.join(process.env.ProgramFiles || 'C:\\Program Files', 'GitHub CLI', 'gh.exe'),
    path.join(process.env.ProgramFiles || 'C:\\Program Files', 'GitHub CLI', 'bin', 'gh.exe'),
    path.join(process.env.LOCALAPPDATA || '', 'Programs', 'GitHub CLI', 'gh.exe'),
  ];
  for (const c of candidates) {
    if (path.isAbsolute(c) ? fs.existsSync(c) : true) {
      try {
        execFileSync(c, ['--version'], { windowsHide: true, stdio: 'ignore' });
        return c;
      } catch {
        /* try the next one */
      }
    }
  }
  return null;
}

async function main() {
  const args = process.argv.slice(2);
  const dryRun = args.includes('--dry-run');
  const skipInstall = args.includes('--skip-install');
  const forced = (args.find((a) => a.startsWith('--bump=')) || '').split('=')[1];

  const pkg = JSON.parse(fs.readFileSync(PKG, 'utf8'));
  const current = pkg.version;
  const tag = lastTag();

  console.log(`current version : ${current}`);
  console.log(`last tag        : ${tag || '(none)'}`);
  console.log(`head            : ${git(['rev-parse', '--short', 'HEAD'])}`);

  const commits = commitsSince(tag);
  const derived = bumpFor(commits);
  console.log(`\ncommits since ${tag || 'the beginning'}: ${commits.length}`);
  for (const c of commits) console.log(`  ${c.sha.slice(0, 7)}  ${c.subject}`);

  // Never declines: the rule is a release per push, so an unrecognised or
  // docs-only commit still gets a patch rather than leaving check:released
  // failing forever on a push semver says needs nothing.
  const level = forced || derived || 'patch';
  if (!['patch', 'minor', 'major'].includes(level)) fail(`--bump must be patch, minor or major, got "${level}"`);

  const next = bumpVersion(current, level);
  console.log(`\nbump            : ${level}  (${current} -> ${next})`);
  if (!derived) console.log('note: no conventional fix/feat/breaking commit, defaulting to patch');
  if (derived && forced && derived !== forced) {
    console.log(`note: --bump=${forced} overrides the derived ${derived}`);
  }

  const gh = findGh();
  if (!gh) {
    fail('the GitHub CLI (gh) is not installed or not on PATH.\n  Install it with: winget install --id GitHub.cli -e');
  }
  // A version that is already published cannot be reused - the tag exists, and
  // the asset behind it was built from older source. Step over it rather than
  // resuming onto a tag that points somewhere else.
  let nextVersion = next;
  while (releaseExists(gh, `v${nextVersion}`)) {
    const stepped = bumpVersion(nextVersion, level);
    console.log(`note: v${nextVersion} is already published, stepping over to ${stepped}`);
    nextVersion = stepped;
  }
  const releaseTag = `v${nextVersion}`;

  if (dryRun) {
    console.log(`\n--dry-run: would release ${releaseTag}. Nothing was changed.`);
    return;
  }

  // 1. The version bump is committed *before* the tag, so the tag points at the
  //    commit that carries the version. Committing it afterwards - the obvious
  //    order - leaves main permanently one commit ahead of its own tag, and
  //    check:released can then never pass.
  const pkgPath = PKG;
  const pkgNow = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  pkgNow.version = nextVersion;
  fs.writeFileSync(pkgPath, `${JSON.stringify(pkgNow, null, 2)}\n`, 'utf8');
  fs.writeFileSync(path.join(ROOT, 'RELEASE_NOTES.md'), releaseNotes(nextVersion, commits), 'utf8');
  console.log(`\nwrote package.json at ${nextVersion}`);

  run('git', ['add', 'package.json', 'RELEASE_NOTES.md']);
  run('git', ['commit', '-m', `Release ${nextVersion}`, '-m', `Bump ${level} from ${current}.`]);
  run('git', ['push', 'origin', 'main'], { stdio: 'inherit' });
  console.log(`committed and pushed the version bump: ${git(['rev-parse', '--short', 'HEAD'])}`);

  // 2. Build the update handoff, then build from that commit. A scratch output
  //    directory avoids the stale-artefact lock that bit twice on
  //    release/win-unpacked.
  //
  //    The helper is built here rather than through an electron-builder hook.
  //    `beforeBuild` is not a general pre-build hook: it is resolved as a module
  //    to import, and its return value tells electron-builder whether node_modules
  //    is being handled outside it. Pointing it at a command produced "Cannot find
  //    module '<project>\node tools/build-helper.js'" and failed the release.
  //    A plain call here is unambiguous, and this release is what proves it.
  console.log('\nbuilding the update helper...');
  try {
    run(process.execPath, [path.join(__dirname, 'build-helper.js')]);
  } catch {
    fail(
      'the update helper did not build.\n'
      + '  It needs the .NET Framework compiler that ships with Windows, at\n'
      + '  %WINDIR%\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe\n'
      + '  A build without it installs, but cannot update itself.',
    );
  }

  const outDir = `release-v${nextVersion}`;
  const builderCli = path.join(ROOT, 'node_modules', 'electron-builder', 'cli.js');
  if (!fs.existsSync(builderCli)) fail(`electron-builder is not installed (${builderCli} missing)`);
  console.log(`building into ${outDir}...`);
  // --publish=never is not optional here. npm sets lifecycle_event=release for
  // this script, and electron-builder treats that as "go and publish to GitHub",
  // then fails because it has no PAT. We publish with gh a few lines below.
  // electron-builder calls this out itself: the behaviour goes away in v27.
  run(process.execPath, [
    builderCli, '--win', '--x64',
    `--config.directories.output=${outDir}`,
    '--publish=never',
  ]);

  const built = fs
    .readdirSync(path.join(ROOT, outDir))
    .find((f) => f.toLowerCase().endsWith('-setup.exe'));
  if (!built) fail(`no *-setup.exe in ${outDir}`);
  const installer = path.join(ROOT, outDir, built);
  const localHash = sha256(installer);
  console.log(`installer       : ${built}  (${(fs.statSync(installer).size / 1048576).toFixed(2)} MB)`);

  // 3. Install it, so the running copy is the thing that was published. Skipped
  //    with --skip-install, which is the whole point of that flag: see the usage
  //    note above. The asset is still built from the tagged commit either way, and
  //    the hash verification below still compares against that same build, so a
  //    skipped install costs the integrity check nothing.
  if (skipInstall) {
    console.log('--skip-install: leaving the installed copy alone.');
  } else {
    console.log('installing over the existing copy...');
    run(installer, ['/S'], { stdio: 'ignore' });
  }

  // 4. Publish.
  console.log(`publishing ${releaseTag}...`);
  run(gh, [
    'release', 'create', releaseTag, installer,
    '--repo', REPO,
    '--title', `Better Beeper ${nextVersion}`,
    '--notes-file', path.join(ROOT, 'RELEASE_NOTES.md'),
    '--target', 'main',
  ], { stdio: 'inherit' });

  // 5. Verify. A truncated or wrong upload looks exactly like success.
  //    The asset name has to come from the release, not from the file on disk:
  //    GitHub rewrites spaces in an uploaded asset name to dots, so
  //    "Better Beeper-1.0.1-x64-setup.exe" is published as
  //    "Better.Beeper-1.0.1-x64-setup.exe" and guessing with %20 gives a 404.
  const assetName = run(gh, [
    'release', 'view', releaseTag, '--repo', REPO, '--json', 'assets', '--jq', '.assets[0].name',
  ]).trim();
  const url = `https://github.com/${REPO}/releases/download/${releaseTag}/${encodeURIComponent(assetName)}`;
  const tmp = path.join(os.tmpdir(), `bb-verify-${process.pid}.exe`);
  console.log(`\nverifying ${assetName} from ${url}`);
  const remoteHash = await fetchSha256(url, tmp);
  fs.rmSync(tmp, { force: true });

  if (remoteHash !== localHash) {
    fail(`published asset does not match the build\n  local  ${localHash}\n  remote ${remoteHash}`);
  }
  console.log(`match: ${localHash}`);

  console.log(`\ndone. ${releaseTag} is live: https://github.com/${REPO}/releases/tag/${releaseTag}`);
  console.log(`main is now ${git(['rev-parse', '--short', 'HEAD'])}, clean: ${git(['status', '--porcelain']) === ''}`);

  // 6. Clean up after ourselves.
  //
  // Every release leaves a 427 MB build directory behind and a 91 MB asset
  // on GitHub, so without this the workspace fills up and the repository's
  // release storage grows with every version - 101 releases and 9 GB of
  // assets is what that looks like.
  //
  // The three most recent are kept, which is the number Scott asked for, and
  // the git tags are left alone: a tag is the version history, and the
  // release script reads the newest one to decide the next version.
  //
  // This is last, and it cannot fail the release. The release is already
  // published and verified by this point; a prune that could not delete
  // something - a file somebody has open - is reported and left for next
  // time.
  console.log('\ncleaning up the older builds and releases...');
  try {
    const { pruneLocal, pruneReleases } = require(path.join(__dirname, 'prune.js'));
    pruneLocal(3, false);
    pruneReleases(3, false);
  } catch (err) {
    console.log(`the cleanup did not finish (${err.message}); the release itself is fine.`);
  }
}

if (require.main === module) {
  main().catch((err) => {
    console.error('\nrelease failed:', err.message);
    if (err.stdout) console.error(String(err.stdout).trim());
    console.error('\nThe version in package.json may already have been bumped. Check with');
    console.error('`git status` and `gh release list` before retrying, so you do not skip a version.');
    process.exit(1);
  });
}

// Exported so `check:bump` can test this code rather than a copy of it. A
// duplicated regex would drift, and the version number is not something to
// trust an untested copy of.
module.exports = { bumpFor, bumpVersion, CONVENTIONAL, lastTag, commitsSince };
