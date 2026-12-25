/**
 * Two radios paired by a person: for a link whose far end cannot be read, or
 * one Nocturne has not found by itself.
 */

import { useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import { useHasMethod, useRpc, useRpcMutation } from '@/api/hooks';
import type { RadioStatusPage } from '@/api/types/monitor';
import type { LinkSaveParams, RadioLink } from '@/api/types/radio';
import { Button } from '@/design/Button';
import { Combobox } from '@/design/Combobox';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import shared from '../Monitoring.module.css';
import { useDevices } from '../data';
import { whyNoneToChoose } from './coverage';
import { EMPTY_END, endInput, endProblem, pairProblem, type EndForm } from './linkForm';
import styles from './Radio.module.css';

export function PairDrawer({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [search] = useSearchParams();
  const [name, setName] = useState('');
  const [master, setMaster] = useState<EndForm>(EMPTY_END);
  const [slave, setSlave] = useState<EndForm>(EMPTY_END);
  const [tried, setTried] = useState(false);
  const save = useRpcMutation<RadioLink, LinkSaveParams>('radio.link.save', {
    invalidates: ['radio.'],
    errorToast: false,
  });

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
      description="Nocturne checks the pair against what it reads, says when the two disagree, and never rewrites it."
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
        />
        <End
          legend="Slave"
          hint="The end that looks for it: a station."
          value={slave}
          onChange={setSlave}
          problem={tried ? problems[1] : null}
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

function End({
  legend,
  hint,
  value,
  onChange,
  problem,
}: {
  legend: string;
  hint: string;
  value: EndForm;
  onChange: (next: EndForm) => void;
  problem: string | null;
}) {
  const { data: devices } = useDevices();
  const canList = useHasMethod('monitor.radio') === true;
  const radios = useRpc<RadioStatusPage>(
    'monitor.radio',
    { device_id: value.device_id },
    { enabled: canList && value.known && value.device_id !== null },
  );
  const found = radios.data?.rows ?? [];
  const read = radios.data?.coverage.devices.find((device) => device.device_id === value.device_id);
  const set = (patch: Partial<EndForm>) => onChange({ ...value, ...patch });

  return (
    <fieldset className={styles.end}>
      <legend>{legend}</legend>
      <p className={shared.hint}>{hint}</p>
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
