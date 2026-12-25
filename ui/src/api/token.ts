/**
 * The access token for server mode. The server prints a link ending in
 * `#token=…`; the token is taken from the fragment on first load, kept for the
 * tab's lifetime in sessionStorage, and removed from the address bar so it is
 * neither bookmarked nor mistaken for a route by the hash router.
 */

const STORAGE_KEY = 'nocturne.token';

export interface TokenEnvironment {
  location: Pick<Location, 'hash' | 'pathname' | 'search'>;
  history: Pick<History, 'replaceState'>;
  storage: Pick<Storage, 'getItem' | 'setItem'>;
}

/** What this page remembers where the browser refuses to keep anything for it. */
const remembered = new Map<string, string>();

/** `sessionStorage`, asked for at each use: with all site data blocked, naming it throws. */
const tabStorage: TokenEnvironment['storage'] = {
  getItem: (key) => {
    try {
      return window.sessionStorage.getItem(key) ?? remembered.get(key) ?? null;
    } catch {
      return remembered.get(key) ?? null;
    }
  },
  setItem: (key, value) => {
    remembered.set(key, value);
    window.sessionStorage.setItem(key, value);
  },
};

function browserEnvironment(): TokenEnvironment {
  return { location: window.location, history: window.history, storage: tabStorage };
}

/**
 * Returns the access token, capturing it from the URL fragment if present.
 * Call once at start-up, before the router reads the fragment.
 */
export function captureToken(environment: TokenEnvironment = browserEnvironment()): string | null {
  const { location, history, storage } = environment;
  const fragment = location.hash.replace(/^#/, '');

  if (fragment.startsWith('token=')) {
    const token = new URLSearchParams(fragment).get('token');
    history.replaceState(null, '', `${location.pathname}${location.search}`);
    if (token) {
      try {
        storage.setItem(STORAGE_KEY, token);
      } catch {
        // Storage is unavailable: the token still works until the page reloads.
      }
      return token;
    }
  }

  try {
    return storage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

/** What {@link startAgainOnToken} needs of the window. */
export interface TokenPage {
  addEventListener: (type: 'popstate', listener: (event: Event) => void) => void;
  location: { hash: string; reload: () => void };
}

/**
 * Opening the server's link in a tab that shows the application already only
 * changes the fragment. The page is not loaded again, so nobody would take the
 * token out of the address, and the router would look for a screen of that name
 * and print it. The token is taken here, and the page starts again with it, as
 * it does in a new tab.
 *
 * Call before the router is made: both listen for the same event, and who
 * listens first is told first.
 */
export function startAgainOnToken(
  page: TokenPage = window,
  environment: TokenEnvironment = browserEnvironment(),
): void {
  page.addEventListener('popstate', (event) => {
    if (!page.location.hash.startsWith('#token=')) return;
    event.stopImmediatePropagation();
    captureToken(environment);
    page.location.reload();
  });
}
