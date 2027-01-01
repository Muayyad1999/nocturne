/**
 * `/places/review`: where the record and the network disagree, one line a
 * finding, settled with a letter: A takes what is seen, K keeps what is
 * written, I ignores for a while. What is only not written is no finding.
 */

import { CircleCheck, Eye, PenLine } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { Link, useSearchParams } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { Finding, ReviewParams, ReviewSummary, SettleParams } from '@/api/types/places/review';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm, Dialog } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Toolbar } from '@/design/Toolbar';
import { formatCount, plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { useVerbs } from '../keys/verbs';
import { SectionNav } from '../SectionNav';
import { refPath } from '../shared/doors';
import { listed } from '../shared/text';
import { useHeld } from '../shared/useHeld';
import { useAllRows } from '../shared/usePlaces';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import styles from './ReviewPage.module.css';
import { AT_ONCE, DO_WORDS, LEANS, nextAfter, wordLabel } from './words';

type Look = 'open' | 'proposed' | 'resting';
const LOOKS: readonly { value: Look; label: string }[] = [
  { value: 'open', label: 'Findings' },
  { value: 'proposed', label: 'Proposed' },
  { value: 'resting', label: 'Resting' },
];
const DAY_MS = 86_400_000;

export function ReviewPage() {
  usePageHeader({ title: 'Review', breadcrumbs: [{ label: 'Places', to: '/places' }] });
  const [params, setParams] = useSearchParams();
  const look: Look = LOOKS.find((one) => one.value === params.get('look'))?.value ?? 'open';
  const word = params.get('word');
  const asked: ReviewParams = {
    ...(word ? { words: [word] } : {}),
    ...(look === 'proposed' ? { proposals: true } : look === 'resting' ? { state: 'resting' } : {}),
  };
  const all = useAllRows<Finding>('review.list', [asked], { also: 'review.changed' });
  const summary = useRpc<ReviewSummary>('review.summary', {}, {
    enabled: useHasMethod('review.summary') === true,
    invalidateOn: ['review.changed', 'places.changed'],
  });
  const canSettle = useHasMethod('review.settle') === true;
  const held = useHeld(all.data ?? [], keyOf, `${look} ${word ?? ''}`);
  const rows = held.rows;
  const keys = useMemo(() => rows.map(keyOf), [rows]);

  const door = useDoor();
  const partRef = useRef<HTMLDivElement>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [ignoring, setIgnoring] = useState<readonly string[] | null>(null);
  const at = cursor !== null && keys.includes(cursor) ? cursor : (keys[0] ?? null);

  const say = (name: string, value: string | null) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (value === null) next.delete(name);
        else next.set(name, value);
        return next;
      },
      { replace: true },
    );

  /** The selected ones, or else the one the cursor is on. */
  const meant = () => {
    const many = keys.filter((key) => chosen.has(key));
    return many.length > 0 ? many : at === null ? [] : [at];
  };

  const settle = async (of: readonly string[], rest: Omit<SettleParams, 'keys'>) => {
    if (of.length === 0 || !canSettle) return;
    const title = DO_WORDS[rest.do](of.length);
    if (of.length > AT_ONCE) {
      const texts = rows.filter((row) => of.includes(row.key)).map((row) => row.text);
      const yes = await confirm({ title: `${title}?`, description: listed(texts, 6), confirmLabel: 'Do it' });
      if (!yes) return;
    }
    const next = nextAfter(keys, new Set(of), at);
    const outcome = await door.send('review.settle', { keys: [...of], ...rest } satisfies SettleParams, { title });
    if (outcome.is !== 'done') return;
    setChosen(new Set());
    setCursor(next);
  };

  const move = (by: number) => {
    const index = at === null ? 0 : keys.indexOf(at) + by;
    const next = keys[Math.min(keys.length - 1, Math.max(0, index))];
    if (next !== undefined) setCursor(next);
  };
  // The row the cursor is on has the focus, as long as the list has it.
  useEffect(() => {
    const list = partRef.current;
    if (!list || at === null || !list.contains(document.activeElement)) return;
    [...list.querySelectorAll<HTMLElement>('[data-row]')].find((row) => row.dataset.row === at)?.focus();
  }, [at]);

  useVerbs(
    canSettle
      ? [
          { key: 'a', label: 'Take what is seen', run: () => void settle(meant(), { do: 'take' }) },
          { key: 'k', label: 'Keep what is written', run: () => void settle(meant(), { do: 'keep' }) },
          { key: 'i', label: 'Ignore…', run: () => meant().length > 0 && setIgnoring(meant()) },
        ]
      : [],
    { part: partRef, rank: 1 },
  );

  const words = Object.entries(summary.data?.words ?? {}).filter(([, count]) => count > 0);
  return (
    <>
      <SectionNav />
      <Page>
        <div className={styles.review}>
          <Toolbar>
            <Select
              size="sm"
              className={styles.select}
              aria-label="Which ones"
              value={look}
              options={LOOKS}
              onChange={(event) => say('look', event.target.value === 'open' ? null : event.target.value)}
            />
            {look === 'open' &&
              words.map(([one, count]) => (
                <Button
                  key={one}
                  size="sm"
                  variant={word === one ? 'secondary' : 'ghost'}
                  aria-pressed={word === one}
                  onClick={() => say('word', word === one ? null : one)}
                >
                  {wordLabel(one)} {formatCount(count)}
                </Button>
              ))}
            {chosen.size > 0 && (
              <>
                <span role="status">{chosen.size} selected</span>
                <Button size="sm" onClick={() => void settle(meant(), { do: 'take' })}>
                  Take
                </Button>
                <Button size="sm" onClick={() => void settle(meant(), { do: 'keep' })}>
                  Keep
                </Button>
                <Button size="sm" onClick={() => setIgnoring(meant())}>
                  Ignore…
                </Button>
              </>
            )}
            {held.waiting > 0 && (
              <Button size="sm" variant="ghost" onClick={held.show}>
                {held.waiting} new
              </Button>
            )}
          </Toolbar>
          {all.isError && rows.length > 0 && (
            <p role="status" className={styles.stale}>
              The list could not be read again: {all.error.message}
            </p>
          )}
          {all.isError && rows.length === 0 ? (
            <ErrorState title="Review could not be read" error={all.error} onRetry={() => void all.refetch()} />
          ) : all.isPending ? (
            <Skeleton height={240} />
          ) : rows.length === 0 ? (
            <EmptyState
              size="compact"
              icon={CircleCheck}
              title={
                look === 'proposed'
                  ? 'Nothing is proposed'
                  : look === 'resting'
                    ? 'Nothing rests'
                    : word
                      ? 'None of this kind'
                      : 'Everything that can be compared agrees'
              }
              description={
                look === 'open' ? 'What is only not written yet is no finding: each place counts that for itself.' : undefined
              }
            />
          ) : (
            <div ref={partRef} {...held.busy}>
              <ul
                className={styles.rows}
                aria-label="Findings"
                onKeyDown={(event) => {
                  const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
                  if (by === 0) return;
                  event.preventDefault();
                  move(by);
                }}
              >
                {rows.map((row) => (
                  <li key={row.key} className={styles.row} data-at={row.key === at || undefined}>
                    <Checkbox
                      aria-label={`Select “${row.text}”`}
                      checked={chosen.has(row.key)}
                      onChange={() =>
                        setChosen((before) => {
                          const next = new Set(before);
                          if (!next.delete(row.key)) next.add(row.key);
                          return next;
                        })
                      }
                    />
                    <button
                      type="button"
                      className={styles.what}
                      data-row={row.key}
                      tabIndex={row.key === at ? 0 : -1}
                      aria-expanded={open === row.key}
                      onFocus={() => setCursor(row.key)}
                      onClick={() => setOpen(open === row.key ? null : row.key)}
                    >
                      <span>{row.text}</span>
                      <span className={styles.sides}>
                        <span>
                          <Icon icon={PenLine} size={12} label="Written" /> {row.written?.text ?? 'nothing written'}
                        </span>
                        <span>
                          <Icon icon={Eye} size={12} label="Seen" /> {row.seen?.text ?? 'nothing seen'}
                        </span>
                      </span>
                    </button>
                    {canSettle && (
                      <span className={styles.buttons}>
                        {look !== 'resting' && (
                          <>
                            <Button size="sm" onClick={() => void settle([row.key], { do: 'take' })}>
                              {row.offers[0]?.label ?? 'Take'}
                            </Button>
                            <Button size="sm" variant="ghost" onClick={() => void settle([row.key], { do: 'keep' })}>
                              Keep
                            </Button>
                          </>
                        )}
                      </span>
                    )}
                    {open === row.key && <Evidence row={row} onStory={(story) => void settle([row.key], { do: 'take', story })} />}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      </Page>
      {ignoring && (
        <IgnoreDialog
          count={ignoring.length}
          onClose={() => setIgnoring(null)}
          onIgnore={(why, days) => {
            setIgnoring(null);
            void settle(ignoring, { do: 'ignore', why, until: Date.now() + days * DAY_MS });
          }}
        />
      )}
    </>
  );
}

const keyOf = (row: Finding) => row.key;

/** Why it is said: since when, which is probably right, and the other ways out. */
function Evidence({ row, onStory }: { row: Finding; onStory: (story: number) => void }) {
  return (
    <div className={styles.evidence}>
      <p>
        Since <When at={row.since} how="day" />
        {row.story ? `; ${row.story}` : ''}. {row.leans ? LEANS[row.leans] : ''}
      </p>
      <p>
        {row.refs.map((one, index) => {
          const to = refPath(one.ref);
          return (
            <span key={one.ref}>
              {index > 0 && ', '}
              {to ? (
                <Link to={to}>
                  <Name>{one.name}</Name>
                </Link>
              ) : (
                <Name>{one.name}</Name>
              )}
            </span>
          );
        })}
      </p>
      {row.offers.length > 1 && (
        <p className={styles.offers}>
          {row.offers.map((offer, index) => (
            <Button key={offer.label} size="sm" onClick={() => onStory(index)}>
              {offer.label}
            </Button>
          ))}
        </p>
      )}
    </div>
  );
}

const UNTIL = [
  { value: '30', label: '30 days' },
  { value: '90', label: 'Three months' },
  { value: '365', label: 'A year' },
];

function IgnoreDialog({
  count,
  onClose,
  onIgnore,
}: {
  count: number;
  onClose: () => void;
  onIgnore: (why: string, days: number) => void;
}) {
  const [why, setWhy] = useState('');
  const [days, setDays] = useState('30');
  const [tried, setTried] = useState(false);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (why.trim() !== '') onIgnore(why.trim(), Number(days));
  };
  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={`Ignore ${plural(count, 'finding')}`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="ignore-finding">
            Ignore
          </Button>
        </>
      }
    >
      <form id="ignore-finding" className={styles.form} noValidate onSubmit={submit}>
        <Field label="Why" error={tried && why.trim() === '' ? 'Whoever reads it later asks why.' : undefined}>
          <Input data-autofocus="" dir="auto" value={why} onChange={(event) => setWhy(event.target.value)} />
        </Field>
        <Field label="For how long">
          <Select value={days} options={UNTIL} onChange={(event) => setDays(event.target.value)} />
        </Field>
      </form>
    </Dialog>
  );
}
