/**
 * System notifications in a browser (`docs/dev/spec-local-alerts.md`, "What
 * the screen shows"). They come from the tab that plays, only where the
 * channel asks (`away`: the page hidden or the window not focused; `always`),
 * only once this screen has asked for and been granted permission — from a
 * button in its settings, never on load — and only in a secure context. One
 * per alert, tagged with the alert's id so a second tab cannot add another;
 * `requireInteraction` for critical; in the words of `notificationWords`; a
 * click brings the window forward and opens the alert.
 *
 * In the desktop application the page never touches `Notification`: the
 * notification plugin puts a stand-in there whose commands the page is not
 * granted (and whose `permission` reads "granted" on Windows). The shell
 * shows the desktop's notifications itself.
 */

import type { Alert } from '@/api/types/monitor';
import type { ScreenChannel } from './decide';
import { notificationWords, testNotificationWords } from './speech';
import type { ThisScreenPrefs } from './types';

export interface NotifyApis {
  desktop: boolean;
  /** Read only when a notification may be shown, so the desktop page never reads it. */
  Notification: () => typeof Notification | undefined;
  /** HTTPS, `localhost` or `127.0.0.1`: plain HTTP on a network gets no notifications. */
  secure: () => boolean;
  hidden: () => boolean;
  focused: () => boolean;
  /** Brings the window forward and opens the alert (Monitoring → Alerts, its drawer). */
  open: (alertId: string | null) => void;
}

export interface BrowserNotifier {
  /**
   * `silent` where this screen's mute or the channel's quiet hours hold the
   * alert's sound back: the operating system adds a sound of its own to a
   * notification, and quiet hours that ping are not quiet.
   */
  firing(alert: Alert, channel: ScreenChannel, prefs: Pick<ThisScreenPrefs, 'browser_notifications'>, silent: boolean): void;
  test(channel: ScreenChannel, prefs: Pick<ThisScreenPrefs, 'browser_notifications'>, silent: boolean): void;
}

/**
 * The page's notifier: none in the desktop — which is decided here, before
 * anything reads `Notification` — and in a browser one over its own APIs.
 */
export function pageNotifier(desktop: boolean, open: (alertId: string | null) => void): BrowserNotifier | null {
  if (desktop) return null;
  return createBrowserNotifier({
    desktop,
    Notification: () => (globalThis as { Notification?: typeof Notification }).Notification,
    secure: () => globalThis.isSecureContext === true,
    hidden: () => document.visibilityState === 'hidden',
    focused: () => document.hasFocus(),
    open,
  });
}

export function createBrowserNotifier(apis: NotifyApis): BrowserNotifier {
  const shown = new Set<string>();

  const permitted = (prefs: Pick<ThisScreenPrefs, 'browser_notifications'>): typeof Notification | null => {
    if (apis.desktop || !prefs.browser_notifications || !apis.secure()) return null;
    const NotificationApi = apis.Notification();
    return NotificationApi && NotificationApi.permission === 'granted' ? NotificationApi : null;
  };

  const show = (NotificationApi: typeof Notification, title: string, options: NotificationOptions, alertId: string | null) => {
    try {
      const notification = new NotificationApi(title, options);
      notification.onclick = () => {
        apis.open(alertId);
        notification.close();
      };
    } catch {
      // A browser that allows notifications only from a service worker
      // (Chrome on Android) refuses the constructor; the strip still shows it.
    }
  };

  return {
    firing(alert, channel, prefs, silent) {
      if (apis.desktop || shown.has(alert.id)) return;
      const setting = channel.screen.system_notification;
      if (setting === 'never' || (setting === 'away' && !apis.hidden() && apis.focused())) return;
      const NotificationApi = permitted(prefs);
      if (!NotificationApi) return;
      shown.add(alert.id);
      const { title, body } = notificationWords(alert, channel.screen);
      show(NotificationApi, title, { body, tag: alert.id, requireInteraction: alert.severity === 'critical', silent: silent || null }, alert.id);
    },
    test(channel, prefs, silent) {
      // Shown with the window in front too: whoever pressed Test is usually looking at it.
      if (apis.desktop || channel.screen.system_notification === 'never') return;
      const NotificationApi = permitted(prefs);
      if (!NotificationApi) return;
      const { title, body } = testNotificationWords(channel.name);
      show(NotificationApi, title, { body, tag: `test:${channel.id}`, silent: silent || null }, null);
    },
  };
}
