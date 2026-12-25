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
  let count = 0;
  let enabled = false;
  let marked = false;
  let originalIcon: string | null = null;
  let timer: ReturnType<typeof setInterval> | undefined;
  let frame = 0;

  const icon = () => apis.document.querySelector<HTMLLinkElement>('link[rel~="icon"]');

  const unmark = () => {
    clearInterval(timer);
    timer = undefined;
    if (!marked) return;
    marked = false;
    apis.setMark(null);
    const link = icon();
    if (link && originalIcon !== null) link.setAttribute('href', originalIcon);
    originalIcon = null;
  };

  const apply = () => {
    const active = enabled && count > 0 && apis.document.visibilityState === 'hidden';
    if (!active) {
      unmark();
      return;
    }
    const link = icon();
    if (!marked && link) originalIcon = link.getAttribute('href');
    marked = true;
    link?.setAttribute('href', ALERT_ICON);
    if (apis.reducedMotion()) {
      clearInterval(timer);
      timer = undefined;
      apis.setMark(titleMark(count));
      return;
    }
    show();
    timer ??= setInterval(() => {
      frame += 1;
      show();
    }, ALTERNATE_MS);
  };

  // Reads the count when it runs, so a timer started for two alerts says three once there are.
  function show() {
    if (frame % 2 === 0) apis.setMark(titleMark(count), { alone: true });
    else apis.setMark(null);
  }

  const onVisibility = () => {
    frame = 0;
    apply();
  };
  apis.document.addEventListener('visibilitychange', onVisibility);

  return {
    update(nextCount, nextEnabled) {
      if (nextCount === count && nextEnabled === enabled) return;
      count = nextCount;
      enabled = nextEnabled;
      apply();
    },
    dispose() {
      apis.document.removeEventListener('visibilitychange', onVisibility);
      unmark();
    },
  };
}
