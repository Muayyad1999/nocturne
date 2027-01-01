/** The dialogs a place can ask for: where to, which other one, and why nobody may touch it. */

import { useState, type FormEvent } from 'react';
import { useRpc } from '@/api/hooks';
import type { Ref } from '@/api/types/places/door';
import type { PlacePage, Rows } from '@/api/types/places/tree';
import type { SecretName } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { RadioGroup } from '@/design/RadioGroup';
import { useDoor } from '../door/useDoor';
import { useLate } from '../door/useLate';
import { type Choice, choiceText, NewPlaces } from '../pick/choice';
import { PlacePicker } from '../pick/PlacePicker';
import { doorName } from '../shared/fold';
import { PLACE_KINDS } from '../shared/kinds';
import { isUnder, type Placed, wayTo } from '../shared/places';
import { apart, listed } from '../shared/text';
import { useAsOpened } from '../shared/useAsOpened';
import { useMine, usePlaces } from '../shared/usePlaces';
import { askPlace, usePlaceQuestion } from './usePlaceActions';
import styles from './PlaceQuestions.module.css';

const close = () => askPlace(null);

export function PlaceQuestions() {
  const { question } = usePlaceQuestion();
  if (!question) return null;
  switch (question.ask) {
    case 'move':
      return <MoveDialog places={question.places} />;
    case 'merge':
      return <MergeDialog placed={question.place} />;
    case 'keep_off':
      return <KeepOffDialog of={question.ref} name={question.name} />;
  }
}

function MoveDialog({ places: moved }: { places: readonly Placed[] }) {
  const { places } = usePlaces();
  const { mine } = useMine();
  const door = useDoor();
  const [to, setTo] = useState<Choice | null>(null);
  const [busy, setBusy] = useState(false);
  const late = useLate(to, close);
  const names = listed(moved.map((placed) => placed.row.name));
  const isAtTop = moved.every((placed) => placed.parent === undefined);
  const lab = moved[0]?.row.lab_id;

  const move = async (target: Choice | null) => {
    if (busy || target?.is === 'nowhere') return;
    setBusy(true);
    const fresh = new NewPlaces();
    const said = target ? fresh.said(target) : null;
    const outcome = await door.apply(
      { ops: [...fresh.ops, ...moved.map((placed) => ({ op: 'place.move' as const, ref: placed.row.ref, to: said }))] },
      { title: `Move ${names} ${target ? `into ${apart(choiceText(target, places, 'last'))}` : 'to the top'}`, late: late() },
    );
    setBusy(false);
    if (outcome.is === 'done') close();
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={close}
      title={`Move ${names}`}
      description="Everything in it goes along, and its old way still finds it."
      footer={
        <>
          {!isAtTop && (
            <Button className={styles.first} disabled={busy} onClick={() => void move(null)}>
              To the top
            </Button>
          )}
          <Button onClick={close}>Cancel</Button>
          <Button variant="primary" loading={busy} disabled={to === null} onClick={() => void move(to)}>
            Move
          </Button>
        </>
      }
    >
      <Field label="Into">
        <PlacePicker
          places={places}
          value={to}
          onChange={setTo}
          onEnter={() => {
            if (to) void move(to);
          }}
          nowhere={false}
          recent={mine?.recent}
          favourites={mine?.favourites}
          lab={lab}
          except={(placed) => moved.some((one) => isUnder(placed, one))}
        />
      </Field>
    </Dialog>
  );
}

/** Two rows for one closet become one; the other name goes on finding it. */
function MergeDialog({ placed }: { placed: Placed }) {
  const { places } = usePlaces();
  const door = useDoor();
  const [other, setOther] = useState<Choice | null>(null);
  const [stays, setStays] = useState<'this' | 'other'>('this');
  const [which, setWhich] = useState<Readonly<Record<string, 'this' | 'other'>>>({});
  const [busy, setBusy] = useState(false);
  const late = useLate([other, stays, which], close);
  const ref = other?.is === 'place' ? other.ref : null;
  const found = ref === null ? undefined : places.byRef.get(ref);
  const here = useRpc<Rows<SecretName>>('places.secret.names', { ref: placed.row.ref });
  const there = useRpc<Rows<SecretName>>('places.secret.names', { ref }, { enabled: ref !== null });

  const own = (names: Rows<SecretName> | undefined) => (names?.rows ?? []).filter((one) => !one.of).map((one) => one.name);
  // "Door code" and "door code" are one name, as they are for the engine.
  const theirs = new Set(own(there.data).map(doorName));
  const both = ref === null ? [] : own(here.data).filter((name) => theirs.has(doorName(name)));
  const isReady = found !== undefined && here.data !== undefined && there.data !== undefined && both.every((name) => which[name]);

  const merge = async () => {
    if (!found || !isReady || busy) return;
    const [keep, drop] = stays === 'this' ? [placed, found] : [found, placed];
    setBusy(true);
    const outcome = await door.apply(
      {
        ops: [
          {
            op: 'place.merge',
            keep: keep.row.ref,
            drop: drop.row.ref,
            ...(both.length > 0
              ? { secrets: Object.fromEntries(both.map((name) => [name, which[name] === stays ? 'keep' : 'drop'])) }
              : {}),
          },
        ],
      },
      {
        title: `Make ${apart(drop.row.name)} the same as ${apart(keep.row.name)}`,
        done: `${apart(drop.row.name)} is ${apart(keep.row.name)} now`,
        more: () => 'What was in both is in one, and both names find it.',
        forGood: both.length > 0,
        late: late(),
      },
    );
    setBusy(false);
    if (outcome.is === 'done') close();
  };

  return (
    <Dialog
      open
      size="md"
      onClose={close}
      title={`${placed.row.name} is the same as…`}
      description="For one place that stands here twice. What is in both comes together, and the name that goes still finds it."
      footer={
        <>
          <Button onClick={close}>Cancel</Button>
          <Button variant="primary" loading={busy} disabled={!isReady} onClick={() => void merge()}>
            Make them one
          </Button>
        </>
      }
    >
      <div className={styles.fields}>
        <Field label="The other one">
          <PlacePicker
            places={places}
            value={other}
            onChange={(choice) => {
              setOther(choice);
              // Which code goes for good was said of the other two.
              setWhich({});
            }}
            make={false}
            nowhere={false}
            except={(one) => one === placed}
            placeholder={`Another ${PLACE_KINDS[placed.row.kind].label}`}
          />
        </Field>
        {found && (
          <Field label="Which name stays">
            <RadioGroup
              value={stays}
              onChange={(value) => setStays(value as 'this' | 'other')}
              options={[
                { value: 'this', label: apart(wayTo(placed)) },
                { value: 'other', label: apart(wayTo(found)) },
              ]}
            />
          </Field>
        )}
        {found &&
          both.map((name) => (
            <Field key={name} label={`Both have “${apart(name)}”. Which one is right?`} hint="The other one is gone for good.">
              <RadioGroup
                value={which[name] ?? null}
                onChange={(value) => setWhich({ ...which, [name]: value as 'this' | 'other' })}
                options={[
                  { value: 'this', label: `That of ${apart(wayTo(placed))}` },
                  { value: 'other', label: `That of ${apart(wayTo(found))}` },
                ]}
              />
            </Field>
          ))}
      </div>
    </Dialog>
  );
}

const isPlace = (ref: Ref) => ref.startsWith('place:');

function KeepOffDialog({ of, name }: { of: Ref; name: string }) {
  const page = useRpc<PlacePage>('places.get', { ref: of });
  const door = useDoor();
  const [why, setWhy] = useState<string | null>(null);
  const [whose, setWhose] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const record = useAsOpened(page)?.record;
  const now = record && 'keep_off' in record ? record.keep_off : undefined;
  const shown = { why: why ?? now?.why ?? '', whose: whose ?? now?.whose ?? '' };

  const late = useLate(shown, close);

  const save = async (keepOff: { why: string; whose?: string | null } | null) => {
    if (busy) return;
    setBusy(true);
    const more = { ref: of, ...(record ? { rev: record.rev } : {}), keep_off: keepOff };
    const outcome = await door.apply(
      { ops: [isPlace(of) ? { op: 'place.save', ...more } : { op: 'gear.save', ...more }] },
      keepOff
        ? { title: `Do not touch ${apart(name)}`, done: `${apart(name)} is marked: do not touch`, late: late() }
        : { title: `${apart(name)} may be touched again`, late: late() },
    );
    setBusy(false);
    if (outcome.is === 'done') close();
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (shown.why.trim() === '') return;
    void save({ why: shown.why.trim(), whose: shown.whose.trim() === '' ? null : shown.whose.trim() });
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={close}
      title={`Do not touch ${name}`}
      description="Whoever wants to change it is asked for a reason first, and reads this one."
      footer={
        <>
          {now && (
            <Button className={styles.first} disabled={busy} onClick={() => void save(null)}>
              It may be touched again
            </Button>
          )}
          <Button onClick={close}>Cancel</Button>
          <Button
            variant="primary"
            type="submit"
            form="keep-off"
            loading={busy}
            disabled={(!record && page.isFetching) || shown.why.trim() === ''}
          >
            Save
          </Button>
        </>
      }
    >
      <form id="keep-off" className={styles.fields} onSubmit={submit}>
        <Field label="Why">
          <Input
            data-autofocus=""
            dir="auto"
            maxLength={200}
            placeholder="The lift alarm hangs on it"
            value={shown.why}
            onChange={(event) => setWhy(event.target.value)}
          />
        </Field>
        <Field label="Whose it is" hint="Whom to ask, if somebody is to be asked.">
          <Input dir="auto" maxLength={200} value={shown.whose} onChange={(event) => setWhose(event.target.value)} />
        </Field>
      </form>
    </Dialog>
  );
}
