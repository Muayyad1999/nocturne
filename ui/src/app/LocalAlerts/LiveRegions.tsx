/**
 * Each new strip line, said to this screen's own screen reader
 * (`docs/dev/spec-local-alerts.md`, "Accessibility"): two live regions,
 * rendered once and empty, assertive for critical and high and polite
 * otherwise, each `aria-atomic`.
 *
 * They are rendered through `Portal`, outside the application's root, which a
 * dialog makes inert: an announcement does not wait for a dialog to close.
 * They carry `aria-live` and no `role`: end-to-end specs look for a page's own
 * errors with `getByRole('alert')` across the whole page, and a second
 * element with that role would break them. They say what the strip shows —
 * severity, title, device — and never the detail.
 *
 * What was said is taken out again soon after: a live region is also text on
 * the page, and somebody reading to its end would find "Critical alert: Core
 * switch is not answering" there hours after it was put right.
 */

import { useEffect, useState } from 'react';
import { useConnection } from '@/api/connection';
import { Portal } from '@/design/overlay/Portal';
import { useStrip } from './runtime';
import { NOT_CONNECTED } from './statusItem';

/** How long an announcement stays in its region: ample for a screen reader to take it, which it does when it appears. */
export const SAID_MS = 10_000;

/** How long a connection that stood must be gone before that is said: a laptop opened again is back sooner. */
export const LOST_MS = 30_000;

/**
 * Says that no alert can arrive, and that they can again. The status bar shows
 * it at once; somebody who cannot see that learns it here, or not at all.
 */
function useConnectionWords(): string | null {
  const online = useConnection((connection) => connection.state === 'online');
  const [words, setWords] = useState<string | null>(null);
  const [stood, setStood] = useState(false);
  if (online && !stood) setStood(true);

  useEffect(() => {
    if (!stood) return;
    if (online) {
      setWords((said) => (said === NOT_CONNECTED ? 'Connected again: alerts arrive' : null));
      return;
    }
    const timer = setTimeout(() => setWords(NOT_CONNECTED), LOST_MS);
    return () => clearTimeout(timer);
  }, [online, stood]);

  return words;
}

/** Something to say, for as long as it is news. */
function Said({ text }: { text: string }) {
  const [over, setOver] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setOver(true), SAID_MS);
    return () => clearTimeout(timer);
  }, []);
  return over ? null : <span>{text}</span>;
}

export function LiveRegions() {
  const announcement = useStrip((state) => state.announcement);
  const connection = useConnectionWords();
  // A new key replaces the node, so the same words said twice are said twice.
  const said = (assertive: boolean) =>
    announcement && announcement.assertive === assertive ? <Said key={announcement.id} text={announcement.text} /> : null;
  return (
    <Portal>
      <div className="visually-hidden" aria-live="assertive" aria-atomic="true">
        {said(true)}
      </div>
      <div className="visually-hidden" aria-live="polite" aria-atomic="true">
        {said(false)}
        {connection && <Said key={connection} text={connection} />}
      </div>
    </Portal>
  );
}
