'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { Readable } = require('node:stream');
const { pathToFileURL } = require('node:url');
const {
  app,
  BrowserWindow,
  Menu,
  Notification,
  protocol,
  net,
  screen,
  shell,
} = require('electron');

const ipc = require('./ipc');
const { shouldNotify, notificationBody } = require('./notify');
const flash = require('./flash');
const updater = require('./updater');
const { wireSpellContextMenu } = require('./context-menu');
const mediaPath = require('./media-path');
const { applyProxyPolicy } = require('./proxy-config');
const { resolveWindowBounds, boundsToRemember, MIN_WIDTH, MIN_HEIGHT } = require('./window-bounds');

// Chromium must not go looking for a proxy. The app has no use for one, and
// the search is not free: Chromium's proxy auto-discovery fetches
// `http://wpad/wpad.dat`, follows it to a redirect on a host whose
// certificate does not cover the name, and the handshake fails with
// `net_error -202` - which is the TLS warning that was reported from this
// app's log. See src/main/proxy-config.js.
//
// This has to happen before the network stack starts, which is before
// app.whenReady(). A switch set after that is accepted and ignored.
applyProxyPolicy(app.commandLine);

const isDev = process.argv.includes('--dev');

/**
 * The app icon, as a PNG.
 *
 * The executable carries its own icon, and that is the one the taskbar, the
 * shortcuts and the installer show. A window still has to be told, because a
 * window opened from source - and any window that is not the main one - falls
 * back to the Electron default otherwise.
 *
 * The file lives in src/assets so it is packed into the app. It is generated
 * from build/icon.svg by tools/build-icon.js, which is why there is no
 * hand-made copy of it to fall out of date.
 */
const APP_ICON = path.join(__dirname, '..', 'assets', 'icon.png');

// A staged update has to be applied before the window exists, because the NSIS
// installer cannot replace the executable of a running process. applyPendingUpdate
// spawns the installer detached and then schedules the exit itself.
//
// This is a flag rather than an early `return` on purpose: the rest of this
// module still has to be *loaded*, because app.whenReady() below registers the
// quit handlers that let the exit complete cleanly. All it must not do is open a
// window. A top-level `return` would work in CommonJS today and silently become
// a SyntaxError the day this file is converted to ESM.
let applyingUpdate = false;

if (!isDev && !process.argv.includes('--no-update')) {
  try {
    applyingUpdate = updater.applyPendingUpdate();
  } catch {
    /* a failed apply just means starting normally */
  }
}

/**
 * Electron names the `userData` folder after `productName`, so renaming the app
 * would silently strand every preference in the previous folder. Carry
 * `settings.json` across.
 *
 * `auth.json` is deliberately NOT copied. Electron's `safeStorage` binds its
 * ciphertext to the app name, so a token encrypted as "Beeper Desktop Chat"
 * cannot be decrypted as "Better Beeper" - copying it would only leave a file
 * that fails to decrypt on every launch. One re-approval in Beeper is the price
 * of the rename, and that is the right trade against a permanently broken token.
 */
const LEGACY_USER_DATA_NAMES = ['Beeper Desktop Chat'];

function migrateUserData() {
  try {
    const current = app.getPath('userData');
    for (const legacyName of LEGACY_USER_DATA_NAMES) {
      const legacy = path.join(path.dirname(current), legacyName);
      if (path.resolve(legacy) === path.resolve(current)) continue;
      if (!fs.existsSync(legacy)) continue;

      const from = path.join(legacy, 'settings.json');
      const to = path.join(current, 'settings.json');
      if (!fs.existsSync(from) || fs.existsSync(to)) continue;
      fs.mkdirSync(current, { recursive: true });
      fs.copyFileSync(from, to);
    }
  } catch {
    /* a failed migration just means starting from default preferences */
  }
}

migrateUserData();

let mainWindow = null;
let services = null;

// Beeper hands us local file:// paths for avatars, images and voice notes.
// The renderer (which runs under contextIsolation with no Node access) loads
// them through a dedicated privileged scheme instead of relaxing webSecurity.
protocol.registerSchemesAsPrivileged([
  {
    scheme: 'beeper-file',
    privileges: {
      standard: true,
      secure: true,
      supportFetchAPI: true,
      stream: true,
      corsEnabled: true,
    },
  },
]);

function registerFileProtocol() {
  // Decide up front which directories this scheme may read. The renderer asks
  // for bytes by URL and cannot see the disk itself, so an unbounded scheme is
  // a read primitive for the whole machine - one crafted URL and a file the
  // user never shared is drawn in the window. Main owns this list; the renderer
  // cannot add to it.
  //
  // Exactly two directories hold chat media:
  //   history-media  our own copies, content-addressed by hash
  //   BeeperTexts    Beeper Desktop's own cache, where attachments and avatars
  //                  live until we adopt them into the first one
  mediaPath.allowMediaRoot(path.join(app.getPath('userData'), 'history-media'));
  mediaPath.allowMediaRoot(path.join(app.getPath('appData'), 'BeeperTexts'));

  protocol.handle('beeper-file', async (request) => {
    try {
      const url = new URL(request.url);
      // Producer always writes beeper-file://local/<absolute path>
      let filePath = decodeURIComponent(url.pathname).replace(/^\/+/, '');

      // Be tolerant of callers that drop the "local" host segment.
      if (!filePath && url.hostname && url.hostname !== 'local') {
        filePath = decodeURIComponent(url.hostname + url.pathname);
      }
      if (!filePath) {
        return new Response('Bad media path', { status: 400 });
      }
      if (process.platform === 'win32') {
        // C:/Users/... -> C:\Users\...
        filePath = filePath.replace(/\//g, '\\');
      }

      // Before anything touches the disk. Resolves `..` first and re-checks
      // through realpath, so neither a traversal in the URL nor a link inside
      // an allowed directory reaches a file outside them.
      if (!mediaPath.isAllowedMediaPath(filePath)) {
        return new Response('Not a permitted media path', { status: 403 });
      }

      const stat = fs.statSync(filePath);
      if (!stat.isFile()) {
        return new Response('Not a file', { status: 404 });
      }

      // Serve the bytes here rather than handing the request to net.fetch.
      //
      // net.fetch over a file:// URL is not a streaming response the media
      // stack can frame, and it answers no Range requests at all. A video
      // player does not read a file through once - it buffers ahead by asking
      // for byte ranges, and seeks by asking for more - so it was handed a
      // stream it could not frame and died with a decode error a few seconds
      // in, at a different point each time. Images never noticed, because a
      // single unframed read is all they need.
      const range = mediaPath.parseRange(request.headers.get('range'), stat.size);
      if (range && range.unsatisfiable) {
        return new Response(null, {
          status: 416,
          headers: { 'Content-Range': `bytes */${stat.size}`, 'Accept-Ranges': 'bytes' },
        });
      }

      const start = range ? range.start : 0;
      const end = range ? range.end : Math.max(0, stat.size - 1);

      const nodeStream = fs.createReadStream(filePath, { start, end });
      const body = Readable.toWeb(nodeStream);

      const headers = {
        'Content-Type': contentTypeFor(filePath),
        'Content-Length': String(end - start + 1),
        'Accept-Ranges': 'bytes',
        'Cache-Control': 'no-cache',
      };
      if (range) {
        headers['Content-Range'] = `bytes ${start}-${end}/${stat.size}`;
        return new Response(body, { status: 206, headers });
      }
      return new Response(body, { status: 200, headers });
    } catch (err) {
      return new Response(`Failed to load attachment: ${err.message}`, { status: 404 });
    }
  });
}

/** A content type the renderer will actually draw, from the extension. */
function contentTypeFor(filePath) {
  const ext = path.extname(filePath).toLowerCase();
  const known = {
    '.png': 'image/png',
    '.jpg': 'image/jpeg',
    '.jpeg': 'image/jpeg',
    '.gif': 'image/gif',
    '.webp': 'image/webp',
    '.avif': 'image/avif',
    '.bmp': 'image/bmp',
    '.svg': 'image/svg+xml',
    '.mp4': 'video/mp4',
    '.m4v': 'video/mp4',
    '.webm': 'video/webm',
    '.mov': 'video/quicktime',
    '.mp3': 'audio/mpeg',
    '.m4a': 'audio/mp4',
    '.ogg': 'audio/ogg',
    '.wav': 'audio/wav',
    '.json': 'application/json',
    '.pdf': 'application/pdf',
    '.txt': 'text/plain',
    '.zip': 'application/zip',
  };
  return known[ext] || 'application/octet-stream';
}

// The smallest window the app will open at lives with the geometry that
// restores it, in window-bounds.js.

// Text size is applied as Chromium page zoom rather than a CSS font-size
// override. Zoom scales type, icons, padding and hit targets together and keeps
// pointer coordinates in one consistent space, which matters because the
// sidebar splitter and the tooltips both convert between client coordinates and
// CSS pixels. A font-size override would scale the text but leave the boxes, the
// pointer maths and the 200-620px sidebar clamp all describing a different size.
// The View menu's zoomIn / zoomOut / resetZoom roles already drive this same
// mechanism, so this makes that behaviour persistent rather than adding a
// parallel one.
const DEFAULT_TEXT_SCALE = 1;
const MIN_TEXT_SCALE = 0.5;
const MAX_TEXT_SCALE = 3;

function clampTextScale(value) {
  const n = Number(value);
  if (!Number.isFinite(n) || n <= 0) return DEFAULT_TEXT_SCALE;
  return Math.min(MAX_TEXT_SCALE, Math.max(MIN_TEXT_SCALE, n));
}

/** Apply the text size to every window the app owns. */
function applyTextScale(value) {
  const scale = clampTextScale(value);
  for (const win of [mainWindow, viewerWindow, resultsWindow]) {
    if (!win || win.isDestroyed()) continue;
    try {
      win.webContents.setZoomFactor(scale);
    } catch {
      // A window mid-teardown is not worth failing a settings save over.
    }
  }
  return scale;
}

let boundsTimer = 0;

/**
 * Where the window was last left.
 *
 * It goes back exactly where it was. The only thing that moves it is a
 * display that has gone away: then the window would open in the void with no
 * way to get it back, so it is brought onto the primary display instead.
 *
 * It used to be clamped into the work area of whichever display owned the
 * position, and that is what made a window closed near an edge come back
 * slightly off - by exactly how far it had been over the edge. See
 * window-bounds.js, which holds the geometry and says why.
 */
function restoreBounds() {
  const saved = services?.settings?.read().windowBounds;
  if (!saved || typeof saved !== 'object') return {};

  try {
    const primary = screen.getPrimaryDisplay();
    const displays = screen.getAllDisplays().map((display) => ({
      bounds: display.bounds,
      workArea: display.workArea,
      primary: display.id === primary.id,
    }));
    return (
      resolveWindowBounds(saved, displays, { minWidth: MIN_WIDTH, minHeight: MIN_HEIGHT }) || {}
    );
  } catch {
    return {}; // stored bounds were nonsense; fall back to the defaults
  }
}

/**
 * Remember where the window is now, so that it opens here again.
 */
function saveBounds() {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  const remembered = boundsToRemember(mainWindow);
  if (!remembered) return;
  try {
    services?.settings?.write(remembered);
  } catch {
    /* a failed write just means we open at the default size next time */
  }
}

/**
 * Remember the size and position across runs.
 *
 * The write is debounced, because dragging a window fires a move event for
 * every pixel it travels. The window closing is not debounced: a window
 * closed within 400ms of being dragged would otherwise come back where it
 * was before the drag, rather than where it was left.
 */
function persistBounds() {
  clearTimeout(boundsTimer);
  boundsTimer = setTimeout(saveBounds, 400);
}

// ---------------------------------------------------------------------------
// Image viewer window
// ---------------------------------------------------------------------------

let viewerWindow = null;

/**
 * Open an image in its own always-on-top window covering the display.
 *
 * It is a separate window rather than an overlay inside the app for two
 * reasons the in-window lightbox could not give: the image is limited by the
 * display instead of by the main window's size, and zooming here never scrolls
 * or re-renders the chat list and thread behind it.
 *
 * Only one viewer exists at a time - opening another closes the first.
 */
function openImageViewer(srcURL, alt = '') {
  if (!srcURL) return false;

  if (viewerWindow && !viewerWindow.isDestroyed()) {
    viewerWindow.close();
    viewerWindow = null;
  }

  // The viewer must land on the monitor the app is actually on, or it opens
  // over whatever the user is working in instead of over the chat.
  //
  // `getDisplay()` asks the window directly which display it occupies, which
  // is exactly the question being asked here. `getDisplayMatching()` is only a
  // fallback: it is driven by a rectangle, so it can disagree when the window
  // straddles a boundary or when mixed-DPI coordinates are in play - and when
  // it did disagree it silently answered with the primary display, putting a
  // full-screen always-on-top window on the wrong monitor.
  let display = null;
  try {
    if (typeof mainWindow?.getDisplay === 'function') display = mainWindow.getDisplay();
    if (!display && mainWindow && typeof mainWindow.getBounds === 'function') {
      display = screen.getDisplayMatching(mainWindow.getBounds());
    }
  } catch {
    display = null;
  }
  if (!display) display = screen.getPrimaryDisplay();
  const area = display.workArea;

  viewerWindow = new BrowserWindow({
    ...area,
    backgroundColor: '#08080a',
    frame: false,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    fullscreenable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    autoHideMenuBar: true,
    show: false,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      // The viewer only ever shows a beeper-file/data/https image handed to it
      // by the app, and it is a plain loadFile with no preload at all.
    },
  });

  // 'screen-saver' keeps it above other always-on-top windows; without it the
  // viewer would drop behind ordinary apps the moment they take focus.
  viewerWindow.setAlwaysOnTop(true, 'screen-saver');
  viewerWindow.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });

  const viewer = viewerWindow;
  viewer.once('ready-to-show', () => {
    viewer.show();
    viewer.focus();
  });

  // Hand focus back to the app when the viewer goes away.
  viewer.on('closed', () => {
    if (viewerWindow === viewer) viewerWindow = null;
    if (mainWindow && !mainWindow.isDestroyed()) mainWindow.focus();
  });

  // `query` must be an object here - Electron serialises it itself. Passing a
  // pre-built query string silently produces a URL with no search string at all.
  viewer.loadFile(path.join(__dirname, '..', 'renderer', 'viewer.html'), {
    query: { src: srcURL, alt },
  });

  // The viewer honours the same text size as the app, so its toolbar and zoom
  // badge match the rest of the UI. Re-applied after load for the same reason as
  // the main window: Chromium restores its own per-origin zoom during load.
  viewer.webContents.on('did-finish-load', () => {
    applyTextScale(services?.settings?.read().textScale);
  });
  applyTextScale(services?.settings?.read().textScale);
  return true;
}

// ---------------------------------------------------------------------------
// Search results window
// ---------------------------------------------------------------------------

let resultsWindow = null;
/** What the results window was last told, so a late or reloaded page can ask. */
let resultsPayload = null;
let resultsBoundsTimer = 0;

/** The smallest results window: a list, not a document. */
const RESULTS_MIN_WIDTH = 320;
const RESULTS_MIN_HEIGHT = 240;
const RESULTS_WIDTH = 420;
const RESULTS_HEIGHT = 560;

function displayList() {
  const primary = screen.getPrimaryDisplay();
  return screen.getAllDisplays().map((display) => ({
    bounds: display.bounds,
    workArea: display.workArea,
    primary: display.id === primary.id,
  }));
}

/** The right-hand edge of the display the app is on, on a first run. */
function defaultResultsBounds() {
  let display = null;
  try {
    if (typeof mainWindow?.getDisplay === 'function') display = mainWindow.getDisplay();
  } catch {
    display = null;
  }
  if (!display) display = screen.getPrimaryDisplay();
  const area = display.workArea;
  return {
    x: Math.round(area.x + area.width - RESULTS_WIDTH - 16),
    y: Math.round(area.y + 16),
    width: RESULTS_WIDTH,
    height: RESULTS_HEIGHT,
  };
}

/** Where the results window was last left, under a key of its own. */
function restoreResultsBounds() {
  const saved = services?.settings?.read().searchResultsBounds;
  if (!saved || typeof saved !== 'object') return defaultResultsBounds();
  try {
    return (
      resolveWindowBounds(saved, displayList(), {
        minWidth: RESULTS_MIN_WIDTH,
        minHeight: RESULTS_MIN_HEIGHT,
      }) || defaultResultsBounds()
    );
  } catch {
    return defaultResultsBounds();
  }
}

function saveResultsBounds() {
  if (!resultsWindow || resultsWindow.isDestroyed()) return;
  try {
    const bounds = resultsWindow.getNormalBounds();
    services?.settings?.write({
      searchResultsBounds: {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
      },
    });
  } catch {
    /* a failed write just means we open at the default next time */
  }
}

function persistResultsBounds() {
  clearTimeout(resultsBoundsTimer);
  resultsBoundsTimer = setTimeout(saveResultsBounds, 400);
}

function pushResultsUpdate(message) {
  if (!resultsWindow || resultsWindow.isDestroyed()) return false;
  resultsWindow.webContents.send('search:results:update', message);
  return true;
}

function createResultsWindow() {
  const saved = restoreResultsBounds();
  resultsWindow = new BrowserWindow({
    width: saved.width || RESULTS_WIDTH,
    height: saved.height || RESULTS_HEIGHT,
    ...(Number.isFinite(saved.x) && Number.isFinite(saved.y) ? { x: saved.x, y: saved.y } : {}),
    minWidth: RESULTS_MIN_WIDTH,
    minHeight: RESULTS_MIN_HEIGHT,
    title: 'Matches',
    icon: APP_ICON,
    frame: true,
    movable: true,
    resizable: true,
    alwaysOnTop: true,
    skipTaskbar: true,
    autoHideMenuBar: true,
    show: false,
    parent: mainWindow ?? undefined,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload', 'search-results.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false, // the preload needs `require`
    },
  });

  const win = resultsWindow;

  // Opening it must not take the caret out of the composer while a query is
  // being typed, so it is shown without asking for the focus.
  win.once('ready-to-show', () => {
    if (!win.isDestroyed()) win.showInactive();
  });

  win.on('closed', () => {
    if (resultsWindow === win) resultsWindow = null;
  });

  win.on('resize', persistResultsBounds);
  win.on('move', persistResultsBounds);
  win.on('close', () => {
    clearTimeout(resultsBoundsTimer);
    saveResultsBounds();
  });

  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  win.webContents.on('will-navigate', (event, url) => {
    if (!url.startsWith('file://')) event.preventDefault();
  });
  win.webContents.on('did-finish-load', () => {
    applyTextScale(services?.settings?.read().textScale);
  });

  win.loadFile(path.join(__dirname, '..', 'renderer', 'search-results.html'));
  applyTextScale(services?.settings?.read().textScale);
}

/**
 * The results window as the IPC layer sees it.
 *
 * The main window keeps the search and the reveal; this window is a list and
 * nothing else. Main owns it and relays between the two, so a click in the
 * list cannot name a conversation the search was not about.
 */
const searchResults = {
  show(payload) {
    if (!payload || typeof payload !== 'object') return false;
    resultsPayload = { ...payload };
    if (resultsWindow && !resultsWindow.isDestroyed()) {
      pushResultsUpdate({ kind: 'payload', ...resultsPayload, theme: services?.settings?.read().theme });
      return true;
    }
    // A search that found nothing does not get a window of its own. One that
    // is already open is told, so it can say "No matches".
    if (!(resultsPayload.hits || []).length) return false;
    createResultsWindow();
    return true;
  },

  close() {
    resultsPayload = null;
    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();
    return true;
  },

  current() {
    if (!resultsPayload) return null;
    return { ...resultsPayload, theme: services?.settings?.read().theme };
  },

  state(payload) {
    if (!resultsPayload || !payload || payload.chatID !== resultsPayload.chatID) return false;
    return pushResultsUpdate({
      kind: 'state',
      chatID: resultsPayload.chatID,
      currentID: payload.currentID ?? null,
      failedID: payload.failedID ?? null,
    });
  },

  goto(id) {
    if (!resultsPayload?.chatID || !id) return false;
    if (!mainWindow || mainWindow.isDestroyed()) return false;
    mainWindow.webContents.send('search:results:reveal', {
      chatID: resultsPayload.chatID,
      id: String(id),
    });
    return true;
  },
};

function createWindow() {
  const saved = restoreBounds();
  const maximized = services?.settings?.read().windowMaximized === true;

  mainWindow = new BrowserWindow({
    width: saved.width || 1360,
    height: saved.height || 900,
    ...(Number.isFinite(saved.x) && Number.isFinite(saved.y) ? { x: saved.x, y: saved.y } : {}),
    minWidth: MIN_WIDTH,
    minHeight: MIN_HEIGHT,
    backgroundColor: '#12141a',
    title: 'Better Beeper',
    icon: APP_ICON,
    show: false,
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload', 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false, // preload needs `require`
      spellcheck: true,
    },
  });

  mainWindow.once('ready-to-show', () => {
    // The size and position passed to the constructor do not survive contact
    // with a mixed-DPI desktop. On Windows the construction-time width and
    // height are converted using the *primary* display's scale factor, so on a
    // second monitor at a different scale the window comes out at the wrong
    // size: a window asked for 720x520 opened at 480x347, because the primary
    // display here is at 150%. Position was unaffected, which is what made it
    // look like a clamp bug rather than a DPI one.
    //
    // Re-applying the same bounds once the window exists uses the scale of the
    // display the window actually landed on, and the size then holds. It is
    // also safe to skip when the saved state says the window was maximized:
    // setBounds on a maximized window would drop it back to windowed.
    if (!maximized) {
      // Only pass a position that is actually a number. `setBounds` converts its
      // arguments eagerly and throws on undefined, which is what happens on a
      // first run where restoreBounds() found nothing to restore and returned
      // {}. The constructor above guards x and y the same way.
      const target = { width: saved.width || 1360, height: saved.height || 900 };
      if (Number.isFinite(saved.x) && Number.isFinite(saved.y)) {
        target.x = saved.x;
        target.y = saved.y;
      }
      mainWindow.setBounds(target);
    }
    if (maximized) mainWindow.maximize();
    mainWindow.show();
  });
  mainWindow.loadFile(path.join(__dirname, '..', 'renderer', 'index.html'));

  // Apply the remembered text size before the first paint, so the window never
  // opens at one size and then visibly jumps to another.
  applyTextScale(services?.settings?.read().textScale);

  // ...and again once the document is loaded, because Chromium keeps a page
  // zoom of its own per origin and restores it during load. Setting the zoom
  // only up front loses to that restore: the app would reopen at whatever was
  // last set through the View menu's zoom roles, ignoring the saved setting
  // entirely. Re-applying after load makes the stored value the last word.
  mainWindow.webContents.on('did-finish-load', () => {
    applyTextScale(services?.settings?.read().textScale);
  });

  // Spell-check suggestions on a right-click over a misspelled word, plus the
  // usual text actions in the composer. Electron shows no context menu by
  // default, so without this the squiggles in the thread are decoration: there
  // is nothing to right-click them for. It declines anything that is not
  // text-related, so it never appears on top of the thread's own image popover.
  wireSpellContextMenu(mainWindow.webContents);

  // Remember the size and position across runs.
  mainWindow.on('resize', persistBounds);
  mainWindow.on('move', persistBounds);
  mainWindow.on('maximize', persistBounds);
  mainWindow.on('unmaximize', persistBounds);
  // ...and when it closes. The moves above are debounced, so a window closed
  // straight after being dragged would otherwise reopen where it was before
  // the drag rather than where it was left.
  mainWindow.on('close', () => {
    clearTimeout(boundsTimer);
    saveBounds();
  });

  // Never open app windows or arbitrary files in-app; send them to the OS.
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (!url.startsWith('file://')) event.preventDefault();
  });

  if (isDev) mainWindow.webContents.openDevTools({ mode: 'detach' });

  mainWindow.on('closed', () => {
    mainWindow = null;
    if (resultsWindow && !resultsWindow.isDestroyed()) resultsWindow.close();
    resultsWindow = null;
    resultsPayload = null;
  });
}

function buildMenu() {
  const isMac = process.platform === 'darwin';
  const send = (channel) => () => mainWindow?.webContents.send(channel);

  const template = [
    ...(isMac ? [{ role: 'appMenu' }] : []),
    {
      label: 'Chat',
      submenu: [
        {
          label: 'New Chat',
          accelerator: 'CmdOrCtrl+N',
          click: send('menu:newChat'),
        },
        {
          label: 'Search',
          accelerator: 'CmdOrCtrl+F',
          click: send('menu:find'),
        },
        {
          label: 'Search Chats and Messages',
          accelerator: 'CmdOrCtrl+K',
          click: send('menu:focusSearch'),
        },
        { type: 'separator' },
        { role: 'reload' },
        { role: 'toggleDevTools' },
        { type: 'separator' },
        isMac ? { role: 'close' } : { role: 'quit' },
      ],
    },
    { role: 'editMenu' },
    {
      label: 'View',
      submenu: [{ role: 'resetZoom' }, { role: 'zoomIn' }, { role: 'zoomOut' }, { type: 'separator' }, { role: 'togglefullscreen' }],
    },
    {
      label: 'Help',
      submenu: [
        {
          label: 'Beeper Desktop API Docs',
          click: () => shell.openExternal('https://developers.beeper.com/desktop-api/'),
        },
      ],
    },
  ];

  Menu.setApplicationMenu(Menu.buildFromTemplate(template));
}

/**
 * Notification preferences, read straight from the settings store. Cached for a
 * moment so a burst of messages does not re-read the file per frame - short
 * enough that flipping a switch feels immediate.
 */
let notifyCache = { at: 0, value: null };
function notificationPrefs() {
  const now = Date.now();
  if (notifyCache.value && now - notifyCache.at < 1500) return notifyCache.value;
  let value = null;
  try {
    value = services?.settings?.read() || null;
  } catch {
    value = null;
  }
  notifyCache = { at: now, value };
  return value;
}

/**
 * The message this frame is actually about.
 *
 * A frame can carry several entries; `ids` names the ones that are new. Both
 * the notification and the taskbar flash want the same one, and picking it
 * twice is how two places end up disagreeing about whether a message was yours.
 */
function entryOf(frame) {
  const ids = new Set(frame?.ids || []);
  return frame?.entries?.find((e) => ids.has(String(e.id))) || frame?.entries?.[0] || null;
}

/**
 * Flash the taskbar when a message lands and the window is in the background.
 *
 * Separate from wireNotifications on purpose. That one early-returns on the
 * notification settings, and a taskbar flash is not a notification: someone who
 * has turned toasts off should still see their button flashing.
 *
 * Windows only, and it never takes focus. Windows keeps flashing until it is
 * told otherwise, so the focus handler is the other half of this.
 */
function wireFlash() {
  if (!flash.supportsFlash(process.platform)) return;
  flash.setWindowSource(() => mainWindow);

  const { events } = services;
  events.on('message.upserted', (frame) => {
    if (!frame?.chatID) return;
    flash.onIncoming(mainWindow, { messageIsOwn: Boolean(entryOf(frame)?.isSender) });
  });

  // focus and restore, because a taskbar click restores before it focuses, and
  // a flash left running after the user is already back is the loudest way to
  // get this wrong.
  mainWindow.on('focus', () => flash.onFocus(mainWindow));
  mainWindow.on('restore', () => flash.onFocus(mainWindow));
}

/** Desktop notification for messages that land while the window is in the background. */
function wireNotifications() {
  if (!Notification.isSupported()) return;
  const { events, client } = services;

  events.on('message.upserted', async (frame) => {
    const chatID = frame.chatID;
    if (!chatID) return;

    // Cheap pre-check: skip the chat fetch entirely when notifications are off.
    const early = notificationPrefs();
    if (!early || early.notifyEnabled === false) return;
    if (!early.notifyWhenFocused && mainWindow?.isFocused() && mainWindow?.isVisible()) return;

    try {
      const chat = await client.getChat(chatID);

      const entry = entryOf(frame);
      if (!entry) return;

      // Re-check after the await: settings may have changed, and the user may
      // have focused the window while we were fetching the chat.
      const allowed = shouldNotify({
        prefs: notificationPrefs(),
        windowFocused: Boolean(mainWindow?.isFocused()),
        windowVisible: Boolean(mainWindow?.isVisible()),
        chat,
        messageIsOwn: Boolean(entry.isSender),
      });
      if (!allowed) return;

      const notification = new Notification({
        title: chat.title || 'Beeper',
        body: notificationBody(entry, early.notifyPreview || 'full').slice(0, 160),
        silent: early.notifySound === false,
      });

      notification.on('click', () => {
        if (!mainWindow) return;
        if (mainWindow.isMinimized()) mainWindow.restore();
        mainWindow.show();
        mainWindow.focus();
        // The click is a request to go to that conversation and start typing
        // in it, not merely to bring the window up. The chat is named so the
        // renderer can open it and put the cursor in its composer.
        mainWindow.webContents.send('notification:click', chatID);
      });
      notification.show();
    } catch {
      /* notifications are best-effort */
    }
  });
}

app.whenReady().then(async () => {
  // An update is being installed: the installer needs this process gone before
  // it can replace the executable, so no window is created and nothing else
  // starts. applyPendingUpdate() has already scheduled the exit.
  if (applyingUpdate) return;

  // Tell Windows which application this is, before any window exists.
  //
  // Without it, Windows groups the app under the name of the executable it
  // happens to be running - which is "electron.exe" when the app is run from
  // source - and the taskbar entry, the jump list and the notification icon
  // are all grouped under that name instead of under Better Beeper. It is the
  // same id the installer puts in the shortcut, so the shortcut and the
  // running app belong to the same group.
  try {
    app.setAppUserModelId('com.yates.better-beeper');
  } catch {
    /* the id is a nicety, not a requirement */
  }

  registerFileProtocol();
  buildMenu();
  services = ipc.register({
    getWindow: () => mainWindow,
    openImageViewer,
    applyTextScale,
    searchResults,
  });
  createWindow();
  wireNotifications();
  wireFlash();

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});

app.on('before-quit', () => {
  try {
    services?.stopLive();
  } catch {
    /* ignore */
  }
  // Checkpoints the history database's write-ahead log instead of leaving it
  // for the next launch to replay. Not closing it is safe, just untidy, and
  // an in-flight backfill has no reason to outlive the window.
  try {
    services?.closeHistory?.();
  } catch {
    /* ignore */
  }
});
