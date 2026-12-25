/**
 * Two stored configurations, compared.
 *
 * The diff is the engine's (`config.diff`, `config.compare`), rendered as it
 * arrived — line numbers, the lines it chose to keep as context, the `…`
 * where it skipped unchanged lines, and its own counts. The browser does not
 * re-diff anything, for the same reason the Changes screen does not: the
 * engine's hierarchy-aware diff is what the rest of Nocturne acts on, and a
 * second opinion computed here could differ from it and be believed.
 *
 * Side by side is therefore a *projection* of the same unified diff into two
 * columns (`sideBySide` in `vocab.ts`), not a second diff.
 *
 * What a line on one side only *means* depends on what is compared: added and
 * removed between two versions, "only on SW1" between two devices, "not saved"
 * between running and startup. The caller says so in `sides`.
 */

import { Columns2, Rows3 } from 'lucide-react';
import { useMemo, useState, type ReactNode } from 'react';
import type { DiffResult } from '@/api/types/config';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { formatCount, plural } from '@/lib/format';
import { readStored, storageKey, writeStored } from '@/lib/storage';
import { RedactedLine } from './Redacted';
import styles from './VersionDiff.module.css';
import { diffTagLabel, ownByLine, sectionLabel, sideBySide } from './vocab';

export interface DiffSides {
  /** What a line of the second text only is: "added", "only on SW2". */
  added: string;
  /** What a line of the first text only is: "removed", "only on SW1". */
  removed: string;
}

const VERSIONS: DiffSides = { added: 'added', removed: 'removed' };

export interface VersionDiffProps {
  diff: Pick<DiffResult, 'diff' | 'sections' | 'own'>;
  /** Names the comparison for assistive technology. */
  label: string;
  sides?: DiffSides;
  /** Said when no line differs. */
  nothing?: ReactNode;
}

type Layout = 'unified' | 'split';

const LAYOUT_KEY = storageKey('config.diff.layout');
const isLayout = (value: unknown): value is Layout => value === 'unified' || value === 'split';

/** Rows drawn at once. A device replaced by another differs in every line it has. */
const ROWS = 1_000;

/** Sections named above the diff; a change of forty ports is not forty badges. */
const SECTIONS = 12;

function kindOf(tag: string): 'add' | 'remove' | 'gap' | 'same' {
  if (tag === '+') return 'add';
  if (tag === '-') return 'remove';
  if (tag === '@') return 'gap';
  return 'same';
}

export function VersionDiff({ diff, label, sides = VERSIONS, nothing }: VersionDiffProps) {
  const [layout, setLayout] = useState<Layout>(() => readStored(LAYOUT_KEY, isLayout) ?? 'unified');
  const [rows, setRows] = useState(ROWS);
  const [allSections, setAllSections] = useState(false);
  const { added, removed, lines } = diff.diff;
  const own = useMemo(() => ownByLine(diff.own?.lines ?? []), [diff.own]);
  const split = useMemo(() => (layout === 'split' ? sideBySide(lines, own) : []), [layout, lines, own]);

  const total = layout === 'split' ? split.length : lines.length;
  const sections = allSections ? diff.sections : diff.sections.slice(0, SECTIONS);
  const wordOf = (tag: string) =>
    tag === '+' ? sides.added : tag === '-' ? sides.removed : diffTagLabel(tag);

  const turn = () => {
    const next = layout === 'unified' ? 'split' : 'unified';
    setLayout(next);
    writeStored(LAYOUT_KEY, next);
  };

  return (
    <div className={styles.diff}>
      <div className={styles.header} data-key={sides !== VERSIONS || undefined}>
        <span className={styles.counts} data-testid="diff-counts">
          <span className={styles.stat} data-kind="add" title={`${plural(added, 'line')} ${sides.added}`}>
            +{formatCount(added)}
            <span className="visually-hidden"> {sides.added}</span>
          </span>
          <span className={styles.stat} data-kind="remove" title={`${plural(removed, 'line')} ${sides.removed}`}>
            −{formatCount(removed)}
            <span className="visually-hidden"> {sides.removed}</span>
          </span>
          {sides !== VERSIONS && (
            <span className={styles.key}>
              <span data-kind="add">+ {sides.added}</span>
              <span data-kind="remove">− {sides.removed}</span>
            </span>
          )}
        </span>
        <div className={styles.sections} data-all={allSections || undefined}>
          {sections.map((section) => (
            <Badge key={sectionLabel(section.path)} variant="outline" title={sectionLabel(section.path)}>
              <span className={styles.sectionName}>{sectionLabel(section.path)}</span>
              <span className={styles.sectionCounts}>
                {section.added > 0 && <span data-kind="add">+{section.added}</span>}
                {section.removed > 0 && <span data-kind="remove">−{section.removed}</span>}
              </span>
            </Badge>
          ))}
          {diff.sections.length > SECTIONS && (
            <button type="button" className={styles.moreSections} onClick={() => setAllSections(!allSections)}>
              {allSections ? 'Fewer' : `and ${plural(diff.sections.length - SECTIONS, 'more section')}`}
            </button>
          )}
        </div>
        {lines.length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            icon={layout === 'unified' ? Columns2 : Rows3}
            className={styles.turn}
            onClick={turn}
          >
            {layout === 'unified' ? 'Side by side' : 'One column'}
          </Button>
        )}
      </div>

      {lines.length === 0 ? (
        <p className={styles.nothing} data-testid="no-difference">
          {nothing ??
            'No line differs. The two texts are the same but for how they end or break their lines.'}
        </p>
      ) : (
        <div
          className={styles.scroll}
          tabIndex={0}
          role="group"
          aria-label={layout === 'unified' ? label : `${label}, side by side`}
        >
          {layout === 'unified' ? (
            <table className={styles.table}>
              <tbody>
                {lines.slice(0, rows).map((line, index) => {
                  const pair = line.tag === ' ' ? own.get(line.old_line ?? 0) : undefined;
                  const kind = pair ? 'own' : kindOf(line.tag);
                  return (
                    <tr key={index} className={styles.row} data-kind={kind} data-testid="diff-line">
                      <td className={styles.number}>{line.old_line ?? ''}</td>
                      <td className={styles.number}>{line.new_line ?? ''}</td>
                      <td className={styles.sign} aria-hidden>
                        {SIGN[kind]}
                      </td>
                      <td className={styles.text}>
                        <span className="visually-hidden">
                          {pair ? 'differs only in the devices’ own names and addresses' : wordOf(line.tag)}:{' '}
                        </span>
                        {kind === 'gap' ? (
                          <span className={styles.gap}>unchanged lines</span>
                        ) : (
                          <RedactedLine line={line.text || ' '} />
                        )}
                        {pair && (
                          <span className={styles.other}>
                            {' ≈ '}
                            <RedactedLine line={pair.new.trim()} />
                          </span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          ) : (
            <table className={styles.table} data-split>
              <tbody>
                {split.slice(0, rows).map((row, index) => (
                  <tr key={index} className={styles.row} data-kind={row.kind} data-testid="diff-row">
                    <td className={styles.number}>{row.left?.no ?? ''}</td>
                    <td className={styles.text} data-side="left" data-empty={!row.left || undefined}>
                      {row.kind === 'gap' ? (
                        <span className={styles.gap}>unchanged lines</span>
                      ) : row.left ? (
                        <RedactedLine line={row.left.text || ' '} />
                      ) : (
                        ''
                      )}
                    </td>
                    <td className={styles.number}>{row.right?.no ?? ''}</td>
                    <td className={styles.text} data-side="right" data-empty={!row.right || undefined}>
                      {row.kind === 'gap' ? (
                        <span className={styles.gap}>unchanged lines</span>
                      ) : row.right ? (
                        <RedactedLine line={row.right.text || ' '} />
                      ) : (
                        ''
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {total > rows && (
            <p className={styles.cut} data-testid="diff-cut">
              The first {formatCount(rows)} of {plural(total, 'line')} of this comparison.
              <Button size="sm" variant="secondary" onClick={() => setRows(total)}>
                Show all of them
              </Button>
            </p>
          )}
        </div>
      )}
    </div>
  );
}

const SIGN = { add: '+', remove: '−', gap: '⋯', same: ' ', own: '≈' } as const;
