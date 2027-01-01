/**
 * A shift on one sheet: the lines the engine composed, each with a way to the
 * records it is about.
 *
 * Nothing is counted, sorted or left out here. The printed document has the
 * same lines from the same source, and a page that knew better would be the
 * page that disagrees with the paper.
 */

import { Fragment, useState } from 'react';
import { Link } from 'react-router';
import type { Sheet, SheetLine, SheetPart, SheetSection } from '@/api/types/ops';
import { LabPill } from '@/design/StatusPill';
import { formatCount } from '@/lib/format';
import { formatTimestamp } from '@/lib/time';
import styles from './HandoverSheet.module.css';
import { momentText, whenText } from './moments';
import { refLink } from './ops';
import { UnavailableNote } from './Unavailable';

export interface HandoverSheetProps {
  sheet: Sheet;
  /** Sections that stand elsewhere on the page. */
  without?: readonly string[];
}

export function HandoverSheet({ sheet, without = [] }: HandoverSheetProps) {
  const sections = sheet.sections.filter((section) => !without.includes(section.id));
  return (
    <div className={styles.sheet} data-testid="handover-sheet">
      {keyed(sections, (section) => section.id).map(([key, section]) => (
        <Section key={key} section={section} />
      ))}
    </div>
  );
}

function Section({ section }: { section: SheetSection }) {
  return (
    <section className={styles.section} data-section={section.id} aria-label={section.heading}>
      <h4 className={styles.heading}>{section.heading}</h4>
      {section.missing && (
        <UnavailableNote reason={section.missing.reason} message={section.missing.message} />
      )}
      {section.lines.length > 0 && <Lines lines={section.lines} />}
    </section>
  );
}

function Lines({ lines }: { lines: readonly SheetLine[] }) {
  return (
    <ul className={styles.lines}>
      {keyed(lines, lineKey).map(([key, line]) => (
        <Line key={key} line={line} />
      ))}
    </ul>
  );
}

function Line({ line }: { line: SheetLine }) {
  const [open, setOpen] = useState(false);
  const more = line.more ?? [];
  return (
    <li
      className={styles.line}
      data-testid="handover-line"
      data-tone={line.tone}
      data-timeless={line.when === undefined || undefined}
    >
      {line.when && (
        <span className={styles.when} title={exactly(line.when)}>
          {whenText(line.when)}
        </span>
      )}
      <div className={styles.words}>
        <span className={styles.sentence}>
          {line.parts.map((part, index) => (
            <Fragment key={index}>
              <Piece part={part} />
            </Fragment>
          ))}
        </span>
        {line.lab && (
          <>
            {' '}
            <LabPill />
          </>
        )}
        {more.length > 0 && (
          <>
            {' '}
            <button
              type="button"
              className={styles.more}
              aria-expanded={open}
              onClick={() => setOpen(!open)}
            >
              {open ? 'Hide them' : more.length === 1 ? 'Show it' : `Show all ${formatCount(more.length)}`}
            </button>
            {open && <Lines lines={more} />}
          </>
        )}
      </div>
    </li>
  );
}

function Piece({ part }: { part: SheetPart }) {
  if (!('text' in part)) {
    return <time dateTime={new Date(part.at).toISOString()}>{momentText(part)}</time>;
  }
  const to = part.ref ? refLink(part.ref, part.ref.device_id) : null;
  // A record without a screen of its own is named, not linked to nowhere.
  if (to === null) return part.text;
  return (
    <Link className={styles.link} to={to}>
      {part.text}
    </Link>
  );
}

/** To the second and with UTC, for whoever holds it against a device's log. */
function exactly(when: NonNullable<SheetLine['when']>): string {
  return [when.from, when.to]
    .filter((moment) => moment !== undefined)
    .map((moment) => formatTimestamp(moment.at))
    .join('\n');
}

/**
 * What stays the same about a line while its shift goes on: its beginning and
 * the first record it names. The words do not, once they count.
 */
function lineKey(line: SheetLine): string {
  const first = line.parts.find((part) => 'text' in part && part.ref !== undefined);
  const record = first && 'text' in first ? first.ref : undefined;
  const words = line.parts.map((part) => ('text' in part ? part.text : part.at)).join('');
  return `${line.when?.from.at ?? ''} ${record ? `${record.type} ${record.id}` : words}`;
}

/** Each with a key of its own, also where two of them say the same. */
function keyed<T>(items: readonly T[], keyOf: (item: T) => string): [string, T][] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const key = keyOf(item);
    const count = seen.get(key) ?? 0;
    seen.set(key, count + 1);
    return [`${key} ${count}`, item];
  });
}
