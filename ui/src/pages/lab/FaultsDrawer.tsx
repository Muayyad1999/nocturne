/**
 * What is broken in this lab on purpose, and a form to break something more.
 *
 * Everything in force stands at the top with the button that repairs it: a
 * fault that is forgotten is an hour lost to a problem that was never there.
 */

import type { UseQueryResult } from '@tanstack/react-query';
import { CircleCheck, Hammer, Play, Wrench } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { rpc } from '@/api/client';
import { toRpcError, type RpcError } from '@/api/errors';
import { useRpcMutation } from '@/api/hooks';
import type {
  Fault,
  FaultCleared,
  FaultInjected,
  FaultRow,
  LabsFaultClearParams,
  LabsFaultInjectParams,
  LabView,
} from '@/api/types/lab';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { toast } from '@/design/Toast';
import { cablesByName, faultOf, FAULTS, faultsFor, type FaultKind, type FaultTarget } from './faults';
import { portsOf } from './model';
import styles from './Drawers.module.css';

/** Repairs one fault or all of them, and offers to break the same again. */
export function useRepair(labId: string) {
  const clear = useRpcMutation<FaultCleared, LabsFaultClearParams>('labs.fault.clear', {
    invalidates: ['labs.'],
    errorToast: 'It was not repaired',
  });
  const undo = async (faults: readonly Fault[]) => {
    try {
      for (const fault of faults) await rpc<FaultInjected>('labs.fault.inject', { lab_id: labId, fault });
    } catch (error) {
      toast.error('Not everything was broken again', { description: toRpcError(error).message });
    }
  };
  const repaired = (title: string, rows: readonly FaultRow[]) =>
    toast.success(title, {
      action: { label: 'Break again', onSelect: () => void undo(rows.map((row) => row.fault)) },
    });
  return {
    /** The fault being repaired, `all` of them, or nothing. */
    busy: !clear.isPending
      ? null
      : clear.variables && 'fault_id' in clear.variables
        ? clear.variables.fault_id
        : 'all',
    one: (row: FaultRow) =>
      clear.mutate(
        { lab_id: labId, fault_id: row.id },
        { onSuccess: ({ cleared }) => cleared && repaired(`Repaired ${row.at}`, [row]) },
      ),
    all: (rows: readonly FaultRow[]) =>
      clear.mutate(
        { lab_id: labId, all: true },
        {
          onSuccess: ({ count }) =>
            count > 0 && repaired(count === 1 ? 'Repaired one fault' : `Repaired all ${count} faults`, rows),
        },
      ),
  };
}

export type Repair = ReturnType<typeof useRepair>;

export interface FaultsDrawerProps {
  open: boolean;
  onClose: () => void;
  lab: LabView;
  /** `labs.fault.list`, which the canvas reads too. */
  faults: UseQueryResult<FaultRow[], RpcError>;
  repair: Repair;
  /** The cable or device somebody chose to break, or none. */
  target: FaultTarget | null;
  onStart: () => void;
  starting: boolean;
}

export function FaultsDrawer({ open, onClose, lab, faults, repair, target, onStart, starting }: FaultsDrawerProps) {
  const rows = faults.data ?? [];
  return (
    <Drawer
      open={open}
      onClose={onClose}
      size="lg"
      title="Faults"
      description={`Break something in ${lab.name}, see what it does to the network, and repair it.`}
    >
      {!lab.running ? (
        <EmptyState
          icon={Play}
          title="The lab is not running"
          description="Only a running lab can be broken, and stopping it repairs everything."
          action={
            <Button variant="primary" icon={Play} loading={starting} onClick={onStart}>
              Start the lab
            </Button>
          }
        />
      ) : (
        <div className={styles.body}>
          <section aria-labelledby="lab-faults-standing">
            <header className={styles.sectionHead}>
              <h3 id="lab-faults-standing">Broken now</h3>
              {rows.length > 0 && (
                <Button
                  size="sm"
                  icon={Wrench}
                  loading={repair.busy === 'all'}
                  disabled={repair.busy !== null}
                  onClick={() => repair.all(rows)}
                >
                  Repair everything
                </Button>
              )}
            </header>
            {faults.error ? (
              <ErrorState
                size="compact"
                title="The faults could not be read"
                error={faults.error}
                onRetry={() => void faults.refetch()}
              />
            ) : faults.isPending ? (
              <p className={styles.quiet}>Reading what is broken…</p>
            ) : rows.length === 0 ? (
              <p className={styles.quiet}>
                <Icon icon={CircleCheck} size={14} /> Nothing. Whatever does not work here is how the lab is configured.
              </p>
            ) : (
              <ul className={styles.rows}>
                {rows.map((row) => (
                  <li key={row.id}>
                    <span className={styles.fault}>
                      <b>{sentence(row.at)}</b>
                      <span>{row.what}</span>
                    </span>
                    <Button
                      size="sm"
                      icon={Wrench}
                      aria-label={`Repair ${row.at}, ${row.what}`}
                      loading={repair.busy === row.id}
                      disabled={repair.busy !== null}
                      onClick={() => repair.one(row)}
                    >
                      Repair
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>
          {/* Another target is another form, filled in for it. */}
          <BreakForm key={target ? `${target.kind}-${target.id}` : 'any'} lab={lab} target={target} />
        </div>
      )}
    </Drawer>
  );
}

/** The lab writes places as the middle of a sentence: `the cable AS1 … – DS1 …`. */
function sentence(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function BreakForm({ lab, target }: { lab: LabView; target: FaultTarget | null }) {
  const choices = faultsFor(target);
  const [kind, setKind] = useState<FaultKind>(choices[0]?.kind ?? 'link_down');
  const [link, setLink] = useState(target?.kind === 'link' ? String(target.id) : '');
  const [node, setNode] = useState(target?.kind === 'node' ? String(target.id) : '');
  const [port, setPort] = useState('');
  const choice = FAULTS.find((candidate) => candidate.kind === kind);
  const [amount, setAmount] = useState(String(choice?.amount?.initial ?? ''));
  const [refused, setRefused] = useState<{ field: string; message: string } | null>(null);
  const inject = useRpcMutation<FaultInjected, LabsFaultInjectParams>('labs.fault.inject', {
    invalidates: ['labs.'],
    errorToast: false,
  });

  const cables = cablesByName(lab.snapshot);
  const nodes = [...lab.snapshot.nodes].sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }));
  const chosen = lab.snapshot.nodes.find((one) => String(one.id) === node);
  // What a cable can be in: a VLAN interface counts no CRC errors.
  const free = chosen ? portsOf(lab, chosen.name).free : [];
  const ports = chosen?.interfaces.filter((one) => one.link != null || free.includes(one.name)) ?? [];
  const wrong = (field: string) => (refused?.field === field ? refused.message : undefined);
  const edited = () => setRefused(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const described = faultOf({
      kind,
      link: link === '' ? null : Number(link),
      node: node === '' ? null : Number(node),
      port: port || null,
      amount,
    });
    if ('missing' in described) {
      setRefused({ field: described.field, message: described.missing });
      return;
    }
    inject.mutate(
      { lab_id: lab.id, fault: described.fault },
      {
        onSuccess: ({ replaced }) =>
          toast.success(replaced ? 'Changed what is broken there' : 'Broken', {
            description: 'It is marked on the canvas until it is repaired or the lab stops.',
          }),
        onError: (error: RpcError) => {
          const { field } = (error.details ?? {}) as { field?: string };
          setRefused({ field: field ?? '', message: error.message });
        },
      },
    );
  };

  const shown = ['link', 'node', 'interface', choice?.amount?.field];
  return (
    <form className={styles.form} onSubmit={submit} aria-labelledby="lab-faults-break">
      <h3 id="lab-faults-break">Break something</h3>
      <Field label="What goes wrong" hint={choice?.hint}>
        <Select
          value={kind}
          onChange={(event) => {
            const next = event.target.value as FaultKind;
            setKind(next);
            setAmount(String(FAULTS.find((one) => one.kind === next)?.amount?.initial ?? ''));
            edited();
          }}
          options={choices.map((one) => ({ value: one.kind, label: one.label }))}
        />
      </Field>
      <div className={styles.pair}>
        {choice?.place === 'cable' && (
          <Field label="Cable" error={wrong('link')}>
            <Select
              value={link}
              onChange={(event) => {
                setLink(event.target.value);
                edited();
              }}
              options={[
                { value: '', label: cables.length === 0 ? 'This lab has no cable' : 'Choose a cable' },
                ...cables.map((cable) => ({ value: String(cable.id), label: cable.name })),
              ]}
            />
          </Field>
        )}
        {(choice?.place === 'device' || choice?.place === 'port') && (
          <Field label="Device" error={wrong('node')}>
            <Select
              value={node}
              onChange={(event) => {
                setNode(event.target.value);
                setPort('');
                edited();
              }}
              options={[
                { value: '', label: nodes.length === 0 ? 'This lab is empty' : 'Choose a device' },
                ...nodes.map((one) => ({ value: String(one.id), label: one.name })),
              ]}
            />
          </Field>
        )}
        {choice?.place === 'port' && (
          <Field label="Port" error={wrong('interface')}>
            <Select
              value={port}
              disabled={node === ''}
              onChange={(event) => {
                setPort(event.target.value);
                edited();
              }}
              options={[
                { value: '', label: 'Choose a port' },
                ...ports.map((one) => ({
                  value: one.name,
                  label: one.link == null ? `${one.short} (nothing plugged in)` : one.short,
                })),
              ]}
            />
          </Field>
        )}
        {choice?.amount && (
          <Field label={choice.amount.label} error={wrong(choice.amount.field)}>
            <Input
              inputMode="numeric"
              value={amount}
              onChange={(event) => {
                setAmount(event.target.value);
                edited();
              }}
            />
          </Field>
        )}
      </div>
      {refused && !shown.includes(refused.field) && (
        <p className={styles.refused} role="alert">
          {refused.message}
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" icon={Hammer} loading={inject.isPending}>
          Break it
        </Button>
      </div>
    </form>
  );
}
