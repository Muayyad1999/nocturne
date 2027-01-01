/**
 * What a reservation is about to take, and why not one of the others.
 *
 * Whoever gives a printer a fixed address is best served by one that no DHCP
 * server ever gives to a laptop. The engine looks for one of those, and this
 * says which it is and what was passed over on the way. An address that
 * somebody typed is theirs to take, and is told apart when it is handed out.
 */

import { Skeleton } from '@/design/Skeleton';
import { formatCount } from '@/lib/format';
import { nextAddressSummary, rangeText, skippedLines } from './addresses';
import { inside, rangesText } from './block-facts';
import { useNextAddress } from './data';
import styles from './Dialogs.module.css';
import { DhcpNotRead, NotRead } from './NotRead';

export interface ReservePreviewProps {
  prefixId: string;
  count: number;
  /** What somebody typed: `""` takes the first one that is free. */
  ip: string;
}

export function ReservePreview({ prefixId, count, ip }: ReservePreviewProps) {
  const next = useNextAddress({
    prefix_id: prefixId,
    count,
    ...(count > 1 ? { together: true } : {}),
  });
  if (next.isError) return <p className={styles.error}>{next.error.message}</p>;
  const answer = next.data;
  if (answer === undefined) return ip === '' ? <Skeleton width={260} /> : null;

  if (ip !== '') {
    if (!inside(answer.handed_out, ip)) return null;
    return (
      <p className={styles.correction} role="note">
        {ip} is handed out by DHCP as well ({rangesText(answer.handed_out)}). It can be reserved
        here; the server has to leave it out of its range, or it gives it to somebody else.
      </p>
    );
  }

  const first = answer.addresses[0];
  const last = answer.addresses[answer.addresses.length - 1];
  const skipped = skippedLines(answer).filter((line) => line.label !== 'handed out by DHCP');
  return (
    <section className={styles.form} aria-label="What will be reserved">
      <p className={styles.note}>
        {first === undefined || last === undefined ? (
          nextAddressSummary(answer)
        ) : (
          <>
            It will be <span className={styles.address}>{rangeText(first, last)}</span>.
          </>
        )}
      </p>
      {answer.handed_out.length > 0 && (
        <p className={styles.quiet}>
          Not {rangesText(answer.handed_out)}: DHCP hands those out, and would give a fixed address
          to somebody else as well.
        </p>
      )}
      {skipped.length > 0 && (
        <p className={styles.quiet}>
          Passed over as well:{' '}
          {skipped.map((line) => `${formatCount(line.count)} ${line.label}`).join(', ')}.
        </p>
      )}
      <DhcpNotRead rows={answer.dhcp_not_read} />
      <NotRead rows={answer.not_read} title="One of these may still be spoken for:" />
    </section>
  );
}
