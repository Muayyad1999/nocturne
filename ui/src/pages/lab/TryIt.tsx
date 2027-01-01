/**
 * What can be tried now, in three lines: log in to a switch, cut a cable, ask
 * where a PC is. It stands on the Overview while a demo network runs, until
 * somebody puts it away.
 *
 * Every line is true of the lab that is running. The switch and the cable are
 * picked from it (`suggestions.ts`), and a PC is only offered once `locate.host`
 * has found it: that needs the ARP and MAC tables the engine reads when the
 * demo runs for the first time, and the line says so while it waits.
 */

import { useQuery } from '@tanstack/react-query';
import { Cable, MapPin, Terminal, X } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { rpc } from '@/api/client';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { Job } from '@/api/types/core';
import type { LabSummary, LabView } from '@/api/types/lab';
import type { Located, LocateParams } from '@/api/types/topology';
import { IconButton } from '@/design/Button';
import { Card } from '@/design/Card';
import { Icon, type LucideIcon } from '@/design/Icon';
import { readStored, storageKey, writeStored } from '@/lib/storage';
import styles from './TryIt.module.css';
import { cableLink, consoleLink, hostLink, whatToTry, type Host } from './suggestions';

/** The id `labs.examples` lists the demo campus with. */
const DEMO = 'demo';
const PUT_AWAY = storageKey('lab.tryit.away');
const isText = (value: unknown): value is string => typeof value === 'string';

export function TryIt() {
  const has = useHasMethod('labs.list');
  const labs = useRpc<LabSummary[]>('labs.list', undefined, {
    enabled: has === true,
    invalidateOn: ['labs.changed'],
  });
  const [away, setAway] = useState(() => readStored(PUT_AWAY, isText));
  const demo = labs.data?.find((lab) => lab.example === DEMO && lab.running);
  if (!demo || away === demo.id) return null;
  return (
    <Running
      key={demo.id}
      id={demo.id}
      onAway={() => {
        writeStored(PUT_AWAY, demo.id);
        setAway(demo.id);
      }}
    />
  );
}

function Running({ id, onAway }: { id: string; onAway: () => void }) {
  const lab = useRpc<LabView>('labs.get', { id }, { invalidateOn: ['labs.changed'] });
  if (!lab.data) return null;
  const { login, cable, hosts } = whatToTry(lab.data);

  return (
    <Card className={styles.card} role="region" aria-labelledby="lab-tryit">
      <header className={styles.head}>
        <h2 id="lab-tryit">{lab.data.name} is running. Three things to try now</h2>
        <IconButton size="sm" variant="ghost" icon={X} aria-label="Put this away" onClick={onAway} />
      </header>
      <ol className={styles.lines}>
        {login && (
          <Line icon={Terminal} to={consoleLink(id, login)} title={`Log in to the switch ${login}`}>
            Its console opens in the lab. Type <code>enable</code>, then <code>show vlan brief</code>.
          </Line>
        )}
        {cable && (
          <Line
            icon={Cable}
            to={cableLink(id, cable.id)}
            title={`Cut the cable between ${cable.from} and ${cable.to}`}
          >
            It is selected in the lab: press Remove cable. {cable.from} keeps its second way, through{' '}
            {cable.other}.
          </Line>
        )}
        <WhereIs labId={id} hosts={hosts} />
      </ol>
    </Card>
  );
}

/** The third line, which has to wait for what it is about. */
function WhereIs({ labId, hosts }: { labId: string; hosts: Host[] }) {
  const has = useHasMethod('locate.host');
  const reading = useRpc<Job[]>(
    'jobs.list',
    { kind: 'labs.first_read', state: 'running', limit: 1 },
    { invalidateOn: ['jobs.changed'] },
  );
  const job = reading.data?.[0];
  const ready = has === true && reading.data !== undefined && !job;
  // The first of them that a switch has seen. Which ones have spoken lately
  // is for the network to say; the order is the lab's, so the line holds still.
  const found = useQuery({
    queryKey: ['lab.tryit.host', labId, hosts.map((host) => host.address)],
    enabled: ready && hosts.length > 0,
    queryFn: async (): Promise<Host | null> => {
      for (const host of hosts) {
        // In this lab, whatever else has the same address.
        const params: LocateParams = { query: host.address, lab_id: labId };
        const answer = await rpc<Located>('locate.host', params).catch(() => null);
        if (answer?.best != null) return host;
      }
      return null;
    },
  });

  if (has !== true || hosts.length === 0) return null;
  const host = found.data;
  if (host) {
    return (
      <Line icon={MapPin} to={hostLink(labId, host.address)} title={`Ask where ${host.name} is plugged in`}>
        The map looks for {host.address} and names the switch and the port.
      </Line>
    );
  }
  if (host === null) {
    return (
      <Line icon={MapPin} to="/topology" title="Ask where a PC is plugged in">
        No switch had seen one when it was last read. Collect again on the map, then type the address of{' '}
        {hosts[0]?.name}, {hosts[0]?.address}.
      </Line>
    );
  }
  return (
    <Line icon={MapPin} title="Ask where a PC is plugged in">
      {job && job.total > 0
        ? `As soon as the devices have been read for the first time: ${job.message || 'under way'}.`
        : 'As soon as the devices have been read for the first time.'}
    </Line>
  );
}

function Line({
  icon,
  title,
  to,
  children,
}: {
  icon: LucideIcon;
  title: string;
  /** Left out while there is nothing at the other end yet. */
  to?: string;
  children: ReactNode;
}) {
  return (
    <li className={styles.line}>
      <Icon icon={icon} size={16} />
      <div>
        {to ? (
          <Link to={to} className={styles.title}>
            {title}
          </Link>
        ) : (
          <span className={styles.title} data-waiting>
            {title}
          </span>
        )}
        <p>{children}</p>
      </div>
    </li>
  );
}
