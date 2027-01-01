/**
 * What is selected on the canvas, in words: a device and its ports, or a
 * cable and its lights.
 *
 * It reports the simulator's own state and nothing else. A port with no
 * address has no address here; a lab with no nodes says it is empty rather
 * than offering an imaginary one.
 */

import { Cable, Columns2, Hammer, KeyRound, MousePointerClick, Pencil, Power, Table2, Terminal, Trash, Unplug, Wrench } from 'lucide-react';
import type { FaultRow, LabView, ModelInfo, NodeView } from '@/api/types/lab';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { Icon } from '@/design/Icon';
import { StatusDot } from '@/design/StatusDot';
import { formatRate } from '@/lib/format';
import type { Selection } from './Canvas';
import { faultsAt, sentence, type FaultTarget } from './faults';
import styles from './Inspector.module.css';
import {
  interfaceState,
  kindIcon,
  kindLabel,
  lightColor,
  lightLabel,
  nodeAddress,
  nodeIndex,
  portLabel,
  portsOf,
  withLights,
  type LinkLights,
} from './model';
import { linesWords } from './twin';

export interface InspectorProps {
  lab: LabView;
  /** The catalog, for the names of the models; `undefined` while it is on its way. */
  models: readonly ModelInfo[] | undefined;
  lights: LinkLights;
  selection: Selection;
  onConsole: (node: NodeView) => void;
  onPower: (node: NodeView) => void;
  onRename: (node: NodeView) => void;
  onDelete: (node: NodeView) => void;
  onTables: (node: NodeView) => void;
  /** Shows a copied node beside the device it was made from. */
  onCompare: (node: NodeView) => void;
  onCableFrom: (node: NodeView) => void;
  onRemoveLink: (id: number) => void;
  faults: readonly FaultRow[];
  onBreak: (target: FaultTarget) => void;
  onRepair: (fault: FaultRow) => void;
  /** A fault is being repaired: one at a time. */
  repairing: boolean;
  busy: boolean;
  /** The node whose console is being opened, if any: opening one starts a stopped lab. */
  opening: string | null;
}

export function Inspector(props: InspectorProps) {
  const { lab, selection } = props;

  if (selection?.kind === 'node') {
    const node = lab.snapshot.nodes.find((candidate) => candidate.name === selection.name);
    if (node) return <NodePanel {...props} node={node} />;
  }
  if (selection?.kind === 'link') {
    const link = lab.snapshot.links.find((candidate) => candidate.id === selection.id);
    if (link) return <LinkPanel {...props} link={withLights(link, props.lights)} />;
  }

  return (
    <div className={styles.inspector}>
      <EmptyState
        icon={MousePointerClick}
        size="compact"
        title="Nothing selected"
        description={
          lab.snapshot.nodes.length === 0
            ? 'This lab is empty. Add a device from the palette on the left, then cable two of them together.'
            : 'Click a device or a cable on the canvas to see what the simulator says about it.'
        }
      />
      {lab.login && (
        <p className={styles.login}>
          <Icon icon={KeyRound} size={13} />
          <span>
            Nocturne logs in to these devices by itself, as <b>{lab.login.username}</b>. The password is in
            the vault, as “{lab.login.credential}”.
          </span>
        </p>
      )}
    </div>
  );
}

/** What is broken here on purpose, each with its repair. */
function Broken({ faults, onRepair, repairing }: Pick<InspectorProps, 'faults' | 'onRepair' | 'repairing'>) {
  if (faults.length === 0) return null;
  return (
    <div className={styles.broken} role="group" aria-label="Broken on purpose">
      <b>Broken on purpose</b>
      <ul>
        {faults.map((row) => (
          <li key={row.id}>
            <span>{sentence(row.what)}</span>
            <Button
              size="sm"
              icon={Wrench}
              aria-label={`Repair ${row.at}, ${row.what}`}
              disabled={repairing}
              onClick={() => onRepair(row)}
            >
              Repair
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function NodePanel({
  lab,
  models,
  node,
  opening,
  onConsole,
  onPower,
  onRename,
  onDelete,
  onTables,
  onCompare,
  onCableFrom,
  faults,
  onBreak,
  onRepair,
  repairing,
  busy,
}: InspectorProps & { node: NodeView }) {
  const here: FaultTarget = { kind: 'node', id: node.id };
  const index = nodeIndex(lab.snapshot.nodes);
  const address = nodeAddress(node);
  const ports = portsOf(lab, node.name);
  const copy = lab.copies[node.name];
  const unsaved = lab.unsaved_nodes.includes(node.name);
  const hasConsole = node.cli !== 'none';
  const deviceId = lab.devices[node.name];

  return (
    <div className={styles.inspector}>
      <header className={styles.header}>
        <span className={styles.avatar}>
          <Icon icon={kindIcon(node.kind)} size={18} />
        </span>
        <div className={styles.heading}>
          <h2 className={styles.title}>{node.name}</h2>
          <p className={styles.subtitle}>
            {models?.find((model) => model.id === node.model)?.label ?? kindLabel(node.kind)}
          </p>
        </div>
      </header>

      <div className={styles.badges}>
        {lab.running ? (
          <Badge tone={node.powered ? 'ok' : 'idle'}>{node.powered ? 'Powered on' : 'Powered off'}</Badge>
        ) : (
          <Badge tone="idle">{node.powered ? 'Lab stopped' : 'Lab stopped, powered off'}</Badge>
        )}
        {unsaved && (
          <Badge tone="warn" title="A stop would lose this device's running configuration">
            Unsaved
          </Badge>
        )}
        {!hasConsole && <Badge tone="idle">No command line</Badge>}
      </div>

      <Broken faults={faultsAt(faults, here)} onRepair={onRepair} repairing={repairing} />

      <dl className={styles.facts}>
        <dt>Hostname</dt>
        <dd className={styles.mono}>{node.hostname}</dd>
        <dt>Address</dt>
        <dd className={styles.mono}>{address ?? 'none'}</dd>
        <dt>Free ports</dt>
        <dd>
          {ports.total === 0 ? 'none' : `${ports.free.length} of ${ports.total}`}
        </dd>
        {deviceId && (
          <>
            <dt>Inventory</dt>
            <dd className={styles.mono} title="What this node is called in the inventory">
              {lab.name}/{node.name}
            </dd>
          </>
        )}
        {copy && (
          <>
            <dt>Copy of</dt>
            <dd>{copy.device}</dd>
          </>
        )}
        {deviceId && lab.login && (
          <>
            <dt>Login</dt>
            <dd title={`The password is in the vault, as “${lab.login.credential}”`}>{lab.login.username}</dd>
          </>
        )}
      </dl>

      {copy && (
        <div className={styles.copy}>
          <p>
            It took {linesWords(copy)} of the configuration
            {copy.missing.length === 0 ? '.' : ', and does not have:'}
          </p>
          {copy.missing.length > 0 && (
            <ul>
              {copy.missing.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          )}
          {copy.opened.length > 0 && (
            <p>
              The login of {copy.device} does not work on it, so its console asks for none (
              <span className={styles.mono}>{copy.opened.join(', ')}</span>).
            </p>
          )}
          <Button size="sm" icon={Columns2} onClick={() => onCompare(node)}>
            Beside {copy.device}…
          </Button>
        </div>
      )}

      <div className={styles.actions}>
        <Button
          size="sm"
          icon={Terminal}
          loading={opening === node.name}
          disabled={!hasConsole || busy}
          title={hasConsole ? undefined : 'This model has no command line to open a console on'}
          onClick={() => onConsole(node)}
        >
          Console
        </Button>
        <Button size="sm" icon={Cable} disabled={busy || (ports.free.length === 0 && !ports.console)} onClick={() => onCableFrom(node)}>
          Cable…
        </Button>
        <Button size="sm" icon={Table2} disabled={!lab.running || busy} onClick={() => onTables(node)}>
          Tables
        </Button>
        <Button size="sm" icon={Power} disabled={busy} onClick={() => onPower(node)}>
          {node.powered ? 'Power off' : 'Power on'}
        </Button>
        <Button size="sm" icon={Pencil} disabled={busy} onClick={() => onRename(node)}>
          Rename
        </Button>
        <Button size="sm" icon={Hammer} disabled={!lab.running} onClick={() => onBreak(here)}>
          Break…
        </Button>
        <Button size="sm" variant="danger" icon={Trash} disabled={busy} onClick={() => onDelete(node)}>
          Delete
        </Button>
      </div>

      <h3 className={styles.sectionTitle}>Interfaces</h3>
      <ul className={styles.ports}>
        {node.interfaces.map((port) => {
          const link = port.link == null ? null : lab.snapshot.links.find((item) => item.id === port.link);
          const peerId = link ? (link.a === node.id ? link.b : link.a) : null;
          const peer = peerId == null ? null : index.get(peerId);
          const peerIf = link ? (link.a === node.id ? link.b_if : link.a_if) : '';
          return (
            <li key={port.name} className={styles.port}>
              <StatusDot
                tone={lab.running && port.oper_up ? 'ok' : lab.running && port.admin_up ? 'crit' : 'idle'}
              />
              <span className={styles.portName}>{port.short}</span>
              {/* Up and down are for a lab that runs; what is configured stays true. */}
              <span className={styles.portState}>
                {lab.running || !port.admin_up ? interfaceState(port) : ''}
              </span>
              <span className={styles.portDetail}>
                {port.ip ?? (port.mode || '—')}
                {peer && (
                  <>
                    {' · '}
                    <span className={styles.mono}>
                      {peer.name} {portLabel(peer, peerIf)}
                    </span>
                  </>
                )}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function LinkPanel({
  lab,
  link,
  onRemoveLink,
  faults,
  onBreak,
  onRepair,
  repairing,
  busy,
}: InspectorProps & { link: ReturnType<typeof withLights> }) {
  const here: FaultTarget = { kind: 'link', id: link.id };
  const index = nodeIndex(lab.snapshot.nodes);
  const a = index.get(link.a);
  const b = index.get(link.b);

  return (
    <div className={styles.inspector}>
      <header className={styles.header}>
        <span className={styles.avatar}>
          <Icon icon={Cable} size={18} />
        </span>
        <div className={styles.heading}>
          <h2 className={styles.title}>
            {a?.name ?? '?'} ↔ {b?.name ?? '?'}
          </h2>
          <p className={styles.subtitle}>{link.cable === 'auto' ? 'Cable' : `${link.cable} cable`}</p>
        </div>
      </header>

      <div className={styles.badges}>
        {lab.running ? (
          <Badge tone={link.up ? 'ok' : 'crit'}>{link.up ? 'Up' : 'Down'}</Badge>
        ) : (
          <Badge tone="idle">Lab stopped</Badge>
        )}
      </div>

      <Broken faults={faultsAt(faults, here)} onRepair={onRepair} repairing={repairing} />

      <dl className={styles.facts}>
        <dt>{a?.name ?? 'End A'}</dt>
        <dd className={styles.light}>
          <span className={styles.lamp} style={{ background: lightColor(link.a_light) }} aria-hidden="true" />
          <span className={styles.mono}>{portLabel(a, link.a_if)}</span> — {lightLabel(link.a_light)}
        </dd>
        <dt>{b?.name ?? 'End B'}</dt>
        <dd className={styles.light}>
          <span className={styles.lamp} style={{ background: lightColor(link.b_light) }} aria-hidden="true" />
          <span className={styles.mono}>{portLabel(b, link.b_if)}</span> — {lightLabel(link.b_light)}
        </dd>
        <dt>Traffic</dt>
        <dd className={styles.mono}>
          {formatRate(link.bps_ab)} → · ← {formatRate(link.bps_ba)}
        </dd>
      </dl>

      <div className={styles.actions}>
        <Button size="sm" icon={Hammer} disabled={!lab.running} onClick={() => onBreak(here)}>
          Break…
        </Button>
        <Button size="sm" variant="danger" icon={Unplug} disabled={busy} onClick={() => onRemoveLink(link.id)}>
          Remove cable
        </Button>
      </div>
    </div>
  );
}
