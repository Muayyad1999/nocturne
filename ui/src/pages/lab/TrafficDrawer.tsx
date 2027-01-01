/**
 * Background traffic: what is offered, what of it arrives, and the reason
 * when nothing does. It is the load the devices count, the monitoring draws
 * and the cables show.
 */

import { CircleCheck, OctagonExclamationPoint, Play, Plus, Trash } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type {
  FlowAdded,
  FlowRemoved,
  FlowRow,
  LabsFlowAddParams,
  LabsFlowRemoveParams,
  LabView,
} from '@/api/types/lab';
import { Button, IconButton } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { toast } from '@/design/Toast';
import { formatRate } from '@/lib/format';
import { Destination } from './Destination';
import { addressableNodes, nodeAddress } from './model';
import { flowOf, markingName, MARKINGS, patternWords, UNITS, type FlowDraft, type Shape } from './traffic';
import styles from './Drawers.module.css';

export interface TrafficDrawerProps {
  open: boolean;
  onClose: () => void;
  lab: LabView;
  onStart: () => void;
  starting: boolean;
}

export function TrafficDrawer({ open, onClose, lab, onStart, starting }: TrafficDrawerProps) {
  return (
    <Drawer
      open={open}
      onClose={onClose}
      size="lg"
      title="Traffic"
      description={`What keeps the cables of ${lab.name} busy. Each device on the way counts it.`}
    >
      {!lab.running ? (
        <EmptyState
          icon={Play}
          title="The lab is not running"
          description="Its traffic is kept with it and begins when the lab does."
          action={
            <Button variant="primary" icon={Play} loading={starting} onClick={onStart}>
              Start the lab
            </Button>
          }
        />
      ) : (
        <Flows lab={lab} />
      )}
    </Drawer>
  );
}

function Flows({ lab }: { lab: LabView }) {
  // Rates change with every second of the simulation, and nothing announces
  // them: they are read again while somebody looks.
  const flows = useRpc<FlowRow[]>('labs.flow.list', { lab_id: lab.id }, {
    refetchInterval: 2_000,
    invalidateOn: ['labs.changed'],
  });
  const add = useRpcMutation<FlowAdded, LabsFlowAddParams>('labs.flow.add', {
    invalidates: ['labs.flow.'],
    errorToast: 'The traffic was not added',
  });
  const remove = useRpcMutation<FlowRemoved, LabsFlowRemoveParams>('labs.flow.remove', {
    invalidates: ['labs.flow.'],
    errorToast: 'The traffic was not removed',
  });
  const rows = flows.data ?? [];

  return (
    <div className={styles.body}>
      <section aria-labelledby="lab-traffic-now">
        <header className={styles.sectionHead}>
          <h3 id="lab-traffic-now">Now</h3>
          {lab.speed === 0 && <span className={styles.quiet}>The lab is paused, and its traffic with it.</span>}
        </header>
        {flows.error ? (
          <ErrorState
            size="compact"
            title="The traffic could not be read"
            error={flows.error}
            onRetry={() => void flows.refetch()}
          />
        ) : flows.isPending ? (
          <p className={styles.quiet}>Reading the traffic…</p>
        ) : rows.length === 0 ? (
          <p className={styles.quiet}>
            There is none. The devices still talk to each other, but no cable carries any load.
          </p>
        ) : (
          <ul className={styles.rows}>
            {rows.map((row) => (
              <Flow
                key={row.id}
                row={row}
                removing={remove.isPending && remove.variables?.flow_id === row.id}
                onRemove={() =>
                  remove.mutate(
                    { lab_id: lab.id, flow_id: row.id },
                    {
                      onSuccess: ({ removed }) =>
                        removed &&
                        toast.success(`Removed ${row.flow.name}`, {
                          action: {
                            label: 'Undo',
                            onSelect: () => add.mutate({ lab_id: lab.id, flow: row.flow }),
                          },
                        }),
                    },
                  )
                }
              />
            ))}
          </ul>
        )}
      </section>
      <AddFlow lab={lab} />
    </div>
  );
}

function Flow({ row, removing, onRemove }: { row: FlowRow; removing: boolean; onRemove: () => void }) {
  const { flow, state } = row;
  const held = state.active && state.current_bps > 0 && state.delivered_bps < state.current_bps;
  return (
    <li>
      <span className={styles.flowState} data-state={!state.active ? 'none' : held ? 'part' : 'all'}>
        <Icon icon={state.active ? CircleCheck : OctagonExclamationPoint} size={16} />
      </span>
      <div className={styles.flow}>
        <b>{flow.name || `${flow.src} to ${flow.dst_ip}`}</b>
        <span>
          {flow.src} → <span className={styles.mono}>{flow.dst_ip}</span>, {formatRate(flow.bps)} {patternWords(flow.pattern)},{' '}
          {markingName(flow.dscp)}
        </span>
        <span className={styles.rates}>
          <span>
            Offered <b className={styles.mono}>{formatRate(state.current_bps)}</b>
          </span>
          <span data-short={held || !state.active || undefined}>
            Arrives <b className={styles.mono}>{formatRate(state.delivered_bps)}</b>
          </span>
        </span>
        {!state.active && state.reason && (
          <span className={styles.reason}>
            {flow.enabled ? state.reason : 'It is switched off.'}
          </span>
        )}
        {state.active && state.path.length > 0 && <span className={styles.path}>{state.path.join(' → ')}</span>}
      </div>
      <IconButton
        size="sm"
        icon={Trash}
        aria-label={`Remove the traffic ${flow.name}`}
        loading={removing}
        onClick={onRemove}
      />
    </li>
  );
}

const FRESH: FlowDraft = {
  src: '',
  dst: '',
  rate: '10',
  unit: '1000000',
  shape: 'steady',
  period: '60',
  on: '5',
  off: '20',
  dscp: '0',
};

const SHAPES: { value: Shape; label: string }[] = [
  { value: 'steady', label: 'Steady' },
  { value: 'waves', label: 'In waves' },
  { value: 'bursts', label: 'In bursts' },
];

function AddFlow({ lab }: { lab: LabView }) {
  const [draft, setDraft] = useState(FRESH);
  const [refused, setRefused] = useState<{ field: string; message: string } | null>(null);
  const add = useRpcMutation<FlowAdded, LabsFlowAddParams>('labs.flow.add', {
    invalidates: ['labs.flow.'],
    errorToast: false,
  });
  const senders = addressableNodes(lab.snapshot.nodes);
  const src = draft.src || senders[0]?.name || '';
  const change = (next: Partial<FlowDraft>) => {
    setRefused(null);
    setDraft({ ...draft, ...next });
  };
  const wrong = (field: string) => (refused?.field === field ? refused.message : undefined);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const described = flowOf({ ...draft, src });
    if ('wrong' in described) {
      setRefused({ field: described.field, message: described.wrong });
      return;
    }
    // Traffic goes to an address. A device is named for its own, and the line
    // in the list keeps the name.
    const typed = described.flow.dst_ip;
    const target = lab.snapshot.nodes.find((node) => node.name.toLowerCase() === typed.toLowerCase());
    const address = target ? nodeAddress(target) : typed;
    if (!address) {
      setRefused({ field: 'dst_ip', message: `${target?.name ?? typed} has no address to send anything to.` });
      return;
    }
    const flow = { ...described.flow, dst_ip: address, ...(target ? { name: `${src} to ${target.name}` } : {}) };
    add.mutate(
      { lab_id: lab.id, flow },
      {
        onSuccess: () => {
          setDraft({ ...draft, dst: '' });
          toast.success('Added the traffic');
        },
        onError: (error) => {
          const { field } = (error.details ?? {}) as { field?: string };
          setRefused({ field: field ?? '', message: error.message });
        },
      },
    );
  };

  const fields = ['src', 'dst_ip', 'bps', 'period', 'on', 'off'];
  const seconds = (field: 'period' | 'on' | 'off', label: string) => (
    <Field label={label} error={wrong(field)}>
      <Input
        inputMode="numeric"
        value={draft[field]}
        trailing="s"
        onChange={(event) => change({ [field]: event.target.value })}
      />
    </Field>
  );

  return (
    <form className={styles.form} onSubmit={submit} aria-labelledby="lab-traffic-add">
      <h3 id="lab-traffic-add">Add traffic</h3>
      <div className={styles.pair}>
        <Field label="From" error={wrong('src')}>
          <Select
            value={src}
            disabled={senders.length === 0}
            onChange={(event) => change({ src: event.target.value })}
            options={
              senders.length === 0
                ? [{ value: '', label: 'No device has an address' }]
                : senders.map((node) => ({ value: node.name, label: node.name }))
            }
          />
        </Field>
        <Field label="To" error={wrong('dst_ip')}>
          <Destination
            nodes={senders.filter((node) => node.name !== src)}
            value={draft.dst}
            onChange={(dst) => change({ dst })}
          />
        </Field>
        <Field label="How much" error={wrong('bps')}>
          <Input inputMode="decimal" value={draft.rate} onChange={(event) => change({ rate: event.target.value })} />
        </Field>
        <Field label="Unit">
          <Select value={draft.unit} onChange={(event) => change({ unit: event.target.value })} options={UNITS} />
        </Field>
        <Field label="How it comes">
          <Select
            value={draft.shape}
            onChange={(event) => change({ shape: event.target.value as Shape })}
            options={SHAPES}
          />
        </Field>
        {draft.shape === 'waves' && seconds('period', 'From wave to wave')}
        {draft.shape === 'bursts' && seconds('on', 'On for')}
        {draft.shape === 'bursts' && seconds('off', 'Then nothing for')}
        <Field label="Marking">
          <Select
            value={draft.dscp}
            onChange={(event) => change({ dscp: event.target.value })}
            options={MARKINGS.map(({ dscp, name, use }) => ({ value: String(dscp), label: `${name}, ${use}` }))}
          />
        </Field>
      </div>
      {refused && !fields.includes(refused.field) && (
        <p className={styles.refused} role="alert">
          {refused.message}
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" icon={Plus} loading={add.isPending}>
          Add
        </Button>
      </div>
    </form>
  );
}
