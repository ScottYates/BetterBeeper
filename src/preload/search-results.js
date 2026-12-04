'use strict';

const { contextBridge, ipcRenderer } = require('electron');

/**
 * The results window's entire bridge, and nothing else.
 *
 * This window has no business reaching the chats, the messages or the
 * settings, so it is not given `window.beeper`. It asks for the payload it
 * was opened with, says which hit was clicked, and listens for the pushes
 * that keep it in step with the search.
 */
const invoke = (channel, ...args) => ipcRenderer.invoke(channel, ...args);

function on(channel, handler) {
  const wrapped = (_event, payload) => handler(payload);
  ipcRenderer.on(channel, wrapped);
  return () => ipcRenderer.removeListener(channel, wrapped);
}

contextBridge.exposeInMainWorld('searchResults', {
  current: () => invoke('search:results:current'),
  goto: (id) => invoke('search:results:goto', String(id ?? '')),
  onUpdate: (fn) => on('search:results:update', fn),
});
