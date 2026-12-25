/**
 * Who had an address, and who had it at one moment.
 *
 * This is the question after every abuse notice and every "it worked
 * yesterday": not who has 10.10.10.102 now, but who had it on the 24th at
 * 14:20. The answer to that has five shapes, and the one people forget is the
 * last but one: nobody was looking. A table that was not read that afternoon
 * proves nothing about that afternoon, and the sentence says so.
 */

import { CalendarSearch } from 'lucide-react';
import { useState } from 'react';
import type { AddressHistory as History, Moment } from '@/api/types/ipam';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { formatCount } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import { useNow } from '@/lib/useNow';
import styles from './AddressHistory.module.css';
import { useAddressAt, useAddressHistory, type AddressKey } from './data';
import { HolderCard } from './HolderCard';
import {
  beforeText,
  cutText,
  fromLocalInput,
  gapText,
  holdersBefore,
  keptText,
  momentWords,
  readByText,
  toLocalInput,
} from './history';
import { useNowFor } from './useNowFor';

/** What fits beside the rest of the drawer; the others are one press away. */
const FIRST = 4;

export interface AddressHistoryProps {
  address: AddressKey;
  inLab: boolean;
  onFindMac: (mac: string) => void;
}

/** Those who had it before. Who has it now stands on its own, further up. */
export function AddressHistory({ address, inLab, onFindMac }: AddressHistoryProps) {
  const history = useAddressHistory(address);

  if (history.isError && !history.data) {
    return (
      <ErrorState
        title="Who had it could not be read"
        error={history.error}
        onRetry={() => void history.refetch()}
        size="compact"
      />
    );
  }
  if (!history.data) return <Skeleton shape="block" height={96} />;

  return (
    <div className={styles.history}>
      <Before history={history.data} inLab={inLab} onFindMac={onFindMac} />
      <AskWhen address={address} inLab={inLab} onFindMac={onFindMac} />
      <ReadBy history={history.data} />
    </div>
  );
}

function Before({
  history,
  inLab,
  onFindMac,
}: {
  history: History;
  inLab: boolean;
  onFindMac: (mac: string) => void;
}) {
  const [all, setAll] = useState(false);
  const holders = holdersBefore(history);
  const { before } = history;

  if (holders.length === 0 && before === null) {
    return (
      <p className={styles.quiet}>
        {history.kept_since === null
          ? keptText(history)
          : `Nobody else, in any table that was read. ${keptText(history)}`}
      </p>
    );
  }

  const shown = all ? holders : holders.slice(0, FIRST);
  const hidden = holders.length - shown.length;
  const cut = cutText(history);
  return (
    <>
      <ol className={styles.list} aria-label="Everybody who had it before, newest first">
        {shown.map((holder) => (
          <li key={`${holder.mac ?? holder.device_id ?? holder.name ?? ''}-${holder.first_seen}`}>
            <HolderCard holder={holder} inLab={inLab} onFindMac={onFindMac} />
          </li>
        ))}
        {before !== null && hidden === 0 && <li className={styles.before}>{beforeText(before)}</li>}
      </ol>
      {hidden > 0 && (
        <Button size="sm" variant="ghost" className={styles.more} onClick={() => setAll(true)}>
          {`Show ${formatCount(hidden)} earlier ${hidden === 1 ? 'one' : 'ones'}`}
        </Button>
      )}
      {hidden === 0 && cut !== null && <p className={styles.quiet}>{cut}</p>}
      <p className={styles.quiet}>{keptText(history)}</p>
    </>
  );
}

/** "Who had it on 24 December at 14:20?" */
function AskWhen({ address, inLab, onFindMac }: AddressHistoryProps) {
  const [text, setText] = useState('');
  const [at, setAt] = useState<number | null>(null);
  const typed = fromLocalInput(text);
  const answer = useAddressAt(address, at);
  const moment = answer.data?.at ?? null;
  const now = useNow(60_000);

  return (
    <form
      className={styles.ask}
      // The engine says what is wrong with a moment, in this application's words.
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (typed !== null) setAt(typed);
      }}
    >
      <Field
        label="On this day, at this time"
        error={answer.error?.code === 'invalid' ? answer.error.message : undefined}
      >
        <Input
          type="datetime-local"
          size="sm"
          max={toLocalInput(now)}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setAt(null);
          }}
        />
      </Field>
      <Button
        type="submit"
        size="sm"
        variant="secondary"
        icon={CalendarSearch}
        disabled={typed === null}
        loading={at !== null && answer.isFetching}
      >
        Who had it then?
      </Button>
      <div className={styles.answer} aria-live="polite">
        {at !== null && moment !== null && (
          <Answer moment={moment} inLab={inLab} onFindMac={onFindMac} />
        )}
        {at !== null && answer.error && answer.error.code !== 'invalid' && (
          <ErrorState
            title="That moment could not be looked up"
            error={answer.error}
            onRetry={() => void answer.refetch()}
            size="compact"
          />
        )}
      </div>
    </form>
  );
}

function Answer({
  moment,
  inLab,
  onFindMac,
}: {
  moment: Moment;
  inLab: boolean;
  onFindMac: (mac: string) => void;
}) {
  const words = momentWords(moment);
  const gap = moment.state === 'nobody_looking' ? gapText(moment) : null;
  return (
    <>
      <p className={styles.verdict}>
        <Badge tone={words.tone} variant="soft">
          {words.title}
        </Badge>
        <span>{formatDateTime(moment.at)}</span>
      </p>
      <p className={styles.detail}>{moment.detail}</p>
      {gap !== null && <p className={styles.detail}>{gap}</p>}
      {moment.holders.map((holder) => (
        <HolderCard
          key={`${holder.mac ?? holder.device_id ?? ''}-${holder.first_seen}`}
          holder={holder}
          inLab={inLab}
          onFindMac={onFindMac}
        />
      ))}
    </>
  );
}

/** Whose tables the list rests on. */
function ReadBy({ history }: { history: History }) {
  const newest = history.read_by.reduce((latest, reader) => Math.max(latest, reader.last), 0);
  const now = useNowFor(newest);
  const readers = readByText(history, now);
  if (readers.length === 0) return null;
  return (
    <details className={styles.readBy}>
      <summary>Whose tables this comes from</summary>
      <ul>
        {readers.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </details>
  );
}
