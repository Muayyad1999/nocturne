// @vitest-environment happy-dom
/** What the device page says of a read that failed, and of rows that are not all there are. */

import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CollectFailure } from '@/api/types/core';
import { oneReason, ReadTrouble } from './ReadTrouble';

vi.mock('./Absent', () => ({
  Absent: ({ absence }: { absence: { message: string } }) => <span>Has none: {absence.message}</span>,
}));

let root: Root;
let host: HTMLElement;

const NOW = Date.now();
const failure = (over: Partial<CollectFailure> = {}): CollectFailure => ({
  device_id: 'a',
  kind: 'mac_table',
  source: 'snmp',
  at: NOW - 60_000,
  since: NOW - 60_000,
  attempts: 1,
  message: 'the agent did not answer within 2 s',
  last_good_at: null,
  ...over,
});

function shown(node: ReactNode): string {
  act(() => root.render(node));
  return host.textContent ?? '';
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('is not there when nothing is wrong', () => {
  expect(shown(<ReadTrouble failure={undefined} />)).toBe('');
  expect(shown(<ReadTrouble failure={undefined} missing={[]} />)).toBe('');
});

it('says what failed, over what, why, and that there is nothing older', () => {
  const text = shown(<ReadTrouble failure={failure()} />);
  expect(text).toContain('MAC table could not be read');
  expect(text).toContain('over SNMP: the agent did not answer within 2 s');
  expect(text).toContain('It has never been read.');
  expect(text, 'one attempt is not a series').not.toContain('Tried');
});

it('says how often it was tried and how old what is shown is', () => {
  const text = shown(
    <ReadTrouble
      failure={failure({
        attempts: 4,
        since: NOW - 3.5 * 3_600_000,
        last_good_at: NOW - 5.5 * 3_600_000,
      })}
    />,
  );
  expect(text).toContain('Tried 4 times, first 3h ago.');
  expect(text).toContain('What is here was read 5h ago.');
  expect(text).not.toContain('never');
});

it('gives one reason for ten kinds only when it is one', () => {
  const silent = [failure(), failure({ kind: 'arp' })];
  expect(oneReason(silent)?.message).toBe('the agent did not answer within 2 s');
  expect(oneReason([...silent, failure({ kind: 'vlans', message: 'refused' })])).toBeUndefined();
  expect(oneReason([])).toBeUndefined();
});

it('lists what the rows are without, in the words of the read', () => {
  const sentence = 'the addresses of VLAN 7: the agent stopped answering';
  const text = shown(<ReadTrouble failure={undefined} missing={[sentence]} />);
  expect(text).toContain('Not everything is here.');
  expect(text).toContain(sentence);
});

it('says which columns are older than the rest, and where they are from', () => {
  const read = { source: 'cli', at: NOW - 2.5 * 3_600_000 };
  const text = shown(
    <ReadTrouble
      failure={undefined}
      kept={[
        { field: 'ipv6', rows: ['ether1'], ...read },
        { field: 'parent', rows: ['vlan10', 'vlan20'], ...read },
        { field: 'os_version', source: 'lab', at: NOW - 60_000 },
      ]}
    />,
  );
  expect(text).toContain(
    'Kept from an earlier read over the command line, 2h ago, because this one does not say it: ' +
      'IPv6 addresses (1 interface), parent interfaces (2 interfaces).',
  );
  expect(text).toContain('over the command line of the lab');
  expect(text).toContain('version.');
  expect(shown(<ReadTrouble failure={undefined} kept={[]} />)).toBe('');
});

it('says why what is here grows old: the device has had none to give since', () => {
  const absence = {
    device_id: 'a',
    kind: 'mac_table',
    source: 'snmp',
    at: NOW - 60_000,
    message: 'no such table',
    over_cli: true,
  } as const;
  expect(shown(<ReadTrouble failure={undefined} absence={absence} />)).toBe(
    'Has none: no such table',
  );
  // One trouble at a time, and the one that is newer and worse.
  const both = shown(<ReadTrouble failure={failure()} absence={absence} />);
  expect(both).toContain('could not be read');
  expect(both).not.toContain('Has none');
});
