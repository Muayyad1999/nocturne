/**
 * System notifications in a browser (`docs/dev/spec-local-alerts.md`, "What
 * the screen shows"). They come from the tab that plays, only where the
 * channel asks (`away`: the page hidden or the window not focused; `always`),
 * only once this screen has asked for and been granted permission — from a
 * button in its settings, never on load — and only in a secure context. One
 * per alert, tagged with the alert's id so a second tab cannot add another;
 * `requireInteraction` for critical; in the words of `notificationWords`; a
 * click brings the window forward and opens the alert. A site that loses its
 * uplink raises hundreds at once, and a critical one stays up until somebody
 * closes it: after the first three the rest are one count, until ten seconds
 * have passed without another.
 *
 * One closes by itself once its alert is acknowledged or over — and the count
 * once all that it counted are — because a critical one would otherwise go on
 * asking everybody who comes to the desk for something that is in hand. Only
 * the page that showed it can close it: one from before the page was loaded
 * again stays until a person does.
 *
 * In the desktop application the page never touches `Notification`: the
 * notification plugin puts a stand-in there whose commands the page is not
 * granted (and whose `permission` reads "granted" on Windows). The shell
 * shows the desktop's notifications itself.
 */

import type { Alert } from '@/api/types/monitor';
import type { ScreenChannel } from './decide';
import { severityRank } from './severity';
import { notificationWords, testNotificationWords } from './speech';
import type { ThisScreenPrefs } from './types';

export interface NotifyApis {
  /** Read each time one may be shown: a person gives and takes the permission in the browser's own settings. */
  Notification: () => typeof Notification | undefined;
  /** HTTPS, `localhost` or `127.0.0.1`: plain HTTP on a network gets no notifications. */
  secure: () => boolean;
  hidden: () => boolean;
  focused: () => boolean;
  /** Brings the window forward and opens the alert (Monitoring → Alerts, its drawer). */
  open: (alertId: string | null) => void;
}

type Asked = Pick<ThisScreenPrefs, 'browser_notifications'>;

export interface BrowserNotifier {
  /**
   * `silent` where this screen's mute or the channel's quiet hours hold the
   * alert's sound back: the operating system adds a sound of its own to a
   * notification, and quiet hours that ping are not quiet.
   */
  firing(alert: Alert, channel: ScreenChannel, prefs: Asked, silent: boolean): void;
  /** The alert was acknowledged, or is over: nothing of it is asked for any more. */
  over(alertId: string): void;
  test(channel: ScreenChannel, prefs: Asked, silent: boolean): void;
  /** Somebody changed this screen's settings: a count still to come is silent, or does not come, like anything else. */
  settings(prefs: Asked, silent: boolean): void;
  dispose(): void;
}

/**
 * The page's notifier: none in the desktop — which is decided here, before
 * anything reads `Notification` — and in a browser one over its own APIs.
 */
export function pageNotifier(desktop: boolean, open: (alertId: string | null) => void): BrowserNotifier | null {
  if (desktop) return null;
  return createBrowserNotifier({
    Notification: () => (globalThis as { Notification?: typeof Notification }).Notification,
    secure: () => globalThis.isSecureContext === true,
    hidden: () => document.visibilityState === 'hidden',
    focused: () => document.hasFocus(),
    open,
  });
}

/** This many alerts are notified one by one; more that come before a gap of {@link GAP_MS} has passed are counted. */
const ONE_BY_ONE = 3;
/** As long as the desktop shell's gap. */
export const GAP_MS = 10_000;

const NO_MORE = { news: false, critical: false, loud: false, always: false };

/** What is counted, in the desktop shell's words: "1 more alert needs attention", "397 more alerts need attention". */
function moreAlerts(count: number): string {
  return count === 1 ? '1 more alert needs attention' : `${count} more alerts need attention`;
}

export function createBrowserNotifier(apis: NotifyApis): BrowserNotifier {
  /** The ranks of the alerts shown one by one since the gap began. */
  let shown: number[] = [];
  /** What came on top since a gap last passed without one; `news` since the count was last shown. */
  let more = { ...NO_MORE, ids: new Set<string>() };
  /** The notifications of single alerts that are still up, by alert. */
  const single = new Map<string, Notification>();
  /** The count that is up, and what it counts: `more.ids` itself until the gap passes, so what joins that joins this. */
  let count: { notification: Notification; ids: Set<string>; critical: boolean } | null = null;
  let recount: ReturnType<typeof setTimeout> | undefined;
  let gap: ReturnType<typeof setTimeout> | undefined;
  /** As this screen has it now, for the count that comes seconds after its alerts. */
  let asked: Asked = { browser_notifications: false };

  const away = () => apis.hidden() || !apis.focused();

  const startGap = () => {
    gap ??= setTimeout(() => {
      gap = undefined;
      if (!more.news) {
        shown = [];
        more = { ...NO_MORE, ids: new Set() };
        return;
      }
      more = { ...more, news: false };
      // The storm goes on: one count every ten seconds, in the place of the
      // one before — and none for somebody who is back at the window.
      if (more.ids.size > 0 && (more.always || away())) showCount(more.ids, !more.loud, more.critical);
      startGap();
    }, GAP_MS);
  };

  const showCount = (ids: Set<string>, silent: boolean, critical: boolean) => {
    const notification = show(asked, null, { title: 'Nocturne', body: moreAlerts(ids.size) }, silent, { tag: 'more', requireInteraction: critical });
    if (!notification) return;
    count = { notification, ids, critical };
    // Closed by a person, it does not come back with a smaller number. The
    // one it took the place of closes too, and is not the one that is up.
    notification.onclose = () => {
      if (count?.notification === notification) count = null;
    };
  };

  /** Shows one, where this screen has asked for them and the browser lets it. */
  const show = (
    prefs: Asked,
    alertId: string | null,
    words: { title: string; body: string },
    silent: boolean,
    options: NotificationOptions,
  ): Notification | null => {
    if (!prefs.browser_notifications || !apis.secure()) return null;
    const NotificationApi = apis.Notification();
    if (NotificationApi?.permission !== 'granted') return null;
    try {
      // `silent: null` leaves it to the device's own settings; `false` would be asking for a sound.
      const notification = new NotificationApi(words.title, { body: words.body, silent: silent || null, ...options });
      notification.onclick = () => {
        apis.open(alertId);
        notification.close();
      };
      return notification;
    } catch {
      // A browser that allows notifications only from a service worker
      // (Chrome on Android) refuses the constructor; the strip still shows it.
      return null;
    }
  };

  return {
    firing(alert, { screen }, prefs, silent) {
      const setting = screen.system_notification;
      if (setting === 'never' || (setting === 'away' && !away())) return;
      if (!prefs.browser_notifications) return;
      asked = prefs;
      startGap();
      const critical = alert.severity === 'critical';
      const rank = severityRank(alert.severity);
      // One worse than all of them is told by itself: after three access
      // points the core switch must not be "1 more alert".
      if (shown.length >= ONE_BY_ONE && shown.some((other) => other <= rank)) {
        more.ids.add(alert.id);
        more = { ids: more.ids, news: true, critical: more.critical || critical, loud: more.loud || !silent, always: more.always || setting === 'always' };
        return;
      }
      shown.push(rank);
      // An alert announced again: one put in the place of another with its
      // tag is changed without a sound and without coming up.
      single.get(alert.id)?.close();
      const notification = show(prefs, alert.id, notificationWords(alert, screen), silent, { tag: alert.id, requireInteraction: critical });
      if (!notification) return;
      single.set(alert.id, notification);
      notification.onclose = () => {
        if (single.get(alert.id) === notification) single.delete(alert.id);
      };
    },
    over(alertId) {
      const own = single.get(alertId);
      single.delete(alertId);
      own?.close();
      const gathered = more.ids.delete(alertId);
      if (!count) return;
      const counted = count.ids === more.ids ? gathered : count.ids.delete(alertId);
      if (count.ids.size === 0) {
        const { notification } = count;
        count = null;
        notification.close();
      } else if (counted) {
        // The number goes down in silence, and not once for each of hundreds.
        recount ??= setTimeout(() => {
          recount = undefined;
          if (count) showCount(count.ids, true, count.critical);
        }, GAP_MS);
      }
    },
    test(channel, prefs, silent) {
      // Shown with the window in front too: whoever pressed Test is usually looking at it.
      if (channel.screen.system_notification === 'never') return;
      show(prefs, null, testNotificationWords(channel.name), silent, { tag: `test:${channel.id}` });
    },
    settings(prefs, silent) {
      asked = prefs;
      if (silent) more = { ...more, loud: false };
    },
    dispose() {
      clearTimeout(gap);
      clearTimeout(recount);
    },
  };
}
