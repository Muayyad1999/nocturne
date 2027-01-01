import { describe, expect, it } from 'vitest';
import type { ContactRow } from '@/api/types/places/tree';
import { NewPeople, personText } from './PersonField';

const person = (ref: string, name: string, phone?: string): ContactRow =>
  ({ ref, name, doors: 0, ...(phone === undefined ? {} : { phone }) }) as ContactRow;
const sara = person('contact:1', 'Sara Lindt', '0151 555 0100');

describe('a person typed by name', () => {
  it('is the one who is written down, also with the number behind the name', () => {
    const people = new NewPeople([sara]);
    for (const typed of ['Sara Lindt', ' sara lindt ', 'Sara Lindt, 0151 5550100', 'Sara Lindt (0151 555 0100)']) {
      expect(people.said(typed)).toBe('contact:1');
    }
    expect(people.ops).toEqual([]);
  });

  it('who is not there yet is made once, with the number', () => {
    const people = new NewPeople([sara]);
    expect(people.said('Porter, 4711 00')).toBe('tmp:person1');
    expect(people.said('porter, 4711 00')).toBe('tmp:person1');
    // Another number is another person of that name.
    expect(people.said('Sara Lindt, 0170 999 0000')).toBe('tmp:person2');
    expect(people.ops).toEqual([
      { op: 'contact.save', tmp: 'person1', name: 'Porter', phone: '4711 00' },
      { op: 'contact.save', tmp: 'person2', name: 'Sara Lindt', phone: '0170 999 0000' },
    ]);
  });

  it('of whom there are two is asked about, never made a third time', () => {
    const other = person('contact:2', 'Sara Lindt', '0170 999 0000');
    const people = new NewPeople([sara, other]);
    expect(people.said(personText(other, [sara, other]))).toBe('contact:2');
    expect(people.said('Sara Lindt')).toBe('Sara Lindt');
    expect(people.ops).toEqual([]);
  });
});
