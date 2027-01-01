/**
 * A person, by name. One who is not written yet is made in the same step as
 * the door they stand at; two of one name are told apart by their number.
 */

import { useMemo } from 'react';
import type { Op, Ref, Said } from '@/api/types/places/door';
import type { ContactRow } from '@/api/types/places/tree';
import { Suggest } from '../shared/Suggest';
import { doorName } from '../shared/fold';
import { useAllRows } from '../shared/usePlaces';
import { plural } from '@/lib/format';

const NONE: readonly ContactRow[] = [];

/** Everybody who is written down; a form waits for them, or it would make each anew. */
export function useContacts() {
  const query = useAllRows<ContactRow>('places.contacts', [{}]);
  return {
    rows: query.data ?? NONE,
    isReady: query.data !== undefined,
    /** Why there is nobody to choose from; null while the old list still serves. */
    error: query.data === undefined ? query.error : null,
    refetch: () => void query.refetch(),
  };
}

/** As it stands in the field: the number stands behind the name of a namesake. */
export function personText(contact: ContactRow, contacts: readonly ContactRow[]): string {
  const isOne = contacts.every((other) => other === contact || doorName(other.name) !== doorName(contact.name));
  return isOne || !contact.phone ? contact.name : `${contact.name} (${contact.phone})`;
}

const digitsOf = (phone: string | undefined) => phone?.replace(/\D/g, '') ?? '';

/** The people a form names, and the operations that make the new ones. */
export class NewPeople {
  readonly #made = new Map<string, string>();
  readonly #contacts: readonly ContactRow[];
  readonly ops: Op[] = [];

  constructor(contacts: readonly ContactRow[]) {
    this.#contacts = contacts;
  }

  said(typed: string): Said | null {
    const text = typed.trim();
    if (text === '') return null;
    const known = this.#contacts.find(
      (contact) => doorName(personText(contact, this.#contacts)) === doorName(text),
    );
    if (known) return known.ref;
    // "Sara, 0151 2345" is how one writes it on a door.
    const parts = /^(.*?)[,;]?\s+\(?(\+?\d[\d\s()/-]{4,}?)\)?$/.exec(text);
    const name = parts?.[1]?.trim() || text;
    const phone = parts?.[2]?.trim();
    const namesakes = this.#contacts.filter((contact) => doorName(contact.name) === doorName(name));
    if (phone === undefined) {
      // Which of them is meant is asked when it is saved: a third one is not.
      if (namesakes.length > 1) return text;
    } else {
      const same = namesakes.find((contact) => digitsOf(contact.phone) === digitsOf(phone));
      if (same) return same.ref;
    }
    const key = doorName(text);
    let tmp = this.#made.get(key);
    if (!tmp) {
      tmp = `person${this.#made.size + 1}`;
      this.#made.set(key, tmp);
      this.ops.push({ op: 'contact.save', tmp, name, ...(phone === undefined ? {} : { phone }) });
    }
    return `tmp:${tmp}`;
  }
}

export function nameOf(ref: Ref | undefined, contacts: readonly ContactRow[]): string {
  const contact = contacts.find((one) => one.ref === ref);
  return contact ? personText(contact, contacts) : '';
}

export interface PersonFieldProps {
  value: string;
  onChange: (text: string) => void;
  contacts: readonly ContactRow[];
  placeholder?: string;
  'aria-label'?: string;
}

export function PersonField({ value, onChange, contacts, placeholder = 'Name, or name and number', ...rest }: PersonFieldProps) {
  const suggestions = useMemo(() => {
    const key = doorName(value);
    return contacts
      .filter((contact) => key === '' || doorName(`${contact.name} ${contact.phone ?? ''}`).includes(key))
      .slice(0, 8)
      .map((contact) => ({
        text: personText(contact, contacts),
        hint: [contact.phone, plural(contact.doors, 'door')].filter(Boolean).join(', '),
      }));
  }, [value, contacts]);
  return <Suggest {...rest} value={value} onChange={onChange} suggestions={suggestions} placeholder={placeholder} />;
}
