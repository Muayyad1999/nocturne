// @vitest-environment happy-dom
/**
 * The search inside one configuration, and the way a hit of the search across
 * all devices arrives in it. CodeMirror needs a browser to lay lines out in,
 * so what it is told — which matches, which of them, which line — is looked
 * at here, and `tests/config-versions.spec.ts` looks at the lines.
 */
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { ConfigVersion } from '@/api/types/config';
import type { ConfigViewProps } from './ConfigView';
import { MAX_MATCHES } from './find';
import { NOWHERE, type HistoryPlace } from './place';
import { WholeText } from './WholeText';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const TEXT = [
  'hostname SW1', // 1
  'interface Vlan10', // 2
  ' ip address 10.0.10.2 255.255.255.0', // 3
  'interface Vlan20', // 4
  ' ip address 10.0.20.2 255.255.255.0', // 5
  'interface Vlan30', // 6
  '',
].join('\n');

const answer = vi.hoisted(() => ({
  current: {} as { data?: unknown; isError?: boolean; error?: Error },
}));
vi.mock('./data', () => ({
  useConfigText: () => ({ isFetching: false, refetch: () => undefined, ...answer.current }),
}));

/** What the text box was last told. */
let shown: ConfigViewProps | null = null;
vi.mock('./ConfigView', () => ({
  default: (props: ConfigViewProps) => {
    shown = props;
    return <div data-testid="config-view" />;
  },
}));

const version: ConfigVersion = {
  id: 900,
  number: 3,
  device_id: 'd1',
  kind: 'running',
  sha256: 'abcdef0123456789',
  lines: 6,
  bytes: TEXT.length,
  first_seen: 1_700_000_000_000,
  last_seen: 1_700_000_000_000,
  origin: 'manual',
  pinned: false,
};

let root: Root;
let host: HTMLElement;
const go = vi.fn();

beforeEach(() => {
  vi.useFakeTimers();
  shown = null;
  go.mockReset();
  answer.current = { data: { version, text: TEXT, redacted: true } };
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

async function show(place: Partial<HistoryPlace> = {}, revealed = false): Promise<void> {
  await act(async () => {
    root.render(
      <WholeText
        version={version}
        kind="running"
        place={{ ...NOWHERE, device: 'd1', ...place }}
        go={go}
        revealed={revealed}
        onSecrets={() => undefined}
      />,
    );
    // The text box is loaded lazily.
    await vi.dynamicImportSettled();
  });
}

const field = () => host.querySelector('input') as HTMLInputElement;
const count = () => host.querySelector('[data-testid="find-count"]')?.textContent;
const key = (target: EventTarget, init: KeyboardEventInit) => {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
  act(() => void target.dispatchEvent(event));
  return event;
};
const type = (value: string) =>
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field(), value);
    field().dispatchEvent(new Event('input', { bubbles: true }));
  });
/** The text of the match that is marked as the current one. */
const at = () => {
  const range = shown?.matches?.[shown.current ?? -1];
  return range ? { line: shown!.text.slice(0, range.from).split('\n').length, text: shown!.text.slice(range.from, range.to) } : null;
};

describe('a hit of the search across all devices', () => {
  it('opens at its line, with the search still in hand', async () => {
    await show({ find: 'ip address', line: 5 });
    expect(field().value).toBe('ip address');
    expect(at()).toEqual({ line: 5, text: 'ip address' });
    expect(count()).toBe('2 of 2');
    // The line is marked by itself, and called by the device's own number.
    expect(shown?.line).toBe(TEXT.indexOf(' ip address 10.0.20.2'));
    expect(shown?.label).toBe('Running configuration, version 3');
  });

  it('walks on to the next one and to the one before, by button and by key', async () => {
    await show({ find: 'interface', line: 4 });
    expect(at()?.line).toBe(4);
    key(field(), { key: 'Enter' });
    expect(at()?.line).toBe(6);
    // Round the end, as every editor does.
    key(window, { key: 'F3' });
    expect(at()?.line).toBe(2);
    key(window, { key: 'F3', shiftKey: true });
    expect(at()?.line).toBe(6);
    act(() => (host.querySelector('[aria-label="Previous match"]') as HTMLElement).click());
    expect(at()?.line).toBe(4);
    act(() => (host.querySelector('[aria-label="Next match"]') as HTMLElement).click());
    expect(at()?.line).toBe(6);
  });

  it('says that there are more matches than it walks through', async () => {
    const many = 'x\n'.repeat(MAX_MATCHES + 1);
    answer.current = { data: { version, text: many, redacted: true } };
    await show({ find: 'x', line: 2 });
    expect(count()?.replace(/\s/g, ' ')).toBe('2 of the first 5 000');
  });

  it('stays at its line when the browser reads the pattern differently from the engine', async () => {
    // The engine's regular expressions know (?x), the browser's do not.
    await show({ find: '(?x) ip \\s address', regex: true, line: 3 });
    expect(shown?.line).toBe(TEXT.indexOf(' ip address 10.0.10.2'));
    expect(shown?.current).toBeNull();
    expect(count()).toBe('not a pattern the browser can read');
  });

  it('steps from a line that is no match itself to the matches around it', async () => {
    await show({ find: 'interface', line: 3 });
    expect(shown?.current).toBeNull();
    expect(count()).toBe('3 matches');
    key(field(), { key: 'Enter' });
    expect(at()?.line).toBe(4);
  });

  it('says when the version it leads to has no such line', async () => {
    await show({ find: 'interface', line: 99 });
    expect(host.textContent).toContain('This version has no line 99.');
    expect(at()?.line).toBe(2);
  });
});

describe('searching in the text', () => {
  it('leaves the browser its own F3 while there is nothing to look for', async () => {
    await show();
    expect(key(window, { key: 'F3' }).defaultPrevented).toBe(false);
    type('vlan');
    expect(key(window, { key: 'F3' }).defaultPrevented).toBe(true);
  });

  it('puts what is typed into the address once the typing stops, and lets go of the line', async () => {
    await show({ find: 'interface', line: 4 });
    type('hostname');
    expect(go).toHaveBeenLastCalledWith({ find: 'hostname', line: null }, 'refine');
    go.mockReset();
    await show({ find: 'interface' });
    type('hostname SW');
    expect(go).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(400));
    expect(go).toHaveBeenCalledExactlyOnceWith({ find: 'hostname SW', line: null }, 'refine');
  });

  it('stays out of the address while secrets are shown, since it may be one', async () => {
    answer.current = { data: { version, text: `${TEXT}enable secret Hunter22\n`, redacted: false } };
    await show({ find: 'interface' }, true);
    type('Hunter22');
    act(() => void vi.advanceTimersByTime(400));
    expect(at()).toEqual({ line: 7, text: 'Hunter22' });
    expect(go).toHaveBeenCalledExactlyOnceWith({ line: null }, 'refine');
  });

  it('tells a version that has been deleted from one that could not be read', async () => {
    answer.current = { isError: true, error: new RpcError('not_found', 'configuration version 900') };
    await show();
    expect(host.textContent).toContain('Version 3 is no longer stored');
    expect(host.textContent).not.toContain('900');
    act(() => (host.querySelector('button') as HTMLElement).click());
    expect(go).toHaveBeenCalledWith({ version: null, line: null, view: 'text' });

    answer.current = { isError: true, error: new RpcError('internal', 'disk I/O error') };
    await show();
    expect(host.textContent).toContain('The configuration could not be read');
    expect(host.textContent).toContain('disk I/O error');
  });
});
