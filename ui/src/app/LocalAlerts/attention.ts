/**
 * The tab's sign (`docs/dev/spec-local-alerts.md`, "What the screen shows",
 * "The tab"), browser only. While the page is hidden and something rings
 * here, the title alternates once a second between "(!) 2 alerts — Nocturne"
 * and the page's own title, and the icon is `favicon-alert.svg`. With reduced
 * motion the title stays "(!) 2 alerts — <the page's title>". The count is
 * the alerts ringing here; the title never holds an alert's title or a
 * device, since a tab's title is seen in window lists, previews and the
 * browser's history. With this screen's "mark the tab" off, the title and the
 * icon are left alone.
 */

export const ALERT_ICON = './favicon-alert.svg';
const ALTERNATE_MS = 1_000;

/** "(!) 1 alert", "(!) 2 alerts". */
export function titleMark(count: number): string {
  return `(!) ${count} ${count === 1 ? 'alert' : 'alerts'}`;
}

export interface AttentionApis {
  document: Pick<Document, 'visibilityState' | 'addEventListener' | 'removeEventListener' | 'querySelector'>;
  /** Whether the person asked for less motion, read each time it matters. */
  reducedMotion: () => boolean;
  /** The one writer of the window title (`app/Header/pageHeader.ts`). */
  setMark: (text: string | null, options?: { alone?: boolean }) => void;
}

export interface Attention {
  /** How many alerts ring here, and whether this screen marks the tab. */
  update(count: number, enabled: boolean): void;
  dispose(): void;
}

export function createAttention(apis: AttentionApis): Attention {
  const link = apis.document.querySelector<HTMLLinkElement>('link[rel~="icon"]');
  const ownIcon = link?.getAttribute('href') ?? '';
  let count = 0;
  let enabled = false;
  let timer: ReturnType<typeof setInterval> | undefined;

  const alternate = () => {
    let marked = false;
    const turn = () => {
      marked = !marked;
      apis.setMark(marked ? titleMark(count) : null, { alone: true });
    };
    turn();
    timer = setInterval(turn, ALTERNATE_MS);
  };

  const apply = () => {
    clearInterval(timer);
    const active = enabled && count > 0 && apis.document.visibilityState === 'hidden';
    link?.setAttribute('href', active ? ALERT_ICON : ownIcon);
    if (!active) apis.setMark(null);
    else if (apis.reducedMotion()) apis.setMark(titleMark(count));
    else alternate();
  };

  const set = (nextCount: number, nextEnabled: boolean) => {
    // The screen looks at everything every second; only a change starts the title over.
    if (nextCount === count && nextEnabled === enabled) return;
    count = nextCount;
    enabled = nextEnabled;
    apply();
  };

  apis.document.addEventListener('visibilitychange', apply);

  return {
    update: set,
    dispose() {
      apis.document.removeEventListener('visibilitychange', apply);
      set(0, false);
    },
  };
}
