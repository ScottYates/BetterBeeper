/**
 * Ctrl-F searches whatever is on screen.
 *
 * With a conversation open the reader is looking at that conversation, so the
 * shortcut opens the conversation's own search row. With nothing open the
 * reader is looking at the list, so it opens the list's search box, which is
 * what the shortcut has always done.
 *
 * The rule lives here rather than in main.js so a check can drive it without
 * booting the app, and so the two ways the key can arrive - the menu
 * accelerator and the renderer's own keydown - cannot drift apart.
 */

import { state } from './state.js';
import { openThreadSearch } from './thread-search.js';
import { focusSearch } from './sidebar.js';

/** Which search the shortcut means, given the conversation that is open. */
export function findTarget(activeChatID = state.activeChatID) {
  return activeChatID ? 'conversation' : 'list';
}

/**
 * Open the search the shortcut means, and say which one it was.
 *
 * Both entry points can fire for one key press, so this has to be safe to run
 * twice: focusing a box that already has the focus changes nothing.
 */
export function runFind() {
  const target = findTarget();

  if (target === 'conversation') {
    openThreadSearch();
    // The text is selected so a second Ctrl-F lets the query be retyped, the
    // way the list's search box already behaves.
    document.getElementById('thread-search-input')?.select();
    return target;
  }

  focusSearch();
  return target;
}
