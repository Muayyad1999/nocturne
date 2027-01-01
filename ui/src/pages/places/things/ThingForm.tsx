/** What one can write about a thing: a new one nobody can read, or one that is there. */

import { useMemo, useState, type FormEvent } from 'react';
import { useRpc } from '@/api/hooks';
import type { Interface, Stored } from '@/api/types/core';
import type { Gear, GearKind, Op, Ref } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Textarea } from '@/design/Textarea';
import { useDoor } from '../door/useDoor';
import { useLate } from '../door/useLate';
import { type Holder, holderIn, suggestHolders, suggestPorts } from '../set/hangsOn';
import { portsText } from '../set/sheet';
import { isNetwork, useThings } from '../set/useThings';
import { changed, linesOf, sameList } from '../shared/changes';
import { nameProblem } from '../shared/fold';
import { GEAR_LABELS } from '../shared/kinds';
import { OwnFields, ownChanges, ownTexts } from '../shared/OwnFields';
import type { Placed, Places } from '../shared/places';
import { Suggest } from '../shared/Suggest';
import { apart } from '../shared/text';
import { type Use, useSettings } from '../shared/useSettings';
import styles from './ThingForm.module.css';

const KINDS = (Object.entries(GEAR_LABELS) as [GearKind, string][])
  .map(([value, label]) => ({ value, label }))
  .sort((a, b) => a.label.localeCompare(b.label));

const BELONGS = [
  { value: '', label: 'us' },
  { value: 'provider', label: 'the provider' },
  { value: 'building', label: 'the building' },
  { value: 'customer', label: 'a customer' },
];

/** Those of the settings, and the one it has, should that no longer be among them. */
function useOptions(uses: readonly Use[], has: string) {
  const all = uses.map(({ id, name }) => ({ value: id, label: name }));
  if (has !== '' && !uses.some((use) => use.id === has)) all.unshift({ value: has, label: `${has} (no longer in the settings)` });
  return [{ value: '', label: 'not said' }, ...all];
}

export interface ThingFormProps {
  places: Places;
  onClose: () => void;
  /** A new one goes here … */
  into?: Placed;
  /** … or one that is there is changed. A device nobody wrote about has no record yet. */
  thing?: { ref: Ref; name: string; record: Gear | undefined };
}

export function ThingForm({ into, thing: given, places, onClose }: ThingFormProps) {
  // As it was when the form was opened: see `useAsOpened`.
  const [thing] = useState(given);
  const door = useDoor();
  const settings = useSettings();
  const own = settings?.fields ?? [];
  const record = thing?.record;
  const isDevice = thing?.ref.startsWith('gear:dev:') === true;
  const before = {
    name: thing?.name ?? '',
    model: record?.model ?? '',
    ports: record?.ports ?? '',
    asset: record?.asset ?? '',
    serial: record?.serial ?? '',
    use: record?.use ?? '',
    belongs: record?.belongs === 'us' ? '' : (record?.belongs ?? ''),
    notes: record?.notes ?? '',
  };
  const spotBefore = record?.at && 'spot' in record.at ? record.at.spot : '';
  // In a rack or on a shelf it has a place no sentence can say.
  const hasSpot = !record?.at || 'spot' in record.at;
  const kindBefore: GearKind = record?.kind ?? (thing ? 'unknown' : 'unmanaged_switch');

  const [fields, setFields] = useState(before);
  const [kind, setKind] = useState<GearKind>(kindBefore);
  const [spot, setSpot] = useState(spotBefore);
  const [macs, setMacs] = useState((record?.macs ?? []).join('\n'));
  const [on, setOn] = useState('');
  // The settings can come later than the form: what stands in a field is taken
  // from the record until somebody types.
  const [ownTyped, setOwnTyped] = useState<Record<string, string>>({});
  const ownValues = { ...ownTexts(own, record?.fields), ...ownTyped };
  const [busy, setBusy] = useState(false);
  const nameWrong = isDevice ? null : nameProblem(fields.name);
  const [tried, setTried] = useState(false);
  const late = useLate([fields, kind, spot, macs, on, ownTyped], onClose);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (busy || nameWrong) return;
    const { name, ports, ...rest } = changed(before, { ...fields, ports: portsText(fields.ports) });
    const macsNow = linesOf(macs);
    const what = {
      ...rest,
      ...(ports === undefined ? {} : { ports }),
      ...(kind === kindBefore && thing ? {} : { kind }),
      ...(spot.trim() === spotBefore.trim() ? {} : { at: spot.trim() === '' ? null : { spot: spot.trim() } }),
      ...(sameList(macsNow, record?.macs ?? []) ? {} : { macs: macsNow.length > 0 ? macsNow : null }),
      ...ownChanges(own, record?.fields, ownValues),
    };
    const ops: Op[] = thing
      ? [
          {
            op: 'gear.save',
            ref: thing.ref,
            ...(record ? { rev: record.rev } : {}),
            ...(isDevice || name === undefined ? {} : { name }),
            ...what,
          } as Op,
        ]
      : [
          {
            op: 'gear.save',
            tmp: 'thing',
            name: fields.name.trim(),
            ...(into ? { place: into.row.ref } : {}),
            ...what,
          } as Op,
          ...(on.trim() === '' ? [] : [{ op: 'cable.connect', a: on.trim(), b: 'tmp:thing' } as Op]),
        ];
    const called = apart(isDevice ? (thing?.name ?? '') : fields.name.trim());
    const whenWritten = late();
    setBusy(true);
    const outcome = await door.apply(
      { ops },
      thing
        ? { title: `Write about ${called}`, done: `${called} is saved`, late: whenWritten }
        : { title: `Add ${called}`, done: `${called} is there${into ? `, in ${apart(into.row.name)}` : ''}`, late: whenWritten },
    );
    setBusy(false);
    if (outcome.is === 'done') onClose();
  };

  const input = (key: keyof typeof before, label: string, more: { hint?: string; placeholder?: string; mono?: boolean } = {}) => (
    <Field label={label} hint={more.hint}>
      <Input
        dir="auto"
        mono={more.mono}
        maxLength={200}
        placeholder={more.placeholder}
        value={fields[key]}
        onChange={(event) => setFields({ ...fields, [key]: event.target.value })}
      />
    </Field>
  );

  return (
    <Drawer
      open
      onClose={onClose}
      title={thing ? thing.name : 'Add a thing'}
      description={
        thing
          ? isDevice
            ? 'Its name, address and login are in the inventory.'
            : 'What is left empty is not known.'
          : `For what nobody can read: it will stand in ${into?.row.name ?? 'no place'}.`
      }
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="thing-form" loading={busy}>
            {thing ? 'Save' : 'Add'}
          </Button>
        </>
      }
    >
      <form id="thing-form" className={styles.form} noValidate onSubmit={(event) => void save(event)}>
        {!isDevice && (
          <Field label="Name" hint="As on its label." error={tried && nameWrong ? nameWrong : undefined}>
            <Input
              data-autofocus=""
              dir="auto"
              maxLength={200}
              value={fields.name}
              onChange={(event) => setFields({ ...fields, name: event.target.value })}
            />
          </Field>
        )}
        <Field label="Kind">
          <Select value={kind} options={KINDS} onChange={(event) => setKind(event.target.value as GearKind)} />
        </Field>
        {input('ports', 'Ports', { hint: '8, or 8p+2c: eight with power and two without.', mono: true })}
        {!thing && <HangsOn places={places} value={on} onChange={setOn} />}
        {hasSpot && (
          <Field label="Where exactly" hint="In words, for somebody who looks for it.">
            <Input dir="auto" maxLength={200} placeholder="Above the door" value={spot} onChange={(event) => setSpot(event.target.value)} />
          </Field>
        )}
        {input('model', 'Model')}
        {input('asset', 'Asset number', { mono: true })}
        {!isDevice && input('serial', 'Serial number', { mono: true })}
        {!isDevice && (
          <Field label="MAC addresses" hint="One a line: by them it is found behind a port.">
            <Textarea mono rows={2} value={macs} onChange={(event) => setMacs(event.target.value)} />
          </Field>
        )}
        <Field label="Belongs to">
          <Select
            value={fields.belongs}
            options={BELONGS}
            onChange={(event) => setFields({ ...fields, belongs: event.target.value as typeof fields.belongs })}
          />
        </Field>
        <Field label="What it is for">
          <Select
            value={fields.use}
            options={useOptions(settings?.uses ?? [], before.use)}
            onChange={(event) => setFields({ ...fields, use: event.target.value })}
          />
        </Field>
        <OwnFields fields={own} values={ownValues} onChange={setOwnTyped} />
        <Field label="Notes">
          <Textarea
            dir="auto"
            rows={3}
            maxLength={20_000}
            value={fields.notes}
            onChange={(event) => setFields({ ...fields, notes: event.target.value })}
          />
        </Field>
      </form>
    </Drawer>
  );
}

/** What it is plugged into, as somebody reads it off the wall: `SW-CORE Gi1/0/5`. */
function HangsOn({ places, value, onChange }: { places: Places; value: string; onChange: (text: string) => void }) {
  const { things } = useThings(places);
  const holders = useMemo<Holder[]>(
    () =>
      things
        .filter(isNetwork)
        .map(({ name, hint, deviceId }) => ({ name, hint, ...(deviceId === undefined ? {} : { deviceId }) })),
    [things],
  );
  const named = useMemo(() => holderIn(value, holders), [value, holders]);
  const interfaces = useRpc<Stored<'interfaces'> | null>(
    'collect.get',
    { id: named?.holder.deviceId, kind: 'interfaces' },
    { enabled: named?.holder.deviceId !== undefined },
  );
  const suggestions = named
    ? suggestPorts(named.rest, named.holder, interfaces.data?.rows as Interface[] | undefined)
    : suggestHolders(value, holders);
  return (
    <Field label="Hangs on" hint="The port it is plugged into, if somebody knows it.">
      <Suggest value={value} onChange={onChange} suggestions={suggestions} placeholder="SW-CORE Gi1/0/5" />
    </Field>
  );
}
