// @vitest-environment happy-dom
/**
 * The channel drawer of a channel saved before a rule existed: nothing is
 * sent to it, and the drawer says so, and why, where the box that answers it
 * is — before anybody has tried it and lost an alert. The engine cannot be
 * made to hold such a channel through its methods (a save refuses one), so
 * this is the only place the words are seen on a screen; they are the
 * engine's own, as `notify.channels.list` gives them.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { ChannelRow } from '@/api/types/monitor';
import { useVaultGate } from '@/app/VaultGate/gate';
import { ChannelDrawer } from './ChannelDrawer';
import { waitsForVault } from './vocab';

// Nothing here is sent: the drawer is only looked at.
vi.mock('@/api/client', () => ({
  rpc: vi.fn(() => new Promise(() => {})),
  subscribe: () => () => {},
}));

/** What `notify.channels.list` answers for an `http://` webhook nobody marked. */
const URL_IN_CLEAR =
  'the webhook URL is http://, so the URL — for most receivers the secret that lets anyone post to them — and every alert would cross the network as text anybody on the way can read: use https://, or mark the receiver as being on your own network';

function row(patch: Partial<ChannelRow> = {}): ChannelRow {
  return {
    id: 'old',
    name: 'old LAN hook',
    kind: 'webhook',
    enabled: true,
    min_severity: 'info',
    email: null,
    own_network: false,
    has_secret: true,
    last_sent_at: null,
    last_error: null,
    created_at: 0,
    updated_at: 0,
    refused: null,
    locked: false,
    held: 0,
    ...patch,
  };
}

let root: Root | null = null;
let host: HTMLElement | null = null;

function show(channel: ChannelRow): void {
  act(() =>
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <ChannelDrawer channel={channel} onClose={() => {}} />
      </QueryClientProvider>,
    ),
  );
}

const statuses = () => [...document.querySelectorAll('[role="status"]')].map((node) => node.textContent ?? '');

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
});

describe('a channel nothing is sent to', () => {
  it('says so, and what to change, before anything is tried', () => {
    show(row({ refused: URL_IN_CLEAR }));
    expect(statuses()).toContain(`Nothing is sent to this channel as it is saved: ${URL_IN_CLEAR}.`);
    const box = [...document.querySelectorAll('label')].find((label) =>
      label.textContent?.includes('The receiver is on my own network'),
    );
    expect(box, 'the box that answers it is in the same drawer').toBeDefined();
  });

  it('says nothing of the kind about a channel that is sent to', () => {
    show(row());
    expect(statuses().some((text) => text.startsWith('Nothing is sent'))).toBe(false);
  });

  it('says what waits when only the locked vault is in the way, and asks for the password from there', () => {
    useVaultGate.setState({ carriedOn: 1 });
    show(row({ locked: true, held: 2 }));
    expect(statuses().some((text) => text.startsWith(waitsForVault({ held: 2 })))).toBe(true);
    const unlock = [...document.querySelectorAll('button')].find((button) => button.textContent === 'Unlock the vault…');
    act(() => unlock?.click());
    expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
  });

  it('names what has to be changed, and not the vault, when unlocking would not help', () => {
    show(row({ refused: URL_IN_CLEAR, locked: true }));
    expect(statuses()).toEqual([`Nothing is sent to this channel as it is saved: ${URL_IN_CLEAR}.`]);
  });
});
