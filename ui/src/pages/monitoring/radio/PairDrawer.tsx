/**
 * Two radios paired by a person: for a link whose far end cannot be read, or
 * one Nocturne has not found by itself.
 */

import { useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type { RadioStatus, RadioStatusPage } from '@/api/types/monitor';
import type { LinkSaveParams, RadioLink } from '@/api/types/radio';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { TimeAgo } from '@/design/TimeAgo';
import shared from '../Monitoring.module.css';
import { useDevices } from '../data';
import { whyNoneToChoose } from './coverage';
import { useTypesReadRadios } from './data';
import {
  endInput,
  endProblem,
  onlyPeer,
  pairProblem,
  startingEnds,
  type EndForm,
  type KnownPeer,
  type PairFrom,
} from './linkForm';
import styles from './Radio.module.css';

/** `from`: the radio the form is opened for, already in its place. */
export function PairDrawer({ from = null, onClose }: { from?: PairFrom | null; onClose: () => void }) {
  const navigate = useNavigate();
  const [search] = useSearchParams();
  const [name, setName] = useState('');
  const [master, setMaster] = useState<EndForm>(() => startingEnds(from)[0]);
  const [slave, setSlave] = useState<EndForm>(() => startingEnds(from)[1]);
  const [tried, setTried] = useState(false);
  const save = useRpcMutation<RadioLink, LinkSaveParams>('radio.link.save', {
    invalidates: ['radio.'],
    errorToast: false,
  });

  const canCheck = useTypesReadRadios().any !== false;

  const heardBy = { master: useRadiosOf(master).data?.rows, slave: useRadiosOf(slave).data?.rows };
  const problems = [endProblem(master), endProblem(slave)] as const;
  const together = pairProblem(master, slave);

  const submit = () => {
    setTried(true);
    if (problems[0] || problems[1] || together) return;
    save.mutate(
      { ...(name.trim() ? { name: name.trim() } : {}), ends: [endInput(master), endInput(slave)] },
      {
        onSuccess: (link) => {
          const next = new URLSearchParams(search);
          next.set('link', link.id);
          onClose();
          void navigate({ search: next.toString() });
        },
      },
    );
  };

  return (
    <Drawer
      open
      onClose={onClose}
      title="Pair two radios by hand"
      description={
        canCheck
          ? 'Nocturne checks the pair against what it reads, says when the two disagree, and never rewrites it.'
          : 'This version of Nocturne cannot read radios yet, so the pair is kept as you enter it and checked against nothing.'
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" loading={save.isPending} onClick={submit}>
            Pair them
          </Button>
        </>
      }
    >
      <div className={shared.form}>
        <End
          legend="Master"
          hint="The end that sets the channel: an access point or a bridge."
          value={master}
          onChange={setMaster}
          problem={tried ? problems[0] : null}
          peer={offered(master, slave, heardBy.slave)}
        />
        <End
          legend="Slave"
          hint="The end that looks for it: a station."
          value={slave}
          onChange={setSlave}
          problem={tried ? problems[1] : null}
          peer={offered(slave, master, heardBy.master)}
        />
        <Field label="Name" hint="Left empty, the link is called by the names of its two ends.">
          <Input value={name} onChange={(event) => setName(event.target.value)} maxLength={120} />
        </Field>
        {tried && together && (
          <p className={shared.error} role="alert">
            {together}
          </p>
        )}
        {save.error && (
          <p className={shared.error} role="alert">
            Not paired: {save.error.message}
          </p>
        )}
      </div>
    </Drawer>
  );
}

/** The radios of the device an end is on, as last read. */
function useRadiosOf({ known, device_id }: EndForm) {
  const canList = useHasMethod('monitor.radio') === true;
  return useRpc<RadioStatusPage>('monitor.radio', { device_id }, { enabled: canList && known && device_id !== null });
}

/** What can be put into `end` from what the other end last heard, until something else stands there. */
function offered(end: EndForm, other: EndForm, radios: readonly RadioStatus[] | undefined): KnownPeer | null {
  const empty = end.known ? end.device_id === null : end.mac.trim() === '';
  return empty && radios ? onlyPeer(other, radios) : null;
}

function End({
  legend,
  hint,
  value,
  onChange,
  problem,
  peer,
}: {
  legend: string;
  hint: string;
  value: EndForm;
  onChange: (next: EndForm) => void;
  problem: string | null;
  /** The one radio the other end is connected to. */
  peer: KnownPeer | null;
}) {
  const { data: devices } = useDevices();
  const canList = useHasMethod('monitor.radio') === true;
  const radios = useRadiosOf(value);
  const found = radios.data?.rows ?? [];
  const read = radios.data?.coverage.devices.find((device) => device.device_id === value.device_id);
  const set = (patch: Partial<EndForm>) => onChange({ ...value, ...patch });

  return (
    <fieldset className={styles.end}>
      <legend>{legend}</legend>
      <p className={shared.hint}>{hint}</p>
      {peer && (
        <div className={styles.offer}>
          <span>
            The other end is connected to {peer.seen_as ? `${peer.seen_as}, ` : ''}
            <span className={styles.mac}>{peer.mac}</span>, and to nothing else (<TimeAgo at={peer.at} />).
          </span>
          <Button
            size="sm"
            onClick={() => onChange({ ...value, known: false, mac: peer.mac, seen_as: peer.seen_as })}
          >
            Use this radio
          </Button>
        </div>
      )}
      <Select
        size="sm"
        aria-label={`Where the ${legend.toLowerCase()} is`}
        value={value.known ? 'known' : 'other'}
        onChange={(event) => set({ known: event.target.value === 'known' })}
        options={[
          { value: 'known', label: 'On a device in the inventory' },
          { value: 'other', label: 'Not in the inventory' },
        ]}
      />
      {value.known ? (
        <>
          <Field label="Device" error={problem && !value.device_id ? problem : undefined} required>
            <Combobox
              options={(devices ?? []).map((device) => ({
                value: device.id,
                label: device.name,
                description: [device.site, device.address, device.lab ? 'lab' : ''].filter(Boolean).join(' · '),
              }))}
              value={value.device_id}
              onChange={(device_id) => set({ device_id, interface: '' })}
              placeholder="Name, site or address"
            />
          </Field>
          <Field
            label="Radio interface"
            hint={
              value.device_id && canList && radios.isSuccess && found.length === 0
                ? whyNoneToChoose(read?.state)
                : 'As the device names it.'
            }
            error={problem && value.device_id ? problem : undefined}
            required
          >
            {found.length > 0 ? (
              <Select
                value={value.interface}
                onChange={(event) => set({ interface: event.target.value })}
                options={[
                  { value: '', label: 'Choose a radio' },
                  ...found.map((radio) => ({ value: radio.interface, label: `${radio.interface} (${radio.role})` })),
                  // The one this form was opened for can be missing from the monitor's list: it is chosen all the same.
                  ...(value.interface && !found.some((radio) => radio.interface === value.interface)
                    ? [{ value: value.interface, label: value.interface }]
                    : []),
                ]}
              />
            ) : (
              <Input mono value={value.interface} onChange={(event) => set({ interface: event.target.value })} placeholder="wlan1" />
            )}
          </Field>
        </>
      ) : (
        <>
          <Field label="MAC address of its radio" error={problem ?? undefined} required>
            <Input mono value={value.mac} onChange={(event) => set({ mac: event.target.value })} placeholder="48:8F:5A:11:22:33" />
          </Field>
          <Field label="What to call it">
            <Input value={value.seen_as} onChange={(event) => set({ seen_as: event.target.value })} maxLength={120} />
          </Field>
        </>
      )}
    </fieldset>
  );
}
