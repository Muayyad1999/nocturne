// @vitest-environment happy-dom
/** What "where is this plugged in?" claims, and what it does not. */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import type { Located, Location } from '@/api/types/topology';
import { HostPanel } from './HostPanel';

let root: Root;
let host: HTMLElement;

const at = (device: string, over: Partial<Location> = {}): Location => ({
  device_id: device,
  device,
  interface: 'Port 7',
  kind: 'access',
  seen_at: Date.now() - 60_000,
  macs_on_port: 1,
  entry_kind: 'dynamic',
  why: 'an edge port',
  ...over,
});

function shown(answer: Pick<Located, 'locations' | 'best' | 'how'>): string {
  act(() =>
    root.render(
      <HostPanel
        query="3c:ef:8c:10:20:07"
        located={{ network: null, also_in: [], ...answer }}
        pending={false}
        error={null}
        nodes={[]}
        onSelectDevice={() => undefined}
        onLook={() => undefined}
      />,
    ),
  );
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

it('says with how many others a camera is on a port', () => {
  const crowd = at('SW-GATE', { kind: 'trunk', macs_on_port: 12, together_with: 11 });
  const text = shown({ locations: [crowd], best: 0, how: [] });
  expect(text).toContain('On this port together with 11 other addresses: something');
  expect(shown({ locations: [at('SW-GATE')], best: 0, how: [] })).not.toContain('together');
});

it('never calls a port it can be on the path to another', () => {
  const edge = shown({ locations: [at('SW-A'), at('SW-B')], best: 0, how: [] });
  expect(edge).toContain('1 other port it was learnt on');
  expect(edge).not.toContain('the path frames take');

  const up = at('SW-CORE', { kind: 'uplink', macs_on_port: 90 });
  const path = shown({ locations: [at('SW-A'), up], best: 0, how: [] });
  expect(path).toContain('1 other sighting — the path frames take');
  expect(path).not.toContain('it was learnt on with nothing');
});
