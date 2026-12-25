// @vitest-environment happy-dom
/**
 * The ways into discovery exist only in a build that has it. A build without
 * the feature crate answers no `discovery.*` method; the Devices toolbar's
 * entry and the first-run door are then not there at all, and the screen
 * itself says the feature is not in this build. While `app.methods` is still
 * on its way, nothing is offered on a guess.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FirstRun } from '@/pages/overview/FirstRun';
import { DiscoverButton } from './DiscoverButton';
import DiscoveryPage from './index';

const engine: { methods: string[] | undefined } = { methods: undefined };

vi.mock('@/api/hooks', () => ({
  useHasMethod: (method: string) => (engine.methods === undefined ? undefined : engine.methods.includes(method)),
  useRpc: () => ({ data: undefined, isPending: true, error: null, refetch: () => Promise.resolve() }),
  useRpcMutation: () => ({ mutate: () => undefined, reset: () => undefined, isPending: false, error: null }),
  useEvent: () => undefined,
}));

let root: Root | null = null;
let host: HTMLElement | null = null;

function render(node: React.ReactNode): string {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root?.render(<MemoryRouter>{node}</MemoryRouter>);
  });
  return host.textContent ?? '';
}

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

const WITH = ['devices.list', 'discovery.scan', 'discovery.scan_get'];
const WITHOUT = ['devices.list', 'labs.create'];

describe('the Devices toolbar entry', () => {
  it('is there in a build with discovery', () => {
    engine.methods = WITH;
    expect(render(<DiscoverButton />)).toBe('Discover');
  });

  it('is not there in a build without it, nor while the methods are on their way', () => {
    engine.methods = WITHOUT;
    expect(render(<DiscoverButton />)).toBe('');
    act(() => root?.unmount());
    host?.remove();
    engine.methods = undefined;
    expect(render(<DiscoverButton />)).toBe('');
  });
});

describe('the first-run door', () => {
  it('is the third door in a build with discovery', () => {
    engine.methods = WITH;
    const text = render(<FirstRun canSimulate onExploreDemo={() => undefined} starting={false} />);
    expect(text).toContain('Discover my network');
    expect(host?.querySelector('a[href="/discovery"]')?.textContent).toBe('Go to Discovery');
  });

  it('is left out of a build without it', () => {
    engine.methods = WITHOUT;
    const text = render(<FirstRun canSimulate onExploreDemo={() => undefined} starting={false} />);
    expect(text).toContain('Add a device');
    expect(text).not.toContain('Discover my network');
  });
});

describe('the screen in a build without discovery', () => {
  it('says the feature is not in this build, and offers nothing that would fail', () => {
    engine.methods = WITHOUT;
    const text = render(<DiscoveryPage />);
    expect(text).toContain('Discovery is not in this build');
    expect(host?.querySelector('button')).toBeNull();
  });
});
