/**
 * *Send a test packet*: what takes the place of the palette while packets are
 * followed. It is `labs.trace`, and what it starts is a real packet of the
 * simulation: it waits for ARP, obeys access lists and can be lost.
 */

import { Send } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { useRpcMutation } from '@/api/hooks';
import type { LabsTraceParams, LabView, TraceStarted } from '@/api/types/lab';
import { Button } from '@/design/Button';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Destination } from './Destination';
import { addressableNodes, likelySender, nodeNamed } from './model';
import styles from './Packets.module.css';

export interface TestPacketDraft {
  from: string;
  to: string;
  pdu: 'icmp' | 'tcp' | 'udp';
  port: string;
}

export const NO_TEST_PACKET: TestPacketDraft = { from: '', to: '', pdu: 'icmp', port: '80' };

export interface TestPacketProps {
  lab: LabView;
  draft: TestPacketDraft;
  onDraft: (draft: TestPacketDraft) => void;
  /** The simulator took it: everything of this packet carries `trace`. */
  onSent: (trace: number) => void;
}

/** A port somebody typed, or null when it is none. */
function portOf(text: string): number | null {
  const value = Number(text);
  return /^\d{1,5}$/.test(text.trim()) && value >= 1 && value <= 65_535 ? value : null;
}

export function TestPacket({ lab, draft, onDraft, onSent }: TestPacketProps) {
  const [refused, setRefused] = useState<{ field: string; message: string } | null>(null);
  const send = useRpcMutation<TraceStarted, LabsTraceParams>('labs.trace', { errorToast: false });
  const senders = addressableNodes(lab.snapshot.nodes);
  const from = draft.from || likelySender(senders)?.name || '';

  const change = (next: Partial<TestPacketDraft>) => {
    setRefused(null);
    onDraft({ ...draft, ...next });
  };
  const wrong = (field: string) => (refused?.field === field ? refused.message : undefined);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const port = portOf(draft.port);
    if (!from) return setRefused({ field: 'from', message: 'No device here has an address to send from.' });
    if (!draft.to.trim()) return setRefused({ field: 'to', message: 'Choose a device, or type an address.' });
    if (draft.pdu !== 'icmp' && port === null) {
      return setRefused({ field: 'port', message: 'A number from 1 to 65535.' });
    }
    send.mutate(
      {
        lab_id: lab.id,
        from,
        to: nodeNamed(lab.snapshot.nodes, draft.to)?.name ?? draft.to.trim(),
        pdu: draft.pdu,
        ...(draft.pdu !== 'icmp' && port !== null ? { port } : {}),
      },
      {
        onSuccess: ({ trace_id }) => {
          setRefused(null);
          onSent(trace_id);
        },
        onError: (error) => {
          const { field } = (error.details ?? {}) as { field?: string };
          setRefused({ field: field ?? '', message: error.message });
        },
      },
    );
  };

  return (
    <form className={styles.test} onSubmit={submit} aria-label="Send a test packet">
      <h2>Send a test packet</h2>
      <Field label="From" error={wrong('from')}>
        <Select
          size="sm"
          value={from}
          onChange={(event) => change({ from: event.target.value })}
          disabled={senders.length === 0}
          options={
            senders.length === 0
              ? [{ value: '', label: 'No device has an address' }]
              : senders.map((node) => ({ value: node.name, label: node.name }))
          }
        />
      </Field>
      <Field label="To" error={wrong('to')}>
        <Destination
          size="sm"
          nodes={senders.filter((node) => node.name !== from)}
          value={draft.to}
          onChange={(to) => change({ to })}
        />
      </Field>
      <Field label="What">
        <Select
          size="sm"
          value={draft.pdu}
          onChange={(event) => change({ pdu: event.target.value as TestPacketDraft['pdu'] })}
          options={[
            { value: 'icmp', label: 'Ping (ICMP)' },
            { value: 'tcp', label: 'TCP to a port' },
            { value: 'udp', label: 'UDP to a port' },
          ]}
        />
      </Field>
      {draft.pdu !== 'icmp' && (
        <Field label="Port" error={wrong('port')}>
          <Input
            size="sm"
            inputMode="numeric"
            value={draft.port}
            onChange={(event) => change({ port: event.target.value })}
          />
        </Field>
      )}
      {refused && !['from', 'to', 'port'].includes(refused.field) && (
        <p className={styles.refused} role="alert">
          {refused.message}
        </p>
      )}
      <Button
        type="submit"
        size="sm"
        variant="primary"
        icon={Send}
        loading={send.isPending}
        disabled={!lab.running}
        title={lab.running ? undefined : 'The lab is not running'}
      >
        Send
      </Button>
    </form>
  );
}
