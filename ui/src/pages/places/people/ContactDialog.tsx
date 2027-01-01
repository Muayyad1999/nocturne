/** A person: their number, and the doors they stand at. */

import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { Contact, Op, Ref } from '@/api/types/places/door';
import type { HeldContact, PlacePage } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { useLate } from '../door/useLate';
import { changed } from '../shared/changes';
import { placePath } from '../shared/doors';
import { apart } from '../shared/text';
import { useAsOpened } from '../shared/useAsOpened';
import { usePlaces } from '../shared/usePlaces';
import { Name } from '../shared/Way';
import styles from './people.module.css';

export const ROLES: Record<HeldContact['role'], string> = {
  holder: 'has the key',
  deputy: 'stands in',
  call: 'to be called',
  owner: 'owner',
};

export function ContactDialog({ of, onClose }: { of: Ref; onClose: () => void }) {
  const page = useRpc<PlacePage>('places.get', { ref: of });
  const opened = useAsOpened(page);
  return (
    <Dialog open size="sm" onClose={onClose} title={page.data?.name ?? 'A person'}>
      {opened?.record ? (
        <ContactForm page={opened} contact={opened.record as Contact} onClose={onClose} />
      ) : page.isError ? (
        <ErrorState title="Not read" error={page.error} onRetry={() => void page.refetch()} />
      ) : (
        <Skeleton height={160} />
      )}
    </Dialog>
  );
}

function ContactForm({ page, contact, onClose }: { page: PlacePage; contact: Contact; onClose: () => void }) {
  const { places } = usePlaces();
  const door = useDoor();
  const [name, setName] = useState(contact.name);
  const [phone, setPhone] = useState(contact.phone ?? '');
  const [isPrivate, setPrivate] = useState(contact.private === true);
  const [busy, setBusy] = useState(false);
  const late = useLate([name, phone, isPrivate], onClose);
  const doors = page.doors ?? [];

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (name.trim() === '' || busy) return;
    setBusy(true);
    const outcome = await door.apply(
      {
        ops: [
          {
            op: 'contact.save',
            ref: contact.ref,
            rev: contact.rev,
            ...changed({ name: contact.name, phone: contact.phone ?? '' }, { name, phone }),
            ...(isPrivate === (contact.private === true) ? {} : { private: isPrivate ? true : null }),
          } as Op,
        ],
      },
      { title: `Change ${apart(contact.name)}`, done: `${apart(name.trim())} is saved`, late: late() },
    );
    setBusy(false);
    if (outcome.is === 'done') onClose();
  };
  const remove = async () => {
    const outcome = await door.apply(
      { ops: [{ op: 'contact.remove', ref: contact.ref, rev: contact.rev }] },
      { title: `Remove ${apart(contact.name)}`, forGood: true, late: late() },
    );
    if (outcome.is === 'done') onClose();
  };

  return (
    <form className={styles.form} onSubmit={(event) => void save(event)}>
      <Field label="Name">
        <Input dir="auto" maxLength={120} value={name} onChange={(event) => setName(event.target.value)} />
      </Field>
      <Field label="Telephone">
        <Input type="tel" maxLength={60} value={phone} onChange={(event) => setPhone(event.target.value)} />
      </Field>
      <Checkbox checked={isPrivate} onChange={(event) => setPrivate(event.target.checked)}>
        For a few only: never on a printout
      </Checkbox>
      <section aria-label="Where they stand">
        <h3 className={styles.title}>{doors.length === 0 ? 'At no door' : `At ${plural(doors.length, 'door')}`}</h3>
        <ul className={styles.doors}>
          {doors.map((one) => {
            const placed = places.byRef.get(one.ref);
            return (
              <li key={`${one.ref} ${one.role}`}>
                {placed ? (
                  <Link to={placePath(placed.row.id)} onClick={onClose}>
                    <Name>{one.name}</Name>
                  </Link>
                ) : (
                  <Name>{one.name}</Name>
                )}{' '}
                <span className={styles.role}>{ROLES[one.role]}</span>
              </li>
            );
          })}
        </ul>
      </section>
      <div className={styles.buttons}>
        <Button variant="ghost" onClick={() => void remove()}>
          Remove
        </Button>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" type="submit" loading={busy} disabled={name.trim() === ''}>
          Save
        </Button>
      </div>
    </form>
  );
}
