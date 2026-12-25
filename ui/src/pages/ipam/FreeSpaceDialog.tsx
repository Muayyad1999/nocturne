/**
 * Free space in a block: where the next child subnet would fit, and which
 * addresses the engine would hand out.
 *
 * Neither answer creates anything, and neither is a fact. `ipam.next_address`
 * returns a `basis` — what the answer rests on — and a breakdown of what it
 * skipped, and both are on screen: an address nothing has answered on is
 * "not seen", which is not the same as "yours to use". The suggestion is
 * therefore offered as a suggestion: with a ping beside it, for whoever wants
 * to know better, and with the devices whose configuration nobody could ask.
 */

import { Check, Copy } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router';
import type { NextAddresses, PrefixRow } from '@/api/types/ipam';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { copyText } from '@/lib/clipboard';
import { formatCount } from '@/lib/format';
import { nextAddressSummary, rangeText, skippedLines } from './addresses';
import { useNextAddress, useNextPrefix } from './data';
import styles from './Dialogs.module.css';
import { devicePath } from './HolderCard';
import type { PingSource } from './ping';
import { PingIt } from './PingIt';
import { groupByReason } from './reread';

export interface FreeSpaceDialogProps {
  /** The block it is about; null keeps the dialog closed. */
  prefix: PrefixRow | null;
  /** Where a suggested address can be pinged from. */
  pingFrom: readonly PingSource[];
  onClose: () => void;
  /** Takes the suggested child block to the "add a block" form. */
  onUsePrefix: (cidr: string) => void;
  /** Takes suggested addresses to the reservation form: from this one, so many. */
  onReserve: (ip: string, count: number) => void;
}

export function FreeSpaceDialog(props: FreeSpaceDialogProps) {
  const { prefix, onClose } = props;
  return (
    <Dialog
      open={prefix !== null}
      onClose={onClose}
      size="md"
      title={prefix ? `Free space in ${prefix.cidr}` : 'Free space'}
      description="Nothing here is created or assigned. Both answers say what they rest on."
      footer={
        <Button variant="secondary" onClick={onClose}>
          Close
        </Button>
      }
    >
      {/* Mounted with the block it is about, so that it starts from that
          block's own length and never from what was asked about another. */}
      {prefix && <FreeSpace key={prefix.id} {...props} prefix={prefix} />}
    </Dialog>
  );
}

function FreeSpace({
  prefix,
  pingFrom,
  onUsePrefix,
  onReserve,
}: FreeSpaceDialogProps & { prefix: PrefixRow }) {
  return (
    <div className={styles.form}>
      <NextBlock prefix={prefix} onUsePrefix={onUsePrefix} />
      <hr className={styles.rule} />
      <NextFree prefix={prefix} pingFrom={pingFrom} onReserve={onReserve} />
    </div>
  );
}

/** Copies a text and says for a moment that it did. */
function useCopy(): [boolean, (text: string) => void] {
  const [copied, setCopied] = useState(false);
  const copy = async (text: string) => {
    if (await copyText(text)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1_500);
    } else {
      toast.error('This browser would not let Nocturne write to the clipboard');
    }
  };
  return [copied, (text) => void copy(text)];
}

function NextBlock({
  prefix,
  onUsePrefix,
}: {
  prefix: PrefixRow;
  onUsePrefix: (cidr: string) => void;
}) {
  const most = prefix.cidr.includes(':') ? 128 : 32;
  const own = Number(prefix.cidr.split('/')[1] ?? most);
  const [length, setLength] = useState(String(Math.min(own + 1, most)));
  const [copied, copy] = useCopy();
  const asked = Number(length);
  const valid = Number.isInteger(asked) && asked >= 1 && asked <= most;
  const next = useNextPrefix(valid ? { parent_id: prefix.id, len: asked } : null);

  return (
    <section className={styles.form} aria-label="The next free child block">
      <Field
        label="Next free child block of length"
        hint="Nothing is created."
        error={valid ? undefined : `A length is a number from 1 to ${most}.`}
      >
        <Input
          mono
          type="number"
          min={1}
          max={most}
          value={length}
          onChange={(event) => setLength(event.target.value)}
        />
      </Field>

      {next.isError ? (
        <p className={styles.error}>{next.error.message}</p>
      ) : next.data ? (
        <>
          <div className={styles.answer}>
            {next.data.cidr === null ? (
              <p className={styles.note}>
                Nothing of that size fits inside {next.data.parent} any more.
              </p>
            ) : (
              <>
                <span className={styles.answerValue}>{next.data.cidr}</span>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => onUsePrefix(next.data.cidr ?? '')}
                >
                  Document it
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={copied ? Check : Copy}
                  onClick={() => copy(next.data.cidr ?? '')}
                >
                  Copy
                </Button>
              </>
            )}
          </div>
          <p className={styles.quiet}>{next.data.note}</p>
          {next.data.free_space.length > 0 && (
            <p className={styles.quiet}>
              Free child space: {next.data.free_space.slice(0, 10).join(', ')}
              {next.data.free_space.length > 10 &&
                ` and ${formatCount(next.data.free_space.length - 10)} more`}
            </p>
          )}
        </>
      ) : valid ? (
        <Skeleton width={220} />
      ) : null}
    </section>
  );
}

/** What can be asked for at once, and what is asked for when nobody types. */
const MOST = 64;
const COUNT = '3';

function NextFree({
  prefix,
  pingFrom,
  onReserve,
}: {
  prefix: PrefixRow;
  pingFrom: readonly PingSource[];
  onReserve: (ip: string, count: number) => void;
}) {
  const [count, setCount] = useState(COUNT);
  const [skip, setSkip] = useState('');
  const [together, setTogether] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const [copied, copy] = useCopy();

  const wanted = Number(count);
  const skipped = skip.trim() === '' ? 0 : Number(skip);
  const countValid = Number.isInteger(wanted) && wanted >= 1 && wanted <= MOST;
  const skipValid = Number.isInteger(skipped) && skipped >= 0;
  const next = useNextAddress(
    countValid && skipValid
      ? {
          prefix_id: prefix.id,
          count: wanted,
          ...(skipped > 0 ? { skip_first: skipped } : {}),
          ...(together && wanted > 1 ? { together: true } : {}),
        }
      : null,
  );
  const answer = next.data;
  const source = pingFrom.find((candidate) => candidate.value === chosen) ?? pingFrom[0];
  const first = answer?.addresses[0];

  return (
    <section className={styles.form} aria-label="Free addresses">
      <div className={styles.pair}>
        <Field
          label="Free addresses to suggest"
          error={countValid ? undefined : `A number from 1 to ${MOST}.`}
        >
          <Input
            mono
            type="number"
            min={1}
            max={MOST}
            value={count}
            onChange={(event) => setCount(event.target.value)}
          />
        </Field>
        <Field
          label="Not among the first"
          hint="Where the bottom of a block is kept for routers."
          error={skipValid ? undefined : 'A whole number.'}
        >
          <Input
            mono
            type="number"
            min={0}
            placeholder="0"
            value={skip}
            onChange={(event) => setSkip(event.target.value)}
          />
        </Field>
      </div>
      <Checkbox
        checked={together}
        disabled={wanted < 2}
        onChange={(event) => setTogether(event.target.checked)}
      >
        Side by side
      </Checkbox>

      {next.isError ? (
        <p className={styles.error}>{next.error.message}</p>
      ) : answer ? (
        <>
          <p className={styles.note}>{nextAddressSummary(answer)}</p>
          {answer.addresses.length > 0 && (
            <>
              {pingFrom.length > 1 && source && (
                <label className={styles.pingFrom}>
                  Ping from
                  <Select
                    size="sm"
                    value={source.value}
                    options={pingFrom}
                    onChange={(event) => setChosen(event.target.value)}
                  />
                </label>
              )}
              <ul className={styles.suggested} aria-label="Suggested addresses">
                {answer.addresses.map((ip) => (
                  <li key={`${ip} ${source?.value ?? ''}`}>
                    <span className={styles.address}>{ip}</span>
                    <PingIt ip={ip} sources={source ? [source] : []} />
                  </li>
                ))}
              </ul>
              <div className={styles.answer}>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() =>
                    onReserve(first ?? '', together ? answer.addresses.length : 1)
                  }
                >
                  {together && answer.addresses.length > 1
                    ? `Reserve these ${formatCount(answer.addresses.length)}…`
                    : `Reserve ${first ?? ''}…`}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={copied ? Check : Copy}
                  onClick={() => copy(answer.addresses.join('\n'))}
                >
                  Copy {answer.addresses.length === 1 ? 'it' : 'them'}
                </Button>
              </div>
            </>
          )}
          <Basis answer={answer} />
        </>
      ) : countValid && skipValid ? (
        <Skeleton width={260} />
      ) : null}
    </section>
  );
}

/** What the answer rests on, what it passed over, and what it cannot know. */
function Basis({ answer }: { answer: NextAddresses }) {
  const skipped = skippedLines(answer);
  return (
    <>
      {/* The engine's own sentence, and how old its newest table is. */}
      <p className={styles.basis}>
        {answer.basis}
        {answer.seen_until !== null && (
          <>
            . The newest table was read <TimeAgo at={answer.seen_until} />
          </>
        )}
      </p>
      {answer.not_read.length > 0 && (
        <div className={styles.warnings}>
          <p className={styles.warningsTitle}>One of these may still be spoken for:</p>
          <ul>
            {groupByReason(answer.not_read).map(({ reason, devices }) => (
              <li key={reason}>
                {devices.map(({ id, name }, index) => (
                  <span key={id}>
                    {index > 0 && ', '}
                    <Link to={devicePath(id)}>{name}</Link>
                  </span>
                ))}
                : {reason}
              </li>
            ))}
          </ul>
        </div>
      )}
      {skipped.length === 0 ? (
        <p className={styles.quiet}>Nothing in this block had to be skipped.</p>
      ) : (
        <>
          <p className={styles.quiet}>Passed over:</p>
          <ul className={styles.skipped}>
            {skipped.map((line) => (
              <li key={line.label}>
                <span>{line.label}</span>
                <span className={styles.skippedCount}>{formatCount(line.count)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
      {answer.taken.length > 0 && (
        <ul className={styles.claims} aria-label="Spoken for by a configuration">
          {answer.taken.map((claim) => (
            <li key={`${claim.why}-${claim.first}-${claim.device_id ?? ''}`}>
              <span className={styles.mono}>{rangeText(claim.first, claim.last)}</span> {claim.says}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
