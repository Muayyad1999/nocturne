/**
 * Conflicts: things that cannot be true at the same time.
 *
 * Nothing in here is resolved by the engine, which never picks a side, so
 * there is no button that would. What there is instead is what somebody needs
 * to go and settle it: for an address with two holders both of them, each with
 * its MAC, its maker, its name and the port it is plugged into; for the rest
 * every piece of evidence, marked as written down or as seen on the network,
 * because which of the two it is decides what a person does about it.
 *
 * A conflict somebody knows about can be put aside until a day, with a name
 * and a reason. It is then in a list of its own, and not gone.
 */

import { CircleCheck, EyeOff, ShieldAlert } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router';
import type { Conflict, ConflictKind, Involved } from '@/api/types/ipam';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { LabPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import type { StatusTone } from '@/design/tone';
import { formatCount, plural } from '@/lib/format';
import styles from './Conflicts.module.css';
import { useAllConflicts } from './data';
import { devicePath, HolderCard } from './HolderCard';
import { asideText, changesText, splitConflicts } from './put-aside';
import { labLabel } from './tree';
import { useNowFor } from './useNowFor';

const KIND_WORDS: Record<ConflictKind, { label: string; tone: StatusTone; about: string }> = {
  duplicate_ip: {
    label: 'Two holders',
    tone: 'crit',
    about:
      'One address with two holders at once. One that was handed on is not counted, and neither are the shared addresses of HSRP, VRRP and GLBP.',
  },
  overlap: {
    label: 'Overlapping blocks',
    tone: 'crit',
    about: 'Two blocks that overlap without either containing the other.',
  },
  outside_any_prefix: {
    label: 'Outside its block',
    tone: 'crit',
    about: 'A record of an address that sits outside the block it claims, or outside every block on record.',
  },
  gateway_mismatch: {
    label: 'Gateway mismatch',
    tone: 'crit',
    about:
      'A block documents a gateway that nothing inside it is configured with. Only raised where something in the block really was read.',
  },
  entered_twice: {
    label: 'Entered twice',
    tone: 'warn',
    about:
      'Open both, keep the one whose address, login and history you want, and delete the other on its page.',
  },
  dhcp_gives_gateway: {
    label: 'DHCP gives the gateway away',
    tone: 'crit',
    about:
      'A DHCP server may give a client the address everybody else sends their traffic to. Leave it out of the pool, or correct the gateway.',
  },
  dhcp_overlap: {
    label: 'Two DHCP servers, one range',
    tone: 'crit',
    about:
      'Two servers that do not know of each other’s leases hand out the same addresses. Servers that share their leases on purpose are put aside with that as the reason.',
  },
  helper_nowhere: {
    label: 'DHCP relay without a server',
    tone: 'warn',
    about: 'The questions of the clients in this network go to somebody who does not answer them.',
  },
  pool_nowhere: {
    label: 'DHCP pool without a network',
    tone: 'warn',
    about: 'A server hands out addresses of a network no router that is known has an interface in.',
  },
};

export interface ConflictsProps {
  conflicts: readonly Conflict[];
  /** Goes to the address or the block it is about. */
  onOpenSubject: (conflict: Conflict) => void;
  onFindMac: (mac: string) => void;
  onPutAside: (conflict: Conflict) => void;
}

export function Conflicts({ conflicts, onOpenSubject, onFindMac, onPutAside }: ConflictsProps) {
  if (conflicts.length === 0) {
    return (
      <EmptyState
        icon={CircleCheck}
        size="compact"
        title="Nothing contradicts itself"
        description="No address with two holders, no overlapping block, no record outside the block it claims, no documented gateway that is missing from the network, and no DHCP server that hands out what it must not — in what has been collected so far."
      />
    );
  }

  return (
    <>
      <p className={styles.about}>
        {plural(conflicts.length, 'finding')}. Each one is reported, never resolved: which side is
        wrong is a decision, and the engine does not make it for you.
      </p>
      {conflicts.map((conflict) => (
        <Card
          key={conflict.id}
          conflict={conflict}
          onOpenSubject={onOpenSubject}
          onFindMac={onFindMac}
          onPutAside={onPutAside}
        />
      ))}
    </>
  );
}

function Card({
  conflict,
  onOpenSubject,
  onFindMac,
  onPutAside,
}: Omit<ConflictsProps, 'conflicts'> & { conflict: Conflict }) {
  const now = useNowFor(conflict.last_change_at);
  const words = KIND_WORDS[conflict.kind];
  const changes = changesText(conflict, now);
  const holders = conflict.involved.filter((side) => side.holder !== undefined);
  const others = conflict.involved.filter((side) => side.holder === undefined);

  return (
    <article
      className={styles.card}
      data-tone={words.tone}
      aria-label={`${words.label}: ${conflict.subject}`}
    >
      <header className={styles.head}>
        <Icon icon={ShieldAlert} size={14} />
        <Badge tone={words.tone} variant="soft">
          {words.label}
        </Badge>
        <span className={styles.subject}>{conflict.subject}</span>
        {conflict.lab && (
          <>
            <LabPill />
            <span className={styles.where}>{labLabel(conflict.lab)}</span>
          </>
        )}
        <span className={styles.actions}>
          {/* This one is about the inventory: its entries below are what to open. */}
          {conflict.kind !== 'entered_twice' && (
            <Button size="sm" variant="ghost" onClick={() => onOpenSubject(conflict)}>
              Look at it
            </Button>
          )}
          <Button size="sm" variant="ghost" icon={EyeOff} onClick={() => onPutAside(conflict)}>
            Put aside…
          </Button>
        </span>
      </header>
      {/* The engine's sentence, quoted. */}
      <p className={styles.detail}>{conflict.detail}</p>
      {changes !== null && <p className={styles.where}>{changes}</p>}
      <p className={styles.about}>{words.about}</p>
      {holders.length > 0 && (
        <ul className={styles.holders}>
          {holders.map(({ holder }) =>
            holder ? (
              <li key={`${holder.mac ?? holder.device_id ?? ''}-${holder.first_seen}`}>
                <HolderCard holder={holder} inLab={conflict.scope !== ''} onFindMac={onFindMac} />
              </li>
            ) : null,
          )}
        </ul>
      )}
      {others.length > 0 && (
        <ul className={styles.involved}>
          {others.map((side, position) => (
            // One device may be in it with several of its interfaces.
            <li key={`${position}-${side.device_id ?? side.prefix_id ?? side.kind}`}>
              <Side side={side} />
            </li>
          ))}
        </ul>
      )}
    </article>
  );
}

const SEEN = { label: 'seen on the network', tone: 'warn' } as const;
const SIDE_WORDS: Readonly<Record<string, { label: string; tone: StatusTone }>> = {
  record: { label: 'written down', tone: 'info' },
  configuration: { label: 'configured', tone: 'maint' },
};

function Side({ side }: { side: Involved }) {
  const said = SIDE_WORDS[side.kind] ?? SEEN;
  return (
    <>
      <Badge tone={said.tone} variant="outline">
        {said.label}
      </Badge>
      {/* 10.10.10.2 is said by 10.10.10.2/24, and not by the block it is in. */}
      {side.ip && !side.cidr?.startsWith(`${side.ip}/`) && (
        <span className={styles.mono}>{side.ip}</span>
      )}
      {side.cidr && side.cidr !== side.ip && (
        <>
          {side.ip && !side.cidr.startsWith(`${side.ip}/`) && (
            <span className={styles.where}>in</span>
          )}
          <span className={styles.mono}>{side.cidr}</span>
        </>
      )}
      {side.device && (
        <span className={styles.where}>
          {side.device_id ? (
            <Link to={devicePath(side.device_id)}>
              {side.device}
            </Link>
          ) : (
            side.device
          )}
          {side.interface ? ` (${side.interface})` : ''}
          {side.pool ? `, pool ${side.pool}` : ''}
        </span>
      )}
      {side.mac && <span className={styles.mono}>{side.mac}</span>}
      {side.collected_at !== undefined && (
        <span className={styles.when}>
          read <TimeAgo at={side.collected_at} />
        </span>
      )}
    </>
  );
}

/**
 * The same finding where its address is open already: what it says, and what
 * can be done about hearing it. The holders stand below it there.
 */
export function ConflictNote({
  conflict,
  onPutAside,
  onTakeUp,
}: {
  conflict: Conflict;
  onPutAside: (conflict: Conflict) => void;
  onTakeUp: (conflict: Conflict) => void;
}) {
  const now = useNowFor(conflict.last_change_at);
  const changes = changesText(conflict, now);
  const aside = conflict.dismissed;
  return (
    <section
      className={styles.note}
      data-tone={KIND_WORDS[conflict.kind].tone}
      data-aside={aside !== undefined || undefined}
      aria-label={KIND_WORDS[conflict.kind].label}
    >
      <p className={styles.detail}>
        <Badge tone={aside ? 'idle' : KIND_WORDS[conflict.kind].tone} variant="soft">
          {KIND_WORDS[conflict.kind].label}
        </Badge>{' '}
        {conflict.detail}
      </p>
      {changes !== null && <p className={styles.where}>{changes}</p>}
      {aside && (
        <p className={styles.where}>
          {asideText(aside)}
          {aside.note !== '' && `: ${aside.note}`}
        </p>
      )}
      {aside ? (
        <Button size="sm" variant="secondary" onClick={() => onTakeUp(conflict)}>
          Take it up again
        </Button>
      ) : (
        <Button size="sm" variant="secondary" icon={EyeOff} onClick={() => onPutAside(conflict)}>
          Put aside…
        </Button>
      )}
    </section>
  );
}

/** The ones somebody knows about already, looked up when they are asked for. */
export function PutAsideList({
  count,
  onOpenSubject,
  onTakeUp,
}: {
  count: number;
  onOpenSubject: (conflict: Conflict) => void;
  onTakeUp: (conflict: Conflict) => void;
}) {
  const [open, setOpen] = useState(false);
  const all = useAllConflicts(open);
  if (count === 0) return null;
  const { aside } = splitConflicts(all.data ?? []);

  return (
    <section className={styles.asides} aria-label="Put aside">
      <button
        type="button"
        className={styles.asideHead}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon icon={EyeOff} size={13} />
        {`Put aside: ${formatCount(count)}`}
        <span className={styles.where}>{open ? 'hide them' : 'show them'}</span>
      </button>
      {open && all.isError && (
        <ErrorState
          title="Those put aside could not be read"
          error={all.error}
          onRetry={() => void all.refetch()}
          size="compact"
        />
      )}
      {open && all.isPending && <Skeleton shape="block" height={64} />}
      {open &&
        aside.map((conflict) => (
          <article key={conflict.id} className={styles.card} data-aside>
            <header className={styles.head}>
              <Badge tone="idle" variant="soft">
                {KIND_WORDS[conflict.kind].label}
              </Badge>
              <span className={styles.subject}>{conflict.subject}</span>
              {conflict.lab && <span className={styles.where}>{labLabel(conflict.lab)}</span>}
              <span className={styles.actions}>
                {conflict.kind !== 'entered_twice' && (
                  <Button size="sm" variant="ghost" onClick={() => onOpenSubject(conflict)}>
                    Look at it
                  </Button>
                )}
                <Button size="sm" variant="ghost" onClick={() => onTakeUp(conflict)}>
                  Take it up again
                </Button>
              </span>
            </header>
            {conflict.dismissed && (
              <p className={styles.detail}>
                {asideText(conflict.dismissed)}
                {conflict.dismissed.note !== '' && `: ${conflict.dismissed.note}`}
              </p>
            )}
            <p className={styles.where}>{conflict.detail}</p>
          </article>
        ))}
    </section>
  );
}
