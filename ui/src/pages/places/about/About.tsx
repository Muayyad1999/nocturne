/** The tab *About* of a place: what is written of it, and where each of it comes from. */

import { Eraser, PencilLine } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useSearchParams } from 'react-router';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { useRpc } from '@/api/hooks';
import type { Place, Ref } from '@/api/types/places/door';
import type { Forgotten, ForgetParams } from '@/api/types/places/history';
import type { Held, HeldContact, PlacePage } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { useVerbs } from '../keys/verbs';
import { ContactDialog } from '../people/ContactDialog';
import { askPlace } from '../place/usePlaceActions';
import type { PlaceTabProps } from '../place/tabs';
import { SecretsCard } from '../secrets/SecretsCard';
import { PLACE_KINDS } from '../shared/kinds';
import { ownShown } from '../shared/OwnFields';
import { apart, listed } from '../shared/text';
import { useSettings } from '../shared/useSettings';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import styles from './about.module.css';
import { EditPlace } from './PlaceForm';

const text = (value: string | undefined): ReactNode =>
  value === undefined ? undefined : (
    <span className={styles.text} dir="auto">
      {value}
    </span>
  );

const held = (value: Held | undefined): ReactNode =>
  value && (
    <>
      {text(value.text)}
      {value.of && (
        <span className={styles.of}>
          {' '}
          of <Name>{value.of.name}</Name>
        </span>
      )}
    </>
  );

/** Only what is known; a page of dashes says nothing. */
const known = (items: KeyValueItem[]) => items.filter((item) => item.value !== undefined && item.value !== '');

export function About({ placed }: PlaceTabProps) {
  const [params, setParams] = useSearchParams();
  const page = useRpc<PlacePage>('places.get', { ref: placed.row.ref }, { invalidateOn: ['places.changed'] });
  const settings = useSettings();
  const own = settings?.fields ?? [];
  const [person, setPerson] = useState<Ref | null>(null);
  const isEditing = params.get('edit') === 'yes';
  const setEditing = (edit: boolean) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (edit) next.set('edit', 'yes');
        else next.delete('edit');
        return next;
      },
      { replace: true },
    );
  useVerbs(placed.closed ? [] : [{ key: 'e', label: 'Write about it', run: () => setEditing(true) }], { rank: 1 });

  if (page.isError && !page.data) {
    return <ErrorState title="What is written of it could not be read" error={page.error} onRetry={() => void page.refetch()} />;
  }
  const place = page.data?.record as Place | undefined;
  if (!page.data || !place) return <Skeleton height={240} />;
  const { access, contacts = [], left_out: leftOut = [] } = page.data;
  const further = (place.aliases ?? []).filter((alias) => alias.until === undefined);
  const former = (place.aliases ?? []).filter((alias) => alias.until !== undefined);

  const people = (role: HeldContact['role']) => {
    const found = contacts.filter((one) => one.role === role);
    if (found.length === 0) return undefined;
    return found.map((one) => (
      <div key={one.ref}>
        <button type="button" className={styles.plain} onClick={() => setPerson(one.ref)}>
          <Name>{one.name}</Name>
        </button>
        {one.phone && (
          <>
            {' '}
            <a href={`tel:${one.phone.replace(/[^\d+]/g, '')}`}>{one.phone}</a>
          </>
        )}
        {one.of && (
          <span className={styles.of}>
            {' '}
            of <Name>{one.of.name}</Name>
          </span>
        )}
      </div>
    ));
  };

  const what = known([
    { label: 'Kind', value: PLACE_KINDS[place.kind].label },
    { label: 'Short', value: text(place.short) },
    { label: 'Number', value: text(place.number) },
    { label: 'Also called', value: further.length > 0 ? <Name>{listed(further.map((one) => one.name), 20)}</Name> : undefined },
    {
      label: 'Formerly',
      value:
        former.length > 0
          ? former.map((one) => (
              <div key={`${one.name} ${one.until}`}>
                <Name>{one.name}</Name>{' '}
                <span className={styles.of}>
                  until <When at={one.until ?? 0} how="day" />
                </span>
              </div>
            ))
          : undefined,
    },
    ...own.map((field) => ({ label: field.name, value: text(ownShown(field, place.fields?.[field.key]) || undefined) })),
  ]);
  const entry = known([
    { label: 'Address', value: text(place.address) },
    { label: 'Room', value: text(place.room) },
    {
      label: 'On the map',
      value: place.geo ? `${place.geo.lat}, ${place.geo.lon}` : undefined,
      mono: true,
    },
    { label: 'Key', value: held(access?.key) },
    { label: 'Card', value: held(access?.card) },
    { label: 'When', value: held(access?.hours) },
    { label: 'To be observed', value: held(access?.rules) },
    { label: 'Has the key', value: people('holder') },
    { label: 'Stands in', value: people('deputy') },
    { label: 'To be called', value: people('call') },
    { label: 'Owner', value: people('owner') },
    { label: 'Breaker', value: held(access?.breaker) },
    { label: 'Light switch', value: held(access?.light) },
  ]);

  const edit = placed.closed ? undefined : (
    <Button size="sm" icon={PencilLine} onClick={() => setEditing(true)}>
      Edit
    </Button>
  );
  return (
    <div className={styles.about}>
      <Panel title="What it is" actions={edit}>
        <KeyValue items={what} />
      </Panel>
      <Panel title="How one gets there" actions={edit}>
        {entry.length === 0 ? (
          <p className={styles.none}>Nobody wrote yet how one gets in, or whom to call.</p>
        ) : (
          <KeyValue items={entry} />
        )}
        {leftOut.some((one) => one.what === 'contacts') && (
          <p className={styles.none}>People and keys are not shown: you may not see them.</p>
        )}
      </Panel>
      <SecretsCard of={placed.row.ref} name={placed.row.name} locked={placed.closed} />
      <Panel
        title="Notes"
        actions={place.notes ? <ForgetButton of={placed.row.ref} what="notes" name={placed.row.name} /> : undefined}
      >
        {place.notes ? text(place.notes) : <p className={styles.none}>No notes.</p>}
      </Panel>
      <Panel
        title="Do not touch"
        actions={
          placed.closed ? undefined : (
            <Button
              size="sm"
              onClick={() => askPlace({ ask: 'keep_off', ref: placed.row.ref, name: placed.row.name })}
            >
              {place.keep_off ? 'Change' : 'Mark it'}
            </Button>
          )
        }
      >
        {place.keep_off ? (
          <p>
            {text(place.keep_off.why)}
            {place.keep_off.whose && (
              <span className={styles.of}>
                {' '}
                Ask <Name>{place.keep_off.whose}</Name>.
              </span>
            )}
          </p>
        ) : (
          <p className={styles.none}>It may be changed by whoever may change the record.</p>
        )}
      </Panel>
      {isEditing && !placed.closed && <EditPlace of={placed.row.ref} name={placed.row.name} own={own} onClose={() => setEditing(false)} />}
      {person && <ContactDialog of={person} onClose={() => setPerson(null)} />}
    </div>
  );
}

function goneFrom({ steps, lists = 0 }: Forgotten): string[] {
  const from = [...(steps > 0 ? [`${plural(steps, 'step')} of the history`] : []), ...(lists > 0 ? [`${plural(lists, 'pasted list')} that waited`] : [])];
  if (from.length === 0) return [];
  return [`It went out of ${from.join(' and ')}${lists > 0 ? `: paste ${lists === 1 ? 'that one' : 'those'} again without it` : ''}.`];
}

/** *Forget*: a text about a person goes out of the history too, which Undo cannot take back. */
export function ForgetButton({ of, what, name }: { of: Ref; what: ForgetParams['what']; name: string }) {
  const label = what === 'notes' ? 'the notes' : what === 'name' ? 'the name' : 'it';
  const forget = async () => {
    const yes = await confirm({
      title: `Forget ${label} of ${apart(name)}?`,
      description:
        'It goes out of the history too, and nobody can bring it back. For what should never have been written: a name, a number, something about a person.',
      confirmLabel: 'Forget',
      tone: 'danger',
    });
    if (!yes) return;
    try {
      const done = await rpc<Forgotten>('places.forget', { ref: of, what });
      toast.success(`Forgotten: ${label} of ${apart(name)}`, {
        description: [
          `“${done.instead}” stands there now.`,
          ...goneFrom(done),
          ...(done.kept_in?.length ? [`It still stands in ${listed(done.kept_in)}.`] : []),
        ].join(' '),
      });
    } catch (error) {
      toast.error('Not forgotten', { description: toRpcError(error).message });
    }
  };
  return (
    <Button size="sm" variant="ghost" icon={Eraser} onClick={() => void forget()}>
      Forget
    </Button>
  );
}
