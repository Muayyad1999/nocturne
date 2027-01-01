/**
 * What a block is besides its addresses: its VLAN, its gateway, what is handed
 * out and by whom, and how full that is.
 *
 * Most of it nobody ever typed: it was read out of the routers' stored
 * configurations, and says so with the router and the time. What a person
 * wrote down wins and is never overwritten; a router that says something else
 * stands beside it. Where nobody says anything there is a way to type it.
 */

import { Gauge, Network, Pencil, Plus } from 'lucide-react';
import { Fragment } from 'react';
import { Link } from 'react-router';
import type { Fill, PrefixFacts, ServedWithin } from '@/api/types/ipam';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Tooltip } from '@/design/Tooltip';
import { formatPercent } from '@/lib/format';
import { formatTimestamp } from '@/lib/time';
import styles from './BlockFacts.module.css';
import {
  factRows,
  fillTone,
  limitText,
  notUnderstood,
  rangesText,
  readAt,
  serversText,
  type FactField,
  type FactRow,
  type FactSide,
  type Source,
} from './block-facts';
import { devicePath } from './HolderCard';

/** How many routers are named before the rest is a number. */
const NAMED = 3;

export function factItems(
  facts: PrefixFacts,
  holdsBlocks: boolean,
  onType: (field: FactField) => void,
): KeyValueItem[] {
  return factRows(facts, holdsBlocks).map((row) => ({
    label: row.label,
    value: <Fact row={row} onType={onType} />,
  }));
}

function Fact({ row, onType }: { row: FactRow; onType: (field: FactField) => void }) {
  if (row.value === null) {
    return (
      <span className={styles.unknown}>
        not known
        <Button
          size="sm"
          variant="ghost"
          icon={Pencil}
          aria-label={`Type in: ${row.label}`}
          onClick={() => onType(row.field)}
        >
          Type it in
        </Button>
      </span>
    );
  }
  return (
    <span className={styles.fact}>
      <span className={row.mono ? 'mono' : undefined}>{row.value.text}</span>
      <span className={styles.source}>
        {!row.value.typed ? (
          <>
            read from <Sources side={row.value} />
          </>
        ) : row.value.sources.length > 0 ? (
          <>
            written down, and the same in <Sources side={row.value} />
          </>
        ) : (
          'written down'
        )}
      </span>
      {row.differs.map((other) => (
        <span key={other.text} className={styles.differs}>
          <Badge tone="warn" variant="outline">
            differs
          </Badge>
          <span className={row.mono ? 'mono' : undefined}>{other.text}</span>
          <span className={styles.source}>
            in <Sources side={other} />
          </span>
        </span>
      ))}
    </span>
  );
}

/** "DS1’s configuration of 04:10 (STAFF)", each a way to that device. */
function Sources({ side }: { side: FactSide }) {
  const more = side.sources.length - NAMED;
  return (
    <>
      {side.sources.slice(0, NAMED).map((source, index) => (
        <Fragment key={source.device_id}>
          {index > 0 && ', '}
          <SourceName source={source} />
        </Fragment>
      ))}
      {more > 0 && ` and ${more} more`}
    </>
  );
}

function SourceName({ source }: { source: Source }) {
  return (
    <>
      <Link to={devicePath(source.device_id)}>{source.device}</Link>’s configuration of{' '}
      <Tooltip content={formatTimestamp(source.read_at)}>
        <span className={styles.when}>{readAt(source.read_at)}</span>
      </Tooltip>
      {source.places.length > 0 && ` (${source.places.join(', ')})`}
    </>
  );
}

/**
 * How full the DHCP range is. An estimate says that it is one and from what,
 * in the engine's own words; and when nobody has looked there is no bar, for
 * an empty one would read "plenty left".
 */
export function DhcpFill({ fill, onLimit }: { fill: Fill; onLimit: () => void }) {
  const tone = fillTone(fill);
  return (
    <section className={styles.fill} aria-label="How full the DHCP range is">
      <p className={styles.head}>
        <Icon icon={Gauge} size={14} />
        <span className={styles.what}>DHCP range</span>
        {fill.pct !== null && (
          <span className={styles.pct} data-tone={tone}>
            {formatPercent(fill.pct)}
          </span>
        )}
        <span className={styles.says} data-tone={tone}>
          {fill.says}
        </span>
      </p>
      {fill.pct !== null && (
        <span
          className={styles.bar}
          data-tone={tone}
          role="meter"
          aria-label="DHCP range in use"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(Math.min(100, fill.pct))}
          aria-valuetext={fill.says}
        >
          <span className={styles.used} style={{ inlineSize: `${Math.min(100, fill.pct)}%` }} />
        </span>
      )}
      <p className={styles.estimate}>
        {fill.pct !== null && `${fill.estimate} `}
        {limitText(fill)}.{' '}
        <button type="button" className={styles.link} onClick={onLimit}>
          Change the limit
        </button>
      </p>
    </section>
  );
}

/**
 * The networks with DHCP in a block that is planned no finer. Each has its own
 * range and its own room: what is left in one of them helps nobody in another.
 */
export function DhcpWithin({
  networks,
  onMake,
}: {
  networks: readonly ServedWithin[];
  /** Opens the form for a block of that network. */
  onMake: (cidr: string) => void;
}) {
  if (networks.length === 0) return null;
  return (
    <section className={styles.within} aria-label="Networks with DHCP in this block">
      <p className={styles.head}>
        <Icon icon={Network} size={14} />
        <span className={styles.what}>
          {networks.length === 1
            ? 'A network in here with DHCP has no block of its own'
            : `${networks.length} networks in here with DHCP have no block of their own`}
        </span>
      </p>
      <ul className={styles.networks}>
        {networks.map(({ cidr, range, servers, fill }) => {
          const tone = fill === null ? 'idle' : fillTone(fill);
          return (
            <li key={cidr} className={styles.network}>
              <span className={styles.networkText}>
                <span className={styles.head}>
                  <span className="mono">{cidr}</span>
                  {fill !== null && fill.pct !== null && (
                    <span className={styles.pct} data-tone={tone}>
                      {formatPercent(fill.pct)}
                    </span>
                  )}
                  {fill !== null && (
                    <span className={styles.says} data-tone={tone}>
                      {fill.says}
                    </span>
                  )}
                </span>
                <span className={styles.source}>
                  <span className="mono">
                    {range === null ? 'range not known' : rangesText(range)}
                  </span>
                  , handed out by {serversText(servers)}
                </span>
              </span>
              <Button
                size="sm"
                variant="ghost"
                icon={Plus}
                aria-label={`Make a block of ${cidr}`}
                onClick={() => onMake(cidr)}
              >
                Make a block
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Who sends the questions on, and which lines of a server nobody could read. */
export function DhcpNotes({ facts }: { facts: PrefixFacts }) {
  const unread = notUnderstood(facts);
  if (facts.relays.length === 0 && unread.length === 0) return null;
  return (
    <ul className={styles.notes}>
      {facts.relays.map((relay) => (
        <li key={`${relay.device_id} ${relay.interface} ${relay.to}`}>
          <Link to={devicePath(relay.device_id)}>{relay.device}</Link> ({relay.interface}) sends
          DHCP questions on to <span className="mono">{relay.to}</span>
          {relay.to_device !== null && `, which is ${relay.to_device}`}
        </li>
      ))}
      {unread.map((server) => (
        <li key={`${server.device_id} ${server.pool ?? ''}`} className={styles.unread}>
          Not understood in {server.pool === null ? 'the DHCP server' : server.pool} on{' '}
          <Link to={devicePath(server.device_id)}>{server.device}</Link>:{' '}
          <span className="mono">{server.words.join(', ')}</span>
        </li>
      ))}
    </ul>
  );
}

/** These facts as the list a block is described with. */
export function FactList({
  before,
  facts,
  after,
  holdsBlocks,
  onType,
  className,
}: {
  before: readonly KeyValueItem[];
  facts: PrefixFacts;
  after: readonly KeyValueItem[];
  holdsBlocks: boolean;
  onType: (field: FactField) => void;
  className?: string;
}) {
  return (
    <KeyValue
      layout="rows"
      className={className}
      items={[...before, ...factItems(facts, holdsBlocks, onType), ...after]}
    />
  );
}
