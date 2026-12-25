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
 */

import { Portal } from '@/design/overlay/Portal';
import { useStrip } from './runtime';

export function LiveRegions() {
  const announcement = useStrip((state) => state.announcement);
  // A new key replaces the node, so the same words said twice are said twice.
  const said = (assertive: boolean) =>
    announcement && announcement.assertive === assertive ? <span key={announcement.id}>{announcement.text}</span> : null;
  return (
    <Portal>
      <div className="visually-hidden" aria-live="assertive" aria-atomic="true" data-local-alerts="assertive">
        {said(true)}
      </div>
      <div className="visually-hidden" aria-live="polite" aria-atomic="true" data-local-alerts="polite">
        {said(false)}
      </div>
    </Portal>
  );
}
