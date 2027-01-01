// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigDeleteParams, ConfigVersion, DeleteResult, GoneVersion } from '@/api/types/config';
import { useToasts } from '@/design/Toast';
import { DeleteVersions } from './DeleteVersions';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const gone = (number: number, partial: Partial<GoneVersion> = {}): GoneVersion => ({
  id: 100 + number,
  number,
  kind: 'running',
  lines: 90,
  first_seen: new Date(2026, 2, number, 12).getTime(),
  ...partial,
});

const NOTHING: DeleteResult = {
  deleted: 0,
  kept_pinned: [],
  kept_newest: [],
  versions: [],
  dry_run: true,
};

/** What the engine would answer, by what it was asked. */
let engine: (params: ConfigDeleteParams) => DeleteResult = () => NOTHING;
let asked: (ConfigDeleteParams | null)[] = [];
/** Whether the engine refuses the deletion itself. */
let refuses = false;
const deleted = vi.fn();
const askedAgain = vi.fn();

vi.mock('./data', () => ({
  useDeletionPlan: (params: ConfigDeleteParams | null) => {
    asked.push(params);
    return {
      data: params ? engine(params) : undefined,
      isError: false,
      isFetching: false,
      refetch: askedAgain,
    };
  },
  useDeleteVersions: () => ({
    isPending: false,
    mutate: (
      params: ConfigDeleteParams,
      handlers: { onSuccess: (result: DeleteResult) => void; onError: () => void },
    ) => {
      deleted(params);
      if (refuses) handlers.onError();
      else handlers.onSuccess({ ...engine(params), dry_run: false });
    },
  }),
}));

let root: Root;
let host: HTMLElement;
const onDeleted = vi.fn();

beforeEach(() => {
  asked = [];
  refuses = false;
  deleted.mockReset();
  askedAgain.mockReset();
  onDeleted.mockReset();
  useToasts.setState({ toasts: [] });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function show(only?: ConfigVersion, alone = false): void {
  act(() =>
    root.render(
      <DeleteVersions
        deviceId="d1"
        deviceName="SW1"
        kind="running"
        only={only}
        alone={alone}
        onClose={() => undefined}
        onDeleted={onDeleted}
      />,
    ),
  );
}

const plan = () => document.querySelector('[data-testid="deletion-plan"]')?.textContent ?? '';
const button = (name: RegExp) => {
  const found = [...document.querySelectorAll('button')].find((entry) => name.test(entry.textContent ?? ''));
  if (!found) throw new Error(`no button ${name}`);
  return found;
};
const day = (value: string) =>
  act(() => {
    const input = document.querySelector('input[type="date"]') as HTMLInputElement;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });

describe('deleting old versions', () => {
  it('offers the other history only where a device has one', () => {
    show();
    expect(document.body.textContent).toContain('The startup configuration’s too');
    show(undefined, true);
    expect(document.body.textContent).not.toMatch(/startup/i);
  });

  it('names what goes and what stays before anything happens', () => {
    engine = () => ({
      ...NOTHING,
      deleted: 4,
      versions: [gone(1), gone(2), gone(3), gone(5)],
      kept_pinned: [104],
    });
    show();
    expect(plan()).toContain('4 versions go: versions 1 to 3 and 5 of the running configuration');
    expect(plan()).toContain('from 2026-03-01 to 2026-03-05');
    expect(plan()).toContain('Stays: 1 pinned.');
    expect(deleted).not.toHaveBeenCalled();
  });

  it('deletes exactly the versions that were named, and not whatever is old by then', () => {
    engine = () => ({ ...NOTHING, deleted: 2, versions: [gone(1), gone(2)] });
    show();
    act(() => button(/^Delete 2 versions$/).click());
    expect(deleted).toHaveBeenCalledExactlyOnceWith({ version_ids: [101, 102] });
    expect(onDeleted).toHaveBeenCalledWith([101, 102]);
    expect(useToasts.getState().toasts.map((entry) => entry.title)).toEqual(['2 versions deleted']);
  });

  it('names anew what there is to delete when the engine refuses, because one has gone meanwhile', () => {
    engine = () => ({ ...NOTHING, deleted: 2, versions: [gone(1), gone(2)] });
    refuses = true;
    show();
    act(() => button(/^Delete 2 versions$/).click());
    expect(onDeleted).not.toHaveBeenCalled();
    expect(useToasts.getState().toasts).toEqual([]);
    expect(askedAgain).toHaveBeenCalledOnce();
  });

  it('asks about the day that is typed, and about nothing while it is no day', () => {
    engine = () => NOTHING;
    show();
    day('2026-03-09');
    expect(asked.at(-1)).toEqual({
      device_id: 'd1',
      kind: 'running',
      replaced_before: new Date(2026, 2, 9).getTime(),
    });
    expect(plan()).toBe('Nothing would be deleted.');
    expect(button(/^Delete$/).disabled).toBe(true);
    day('');
    expect(asked.at(-1)).toBeNull();
    expect(document.body.textContent).toContain('Not a day');
    expect(button(/^Delete$/).disabled).toBe(true);
  });

  it('starts a history over only when that is what was chosen', () => {
    engine = (params) =>
      params.replaced_before === undefined
        ? { ...NOTHING, deleted: 3, versions: [gone(1), gone(2), gone(3)] }
        : NOTHING;
    show();
    expect(plan()).toBe('Nothing would be deleted.');
    const all = document.querySelector('input[type="radio"][value="all"]') as HTMLInputElement;
    act(() => all.click());
    act(() => button(/^Delete 3 versions$/).click());
    expect(deleted).toHaveBeenCalledExactlyOnceWith({ device_id: 'd1', kind: 'running' });
  });

  it('does not say of which of the two histories the newest stays when it cannot tell', () => {
    engine = () => ({ ...NOTHING, kept_newest: [105] });
    show();
    expect(plan()).toContain('Stays: the newest running configuration.');
    act(() => (document.querySelector('input[type="checkbox"]') as HTMLInputElement).click());
    expect(asked.at(-1)).not.toHaveProperty('kind');
    expect(plan()).toContain('Stays: the newest of one of the two.');
    engine = () => ({ ...NOTHING, kept_newest: [105, 205] });
    show();
    expect(plan()).toContain('Stays: the newest running and startup configuration.');
  });

  it('of one version asks about that one only', () => {
    engine = () => ({ ...NOTHING, deleted: 1, versions: [gone(2)] });
    const { lines, first_seen, ...rest } = gone(2);
    show({
      ...rest,
      device_id: 'd1',
      sha256: 'x',
      lines,
      bytes: 10,
      first_seen,
      last_seen: first_seen,
      origin: 'manual',
      pinned: false,
    });
    expect(asked.at(-1)).toEqual({ version_ids: [102] });
    expect(document.body.textContent).toContain('Delete version 2?');
    expect(document.querySelector('input[type="date"]')).toBeNull();
    expect(plan()).toContain('1 version goes: version 2 of the running configuration, from 2026-03-02.');
  });
});
