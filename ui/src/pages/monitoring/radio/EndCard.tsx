/**
 * One end of a link: what it last said, how old that is, how it is reached,
 * and what can be asked of it.
 */

import { Eraser, ListPlus, RadioTower, ShieldCheck, TriangleAlert } from 'lucide-react';
import { Link } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import type { LedgerGuard, LinkDetail } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Panel } from '@/design/Panel';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { cx } from '@/lib/cx';
import shared from '../Monitoring.module.css';
import type { Asked } from './Asks';
import { leftovers, listOf, whyNoDrill, whyNoPrepare, whyNoSurvey, type Names, type Side } from './can';
import { usePlansChanges } from './data';
import { figuresOf } from './figures';
import { AskButtons, type AskEntry } from './parts';
import styles from './Radio.module.css';
import { airText, dbm, ended, isOld, MANAGEABLE, REACH_LABEL, REACH_TONE, sentence, stackText } from './words';

function ReadAt({ what, at }: { what: string; at: number | null | undefined }) {
  if (at == null) return <>{what} not read yet</>;
  const old = isOld(at);
  return (
    <span className={old ? styles.old : undefined}>
      {what} {old ? 'last read' : 'read'} <TimeAgo at={at} />
    </span>
  );
}

export interface EndCardProps {
  detail: LinkDetail;
  side: Side;
  names: Names;
  ledger: readonly LedgerGuard[] | undefined;
  /** A lab's reverts are armed and run by the lab's own clock, which is no time of day here. */
  lab: boolean;
  onAsk: (asked: Asked) => void;
}

export function EndCard({ detail, side, names, ledger, lab, onAsk }: EndCardProps) {
  const status = detail.ends[side];
  const other = detail.ends[side === 0 ? 1 : 0];
  const { end, radio } = status;
  const role = side === 0 ? 'Master' : 'Slave';
  const known = end.manageable !== 'not_in_inventory';
  const peersAt = status.peers_read_at ?? status.read_at;

  const canSurvey = useHasMethod('radio.survey.request') === true;
  const canDrill = useHasMethod('radio.drill.propose') === true;
  const canPrepare = useHasMethod('radio.prepare.propose') === true;
  const canRemove = useHasMethod('radio.guard.remove.propose') === true;
  const left = leftovers(ledger, detail, side);
  const figures = figuresOf(status, other, names[side === 0 ? 1 : 0]);
  const requests: AskEntry[] = [
    ...(canSurvey
      ? [
          {
            label: 'Survey this end…',
            icon: RadioTower,
            why: whyNoSurvey(detail, side, names, ledger),
            onClick: () => onAsk({ kind: 'survey', side }),
          },
        ]
      : []),
    ...(canDrill
      ? [
          {
            label: 'Test the revert…',
            icon: ShieldCheck,
            why: whyNoDrill(detail, side, names, ledger),
            onClick: () => onAsk({ kind: 'drill', side }),
          },
        ]
      : []),
    ...(canPrepare && side === 1
      ? [
          {
            label: 'Add to the slave’s list…',
            icon: ListPlus,
            why: whyNoPrepare(detail, names, ledger),
            onClick: () => onAsk({ kind: 'prepare' }),
          },
        ]
      : []),
  ];

  return (
    <Panel
      title={`${role}: ${names[side]}`}
      actions={
        end.device_id ? (
          <Link className={shared.deviceLink} to={`/devices/${encodeURIComponent(end.device_id)}`}>
            Open the device
          </Link>
        ) : undefined
      }
    >
      <div className={styles.stack}>
        <p className={styles.quiet}>
          {[
            end.interface,
            radio ? stackText(radio) : end.stack,
            end.software ? `software ${end.software}` : null,
            end.site ? `site ${end.site}` : null,
          ]
            .filter(Boolean)
            .join(' · ') || (end.mac ?? 'Nothing else is known of it.')}
        </p>

        {known && !radio && !status.peer && (status.read_at != null || end.manageable === 'read_only') ? (
          <p className={styles.text}>
            {status.read_at != null ? (
              <>
                The device was asked for its radios <TimeAgo at={status.read_at} />, and this one was not among them.
              </>
            ) : (
              'Nocturne cannot read this radio: the device has no command line, or is not known to be of a type whose radios are collected.'
            )}
            {figures.some(({ value }) => value !== undefined) &&
              ` What stands here is what ${names[side === 0 ? 1 : 0]} reports of it.`}
          </p>
        ) : known ? (
          <p className={styles.quiet} data-testid={`read-${role.toLowerCase()}`}>
            {status.read_at != null && peersAt === status.read_at ? (
              <ReadAt what="Radio and peer" at={status.read_at} />
            ) : (
              <>
                <ReadAt what="Radio" at={status.read_at} />
                {status.read_at != null && (
                  <>
                    , <ReadAt what="its peer" at={peersAt} />
                  </>
                )}
              </>
            )}
          </p>
        ) : (
          <p className={styles.text}>
            This radio was not found in the inventory, so nothing is read from this end
            {figures.length > 0 && ` and what stands here is what ${names[side === 0 ? 1 : 0]} reports of it`}.{' '}
            <Link to="/devices">Add the device</Link> to read it too. If it is there already, its radios have not been
            read yet.
          </p>
        )}

        {status.read_error && (
          <p className={shared.error} role="status">
            Not read at the latest attempt: {ended(status.read_error)}
            {status.read_at != null && (
              <>
                {' '}
                What is shown is from <TimeAgo at={status.read_at} />.
              </>
            )}
          </p>
        )}

        {figures.length > 0 && (
          <dl className={styles.figures}>
            {figures.map((figure) => (
              <div key={figure.label} className={styles.figure}>
                <dt>{figure.label}</dt>
                {figure.value === undefined ? (
                  <dd data-absent="">{figure.why}</dd>
                ) : typeof figure.value === 'string' ? (
                  <dd>{figure.value}</dd>
                ) : (
                  figure.value.map((line) => (
                    <dd key={line} data-way="">
                      {line}
                    </dd>
                  ))
                )}
                {figure.note && <dd data-note="">{figure.note}</dd>}
              </div>
            ))}
          </dl>
        )}

        <ReachFacts detail={detail} side={side} />
        <RadioFacts detail={detail} side={side} />

        {left.map((entry) => (
          <div key={entry.name} className={styles.leftover} role="status">
            <Icon icon={TriangleAlert} size={14} className={styles.noticeIcon} />
            <span className={styles.why}>
              A revert that a change armed
              {!lab && (
                <>
                  {' '}
                  <TimeAgo at={entry.armed_at} />
                </>
              )}{' '}
              has not been seen gone. It may still run, and nothing else is planned for this link until it is gone.
            </span>
            {canRemove && end.device_id && (
              <Button size="sm" icon={Eraser} onClick={() => onAsk({ kind: 'remove', side, entry })}>
                Remove the leftover revert…
              </Button>
            )}
          </div>
        ))}

        {requests.length > 0 && <AskButtons entries={requests} />}
      </div>
    </Panel>
  );
}

/** How the end is reached and what that rests on: whether a change of it can lose it. */
function ReachFacts({ detail, side }: { detail: LinkDetail; side: Side }) {
  const { end } = detail.ends[side];
  const way = detail.reach[side];
  // Blind is said of an end against one that can be surveyed: without surveys every end is.
  const canSurvey = useHasMethod('radio.survey.request') !== false;
  // Where nobody works a way out, nothing the devices said led to it being unknown.
  const told = useHasMethod('changes.reach') !== false;
  const plans = usePlansChanges();
  if (end.manageable === 'not_in_inventory') return null;
  if (!told) {
    // Nor is it news that one radio cannot be written where none can be.
    return end.manageable === 'yes' || (end.manageable === 'read_only' && !plans) ? null : (
      <div className={styles.row}>
        <StatusPill tone="warn">{MANAGEABLE[end.manageable]}</StatusPill>
      </div>
    );
  }
  const test = way.last_test;

  return (
    <div className={styles.stack}>
      <div className={styles.row}>
        <StatusPill tone={REACH_TONE[way.reach]}>{REACH_LABEL[way.reach]}</StatusPill>
        {way.reach === 'behind_link' && way.via && <span className={styles.quiet}>across {airText(way.via)}</span>}
        {end.manageable !== 'yes' && <StatusPill tone="warn">{MANAGEABLE[end.manageable]}</StatusPill>}
        {canSurvey && way.reach !== 'direct' && (
          <Badge variant="outline" title="Only an end that is reached directly is surveyed, so what is on other channels here cannot be found out.">
            blind end
          </Badge>
        )}
      </div>
      {test && !test.passed && (
        <p className={styles.text}>
          A{' '}
          <Link className={shared.deviceLink} to={`/changes/${encodeURIComponent(test.change_id)}`}>
            channel change
          </Link>{' '}
          <TimeAgo at={test.at} /> did not bear this out{test.seen ? `: ${ended(test.seen)}` : '.'}
        </p>
      )}
      <details className={styles.disclosure}>
        <summary>How that was worked out</summary>
        <div className={styles.stack}>
          <p className={styles.quiet}>
            From what the devices said <TimeAgo at={way.as_of} />.
          </p>
          {way.evidence.length > 0 && (
            <ul className={cx(styles.list, styles.quiet)}>
              {way.evidence.map((step) => (
                <li key={step}>{sentence(step)}</li>
              ))}
            </ul>
          )}
          {way.not_seen.length > 0 ? (
            <>
              <p className={styles.quiet}>What could not be seen on the way:</p>
              <ul className={cx(styles.list, styles.quiet)}>
                {way.not_seen.map((gap) => (
                  <li key={gap}>{sentence(gap)}</li>
                ))}
              </ul>
            </>
          ) : (
            way.reach !== 'unknown' && <p className={styles.quiet}>Every step of the way could be read.</p>
          )}
          {test?.passed && (
            <p className={styles.quiet}>
              A channel change <TimeAgo at={test.at} /> bore this out.
            </p>
          )}
        </div>
      </details>
    </div>
  );
}

/** What else the radio said of itself: what a person compares before they pick a channel. */
function RadioFacts({ detail, side }: { detail: LinkDetail; side: Side }) {
  const { end, radio } = detail.ends[side];
  if (!radio) return null;
  const list = listOf(radio);
  const facts: KeyValueItem[] = [
    { label: 'MAC', value: radio.mac ?? end.mac ?? 'Not read', mono: true },
    { label: 'Network name', value: radio.ssid == null ? 'Not read' : airText(radio.ssid) || 'None set' },
    { label: 'Set to', value: configured(radio.configured_frequency, radio.configured_width), mono: true },
    ...(side === 1
      ? [
          {
            label: 'Looks on',
            value: list
              ? [...list.numbers.map(String), ...list.opaque.map((entry) => `“${airText(entry)}”`)].join(', ') || 'Nothing'
              : 'Not read',
            mono: true,
          },
        ]
      : []),
    { label: 'Country', value: radio.country ? airText(radio.country) : 'Not read' },
    { label: 'Installed', value: radio.installation ? airText(radio.installation) : 'Not read' },
    { label: 'Power', value: radio.tx_power_dbm == null ? 'Not read' : dbm(radio.tx_power_dbm) },
    ...(radio.managed_by && radio.managed_by !== 'none' ? [{ label: 'Managed by', value: airText(radio.managed_by) }] : []),
  ];
  return (
    <details className={styles.disclosure}>
      <summary>How this radio is set up</summary>
      <KeyValue items={facts} />
    </details>
  );
}

function configured(frequency: string | null | undefined, width: string | null | undefined): string {
  if (!frequency && !width) return 'Not read';
  return airText([frequency, width].filter(Boolean).join(', '));
}
