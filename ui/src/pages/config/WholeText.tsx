/**
 * The whole text of one stored version, with a search in it.
 *
 * A hit of the search across all devices opens here, at its line: the line is
 * marked and in view, the same search is in the field, and next and previous
 * walk through it — by button, by Enter in the field, and by F3 anywhere, as
 * in every editor an engineer has open next to this.
 */

import { CaseSensitive, ChevronDown, ChevronUp, FileX, Regex as RegexIcon, Search } from 'lucide-react';
import { lazy, Suspense, useEffect, useEffectEvent, useMemo, useState, type KeyboardEvent } from 'react';
import type { ConfigKind, ConfigVersion } from '@/api/types/config';
import { Button, IconButton } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { SearchInput } from '@/design/SearchInput';
import { Skeleton } from '@/design/Skeleton';
import { TimeAgo } from '@/design/TimeAgo';
import { formatCount, plural } from '@/lib/format';
import { useAddressedText } from './addressed';
import { useConfigText } from './data';
import { findInText, lineRange, matchOnLine } from './find';
import type { HistoryPlace } from './place';
import styles from './History.module.css';
import { RedactedNote } from './Redacted';
import type { Go } from './VersionPane';
import { isEmptyCapture, KIND_LABEL } from './vocab';

const ConfigView = lazy(() => import('./ConfigView'));

/** The address follows the field; not with every key that is pressed. */
const ADDRESS_MS = 300;

export interface WholeTextProps {
  version: ConfigVersion;
  kind: ConfigKind;
  place: HistoryPlace;
  go: Go;
  revealed: boolean;
  onSecrets: () => void;
}

export function WholeText({ version, kind, place, go, revealed, onSecrets }: WholeTextProps) {
  const {
    text: query,
    setText: setQuery,
    settle,
  } = useAddressedText(place.find, {
    delay: ADDRESS_MS,
    // With the secrets in view, what is looked for may be one of them, and an address
    // is kept by the browser and handed to others.
    publish: (find) => go(revealed ? { line: null } : { find, line: null }, 'refine'),
  });
  /** The match the reader is at; null while they are at the line they were sent to. */
  const [hit, setHit] = useState<number | null>(null);
  const text = useConfigText(version.id, !revealed);
  const body = text.data?.text ?? '';

  const { regex, matchCase, line } = place;
  const found = useMemo(
    () => findInText(body, query, { regex, caseSensitive: matchCase }),
    [body, query, regex, matchCase],
  );
  const opened = useMemo(() => (line === null ? undefined : lineRange(body, line)), [body, line]);
  const count = found.ranges.length;
  // Sent to a line: start at the match on it, or stay on the line when this
  // search finds nothing there.
  const onLine = matchOnLine(found.ranges, opened);
  const at = hit ?? (onLine >= 0 ? onLine : opened ? null : 0);
  const current = at === null || count === 0 ? null : ((at % count) + count) % count;

  const search = (next: string) => {
    setQuery(next);
    setHit(null);
    // Whoever looks for something else is no longer at the line they were sent to.
    if (line !== null) settle(next);
  };

  const step = (by: 1 | -1) => {
    if (count === 0) return;
    if (current !== null) {
      setHit(current + by);
      return;
    }
    // From a line that is no match itself: to the next one after it.
    const after = found.ranges.findIndex((range) => range.from >= (opened?.from ?? 0));
    setHit(by === 1 ? (after < 0 ? 0 : after) : (after < 0 ? count : after) - 1);
  };

  const onKey = useEffectEvent((event: globalThis.KeyboardEvent) => {
    if (event.key !== 'F3' || event.defaultPrevented || query === '') return;
    // Otherwise the browser opens a search bar of its own, which sees only the lines on screen.
    event.preventDefault();
    step(event.shiftKey ? -1 : 1);
  });
  useEffect(() => {
    const listen = (event: globalThis.KeyboardEvent) => onKey(event);
    window.addEventListener('keydown', listen);
    return () => window.removeEventListener('keydown', listen);
  }, []);

  if (text.isError) {
    return text.error.code === 'not_found' ? (
      <EmptyState
        icon={FileX}
        title={`Version ${version.number} is no longer stored`}
        description="It was deleted, by hand or because newer versions took its place."
        action={
          <Button onClick={() => go({ version: null, line: null, view: 'text' })}>Open the newest one</Button>
        }
        size="compact"
      />
    ) : (
      <ErrorState
        title="The configuration could not be read"
        error={text.error}
        onRetry={() => void text.refetch()}
        size="compact"
      />
    );
  }
  if (!text.data) return <Skeleton shape="block" height={360} />;

  return (
    <>
      <div className={styles.find}>
        <SearchInput
          size="sm"
          aria-label="Find in this configuration"
          placeholder="Find in this configuration"
          value={query}
          onChange={search}
          onBlur={() => settle()}
          onKeyDown={(event: KeyboardEvent<HTMLInputElement>) => {
            if (event.key !== 'Enter' || event.nativeEvent.isComposing) return;
            event.preventDefault();
            step(event.shiftKey ? -1 : 1);
          }}
        />
        <IconButton
          icon={RegexIcon}
          size="sm"
          variant={regex ? 'primary' : 'ghost'}
          aria-label="Regular expression"
          aria-pressed={regex}
          onClick={() => {
            setHit(null);
            go({ regex: !regex }, 'refine');
          }}
        />
        <IconButton
          icon={CaseSensitive}
          size="sm"
          variant={matchCase ? 'primary' : 'ghost'}
          aria-label="Match case"
          aria-pressed={matchCase}
          onClick={() => {
            setHit(null);
            go({ matchCase: !matchCase }, 'refine');
          }}
        />
        {query !== '' && (
          <span className={styles.findCount} data-testid="find-count" role="status">
            {found.error
              ? 'not a pattern the browser can read'
              : count === 0
                ? 'no match'
                : current === null
                  ? // At the line the reader was sent to, which this search does not find itself.
                    `${found.cut ? 'more than ' : ''}${plural(count, 'match', 'matches')}`
                  : `${formatCount(current + 1)} of ${found.cut ? 'the first ' : ''}${formatCount(count)}`}
          </span>
        )}
        <IconButton
          icon={ChevronUp}
          size="sm"
          aria-label="Previous match"
          tooltip="Previous match (Shift+Enter, Shift+F3)"
          disabled={count === 0}
          onClick={() => step(-1)}
        />
        <IconButton
          icon={ChevronDown}
          size="sm"
          aria-label="Next match"
          tooltip="Next match (Enter, F3)"
          disabled={count === 0}
          onClick={() => step(1)}
        />
        {line !== null && !opened && (
          <span className={styles.findCount} role="status">
            This version has no line {line}.
          </span>
        )}
      </div>
      <RedactedNote
        redacted={text.data.redacted}
        text={body}
        busy={text.isFetching}
        onToggle={onSecrets}
      />
      {isEmptyCapture(text.data.version) ? (
        <div className={styles.emptyCapture} data-testid="empty-capture">
          <Icon icon={Search} size={16} />
          <p>
            This capture is empty. The device answered and the answer had no configuration lines in it —
            that is what was stored, checksum <code>{version.sha256.slice(0, 12)}</code>, taken{' '}
            <TimeAgo at={version.first_seen} />. It is not a device that has never been captured.
          </p>
        </div>
      ) : (
        <Suspense fallback={<Skeleton shape="block" height={360} />}>
          <ConfigView
            text={body}
            label={`${KIND_LABEL[kind]}, version ${version.number}`}
            matches={found.ranges}
            current={current}
            line={opened?.from}
          />
        </Suspense>
      )}
    </>
  );
}
