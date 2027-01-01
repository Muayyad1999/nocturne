/** Everything one can write about a place, in one form, saved as one step. */

import { useState, type FormEvent, type ReactNode } from 'react';
import { useRpc } from '@/api/hooks';
import type { Op, Place, PlaceKind, Ref } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { IconButton } from '@/design/Button';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Textarea } from '@/design/Textarea';
import { Plus, X } from 'lucide-react';
import { useDoor } from '../door/useDoor';
import { useLate } from '../door/useLate';
import { NewPeople, nameOf, PersonField, useContacts } from '../people/PersonField';
import type { ContactRow, PlacePage } from '@/api/types/places/tree';
import { changed, linesOf, sameList } from '../shared/changes';
import { dayField, endOfDay } from '../shared/days';
import { nameProblem } from '../shared/fold';
import { PLACE_KIND_ORDER, PLACE_KINDS } from '../shared/kinds';
import { OwnFields, ownChanges, ownTexts } from '../shared/OwnFields';
import { apart } from '../shared/text';
import { useAsOpened } from '../shared/useAsOpened';
import type { OwnField } from '../shared/useSettings';
import styles from './about.module.css';

const KINDS = PLACE_KIND_ORDER.map((kind) => ({ value: kind, label: PLACE_KINDS[kind].label }));

interface Notice {
  text: string;
  until: string;
}

export interface PlaceFormProps {
  place: Place;
  contacts: readonly ContactRow[];
  own: readonly OwnField[];
  onClose: () => void;
}

/** `48.137, 11.575`; empty is not known; anything else is said to be wrong. */
export function readGeo(typed: string): { lat: number; lon: number } | null | undefined {
  if (typed.trim() === '') return null;
  const match = /^\s*(-?\d{1,2}(?:\.\d+)?)\s*[,; ]\s*(-?\d{1,3}(?:\.\d+)?)\s*$/.exec(typed);
  if (!match) return undefined;
  const [lat, lon] = [Number(match[1]), Number(match[2])];
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? { lat, lon } : undefined;
}

/** Further names, without those it once had: these are kept whatever is sent. */
const furtherNames = (place: Place) =>
  (place.aliases ?? []).filter((alias) => alias.until === undefined).map((alias) => alias.name);

/** What stands in the form when it is opened: what is sent is what differs from this. */
function asWritten(place: Place, contacts: readonly ContactRow[]) {
  const access = place.access ?? {};
  const plain = {
    name: place.name,
    short: place.short ?? '',
    number: place.number ?? '',
    address: place.address ?? '',
    room: place.room ?? '',
    notes: place.notes ?? '',
  };
  const entry = {
    key: access.key ?? '',
    card: access.card ?? '',
    hours: access.hours ?? '',
    rules: access.rules ?? '',
    breaker: access.breaker ?? '',
    light: access.light ?? '',
  };
  const people = {
    holder: nameOf(access.holder, contacts),
    deputy: nameOf(access.deputy, contacts),
    owner: nameOf(place.owner, contacts),
  };
  /** Whom to call, by the text they stand in the form with. */
  const called = new Map<string, Ref>();
  /** Those who cannot be named here: they stay in the list whatever is changed. */
  const unnamed: Ref[] = [];
  for (const ref of access.call ?? []) {
    const name = nameOf(ref, contacts);
    if (name === '' || called.has(name)) unnamed.push(ref);
    else called.set(name, ref);
  }
  const geo = place.geo ? `${place.geo.lat}, ${place.geo.lon}` : '';
  const notices = (place.notices ?? []).map((one): Notice => ({ text: one.text, until: dayField(one.until) }));
  return { plain, entry, people, called, unnamed, geo, notices };
}

export function PlaceForm({ place, contacts, own, onClose }: PlaceFormProps) {
  const door = useDoor();
  const [before] = useState(() => asWritten(place, contacts));
  const { plain, entry, people, geo: geoBefore, notices: noticesBefore } = before;
  const callBefore = [...before.called.keys()];

  const [fields, setFields] = useState(plain);
  const [way, setWay] = useState(entry);
  const [who, setWho] = useState(people);
  const [kind, setKind] = useState<PlaceKind>(place.kind);
  const [aliases, setAliases] = useState(furtherNames(place).join('\n'));
  const [call, setCall] = useState<string[]>(callBefore.length > 0 ? callBefore : ['']);
  const [geo, setGeo] = useState(geoBefore);
  const [notices, setNotices] = useState<Notice[]>(noticesBefore);
  // The fields of one's own can come later than the form: what stands in them
  // is taken from the record until somebody types.
  const [ownTyped, setOwnTyped] = useState<Record<string, string>>({});
  const ownValues = { ...ownTexts(own, place.fields), ...ownTyped };
  const [busy, setBusy] = useState(false);

  const late = useLate([fields, way, who, kind, aliases, call, geo, notices, ownTyped], onClose);

  const nameWrong = nameProblem(fields.name);
  const where = readGeo(geo);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || nameWrong || where === undefined) return;
    const fresh = new NewPeople(contacts);
    const accessNow: Record<string, string | string[] | null> = { ...changed(entry, way) };
    for (const role of ['holder', 'deputy'] as const) {
      if (who[role].trim() !== people[role]) accessNow[role] = fresh.said(who[role]);
    }
    const callNow = call.map((one) => one.trim()).filter((one) => one !== '');
    if (!sameList(callNow, callBefore)) {
      // Whoever stood there stays who they are, also where a namesake was
      // written down while this was open.
      accessNow.call = [...callNow.flatMap((one) => before.called.get(one) ?? fresh.said(one) ?? []), ...before.unnamed];
    }
    const aliasesNow = linesOf(aliases);
    const noticesNow = notices.filter((one) => one.text.trim() !== '');
    const op: Op = {
      op: 'place.save',
      ref: place.ref,
      rev: place.rev,
      ...changed(plain, fields),
      ...(kind === place.kind ? {} : { kind }),
      ...(who.owner.trim() === people.owner ? {} : { owner: fresh.said(who.owner) as Ref | null }),
      ...(sameList(aliasesNow, furtherNames(place)) ? {} : { aliases: aliasesNow }),
      ...(geo.trim() === geoBefore ? {} : { geo: where }),
      ...(JSON.stringify(noticesNow) === JSON.stringify(noticesBefore)
        ? {}
        : {
            notices: noticesNow.map((one) => {
              const until = endOfDay(one.until);
              return { text: one.text.trim(), ...(until === undefined ? {} : { until }) };
            }),
          }),
      ...(Object.keys(accessNow).length > 0 ? { access: accessNow } : {}),
      ...ownChanges(own, place.fields, ownValues),
    } as Op;
    const whenWritten = late();
    setBusy(true);
    const outcome = await door.apply(
      { ops: [...fresh.ops, op] },
      { title: `Write about ${apart(fields.name)}`, done: `${apart(fields.name)} is saved`, late: whenWritten },
    );
    setBusy(false);
    if (outcome.is === 'done') onClose();
  };

  const input = (key: keyof typeof plain, label: string, hint?: string, placeholder?: string): ReactNode => (
    <Field label={label} hint={hint} error={key === 'name' && nameWrong ? nameWrong : undefined}>
      <Input
        dir="auto"
        maxLength={200}
        placeholder={placeholder}
        value={fields[key]}
        onChange={(event) => setFields({ ...fields, [key]: event.target.value })}
      />
    </Field>
  );
  const entryInput = (key: keyof typeof entry, label: string, placeholder?: string): ReactNode => (
    <Field label={label}>
      <Input
        dir="auto"
        maxLength={200}
        placeholder={placeholder}
        value={way[key]}
        onChange={(event) => setWay({ ...way, [key]: event.target.value })}
      />
    </Field>
  );
  const person = (key: keyof typeof people, label: string): ReactNode => (
    <Field label={label}>
      <PersonField contacts={contacts} value={who[key]} onChange={(text) => setWho({ ...who, [key]: text })} />
    </Field>
  );

  return (
    <Drawer
      open
      size="lg"
      onClose={onClose}
      title={place.name}
      description="What is left empty is not known. Codes and passwords have a card of their own, outside this form."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            type="submit"
            form="place-form"
            loading={busy}
            disabled={nameWrong !== null || where === undefined}
          >
            Save
          </Button>
        </>
      }
    >
      <form id="place-form" className={styles.form} onSubmit={(event) => void save(event)}>
        <fieldset className={styles.group}>
          <legend>What it is</legend>
          <div className={styles.pair}>
            {input('name', 'Name')}
            <Field label="Kind">
              <Select value={kind} options={KINDS} onChange={(event) => setKind(event.target.value as PlaceKind)} />
            </Field>
          </div>
          <div className={styles.pair}>
            {input('short', 'Short', 'For labels: B, B2, 2A.')}
            {input('number', 'Number', 'As on its door.', '2.14')}
          </div>
          <Field label="Also called" hint="One name a line. Each of them finds it; a name it once had does so by itself.">
            <Textarea dir="auto" rows={2} value={aliases} onChange={(event) => setAliases(event.target.value)} />
          </Field>
        </fieldset>

        <fieldset className={styles.group}>
          <legend>How one gets there</legend>
          <div className={styles.pair}>
            {input('address', 'Address')}
            {input('room', 'Room', undefined, 'Cellar, behind the boiler')}
          </div>
          <Field
            label="On the map"
            hint="Latitude and longitude, as a map gives them: 48.137, 11.575"
            error={where === undefined ? 'Two numbers, as in 48.137, 11.575' : undefined}
          >
            <Input mono value={geo} onChange={(event) => setGeo(event.target.value)} />
          </Field>
          <div className={styles.pair}>
            {entryInput('key', 'Key', 'K 114, at the porter')}
            {entryInput('card', 'Card')}
          </div>
          <div className={styles.pair}>
            {entryInput('hours', 'When', 'Mon to Fri, 7 to 16')}
            {entryInput('rules', 'To be observed', 'Ring the ward first')}
          </div>
          <div className={styles.pair}>
            {person('holder', 'Who has the key')}
            {person('deputy', 'Who stands in')}
          </div>
          <Field label="Whom to call" hint="In this order.">
            <div className={styles.list}>
              {call.map((one, at) => (
                <div key={at} className={styles.line}>
                  <PersonField
                    aria-label={`Whom to call, ${at + 1}`}
                    contacts={contacts}
                    value={one}
                    onChange={(text) => setCall(call.map((each, n) => (n === at ? text : each)))}
                  />
                  <IconButton
                    size="sm"
                    icon={X}
                    aria-label={`Take number ${at + 1} out`}
                    onClick={() => setCall(call.filter((_, n) => n !== at))}
                  />
                </div>
              ))}
              <Button size="sm" variant="ghost" icon={Plus} onClick={() => setCall([...call, ''])}>
                One more
              </Button>
            </div>
          </Field>
          <div className={styles.pair}>
            {entryInput('breaker', 'Breaker', 'Panel UV 2, F14')}
            {entryInput('light', 'Light switch')}
          </div>
        </fieldset>

        <fieldset className={styles.group}>
          <legend>Notices</legend>
          <p className={styles.hint}>They stand on top of its page, until their last day.</p>
          <div className={styles.list}>
            {notices.map((one, at) => {
              const set = (change: Partial<Notice>) =>
                setNotices(notices.map((each, n) => (n === at ? { ...each, ...change } : each)));
              return (
                <div key={at} className={styles.line}>
                  <Input
                    dir="auto"
                    aria-label={`Notice ${at + 1}`}
                    placeholder="Painters on the stairs"
                    maxLength={500}
                    value={one.text}
                    onChange={(event) => set({ text: event.target.value })}
                  />
                  <Input
                    type="date"
                    className={styles.until}
                    aria-label={`Last day of notice ${at + 1}`}
                    value={one.until}
                    onChange={(event) => set({ until: event.target.value })}
                  />
                  <IconButton
                    size="sm"
                    icon={X}
                    aria-label={`Take notice ${at + 1} away`}
                    onClick={() => setNotices(notices.filter((_, n) => n !== at))}
                  />
                </div>
              );
            })}
            <Button size="sm" variant="ghost" icon={Plus} onClick={() => setNotices([...notices, { text: '', until: '' }])}>
              A notice
            </Button>
          </div>
        </fieldset>

        <fieldset className={styles.group}>
          <legend>Besides</legend>
          {person('owner', 'Owner')}
          <OwnFields fields={own} values={ownValues} onChange={setOwnTyped} />
          <Field label="Notes">
            <Textarea
              dir="auto"
              rows={4}
              maxLength={20_000}
              value={fields.notes}
              onChange={(event) => setFields({ ...fields, notes: event.target.value })}
            />
          </Field>
        </fieldset>
      </form>
    </Drawer>
  );
}

export interface EditPlaceProps {
  of: Ref;
  name: string;
  own: readonly OwnField[];
  onClose: () => void;
}

/** With what it needs: names of people are in the list of people only. */
export function EditPlace({ of, name, own, onClose }: EditPlaceProps) {
  const page = useRpc<PlacePage>('places.get', { ref: of });
  const contacts = useContacts();
  const place = useAsOpened(page)?.record as Place | undefined;
  if (place && contacts.isReady) return <PlaceForm place={place} contacts={contacts.rows} own={own} onClose={onClose} />;
  const error = contacts.error ?? (page.data ? null : page.error);
  return (
    <Drawer open size="lg" onClose={onClose} title={name}>
      {error ? (
        <ErrorState
          title={contacts.error ? 'The list of people could not be read' : 'What is written of it could not be read'}
          error={error}
          onRetry={() => {
            if (contacts.error) contacts.refetch();
            if (page.error) void page.refetch();
          }}
        />
      ) : (
        <Skeleton height={320} />
      )}
    </Drawer>
  );
}
