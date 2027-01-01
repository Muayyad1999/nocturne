// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Applied, ApplyParams, Problem } from '@/api/types/places/door';
import { useToasts } from '@/design/Toast';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { Questions } from './Questions';
import { steps, useSteps } from './steps';
import { type Door, useDoor } from './useDoor';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

let door: Door;
function Page() {
  door = useDoor();
  return <Questions />;
}

const applied = (step: number | undefined, more: Partial<Applied> = {}): Applied => ({
  ...(step === undefined ? {} : { step }),
  hash: 'h',
  counts: { new: 0, changed: 1, same: 0, stopped: 0 },
  ops: [{ i: 0, status: step === undefined ? 'same' : 'changed' }],
  ...more,
});
const stopped = (problems: Problem[], i = 0): RpcError =>
  new RpcError('invalid', 'one of them cannot be done', {
    ...applied(undefined, { counts: { new: 0, changed: 0, same: 0, stopped: 1 } }),
    ops: [{ i, status: 'stopped', problems }],
  });

/** What an Undo would lose for good, as it says when it is only looked at. */
let losses: string[] = [];
/** The codes of the record before and after the step, as the history has them. */
let codes: [string[], string[]] = [[], ['Door code']];
const isLook = (method: string, params: unknown) =>
  method === 'places.undo' && (params as { dry_run?: boolean }).dry_run === true;

/** The answers of the door, one after the other; a look at an Undo is none of them. */
function answers(...all: (unknown | RpcError)[]): void {
  backend.rpc.mockImplementation(async (method, params) => {
    if (isLook(method, params)) return { ...applied(undefined), title: 'x', kept: [], rest: [], for_good: losses };
    if (method === 'places.history') {
      const [before, after] = codes.map((names) => ({ secrets: names.map((name) => ({ name })) }));
      return { rows: [], changes: [{ ref: 'place:b2a', name: 'Closet 2A', before, after, fields: ['secrets'] }] };
    }
    const next = all.shift();
    if (next instanceof RpcError) throw next;
    return next;
  });
}
const sent = () =>
  backend.rpc.mock.calls
    .filter(([method, params]) => method !== 'places.history' && !isLook(method, params))
    .map(([method, params]) => [method, params as ApplyParams] as const);
const toasts = () => useToasts.getState().toasts;
const lastToast = () => toasts().at(-1);
const dialog = () => document.querySelector('[role="dialog"]');

const move = { op: 'gear.put' as const, ref: 'SW-COER', place: 'place:b', rev: 3 };
const words = { title: 'SW-CORE to Building B' };

beforeEach(() => {
  losses = [];
  codes = [[], ['Door code']];
  backend.rpc.mockReset();
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  steps.forget();
  const client = createQueryClient();
  mount(
    <QueryClientProvider client={client}>
      <Page />
    </QueryClientProvider>,
  );
});
afterEach(unmount);

describe('a step', () => {
  it('is done at once and offers Undo in its message', async () => {
    answers(applied(7), applied(8, { title: 'x', kept: [], rest: [], for_good: [] } as object));
    const outcome = await door.apply({ ops: [move] }, words);
    expect(outcome.is).toBe('done');
    expect(lastToast()).toMatchObject({ tone: 'success', title: words.title, action: { label: 'Undo' } });
    lastToast()?.action?.onSelect();
    await settle();
    expect(sent().map(([method]) => method)).toEqual(['places.apply', 'places.undo']);
    expect(sent()[1]?.[1]).toMatchObject({ step: 7 });
    expect(lastToast()?.title).toBe('Taken back');
  });

  it('is not called saved when everything was so already', async () => {
    answers(applied(undefined));
    await door.apply({ ops: [move] }, words);
    expect(lastToast()).toMatchObject({ tone: 'info', title: 'Nothing to change' });
    expect(useSteps.getState().made).toEqual([]);
  });

  it('that did not arrive is sent again with the text it had, so it is done once', async () => {
    answers(new RpcError('unavailable', 'Nocturne does not answer'), applied(7));
    const outcome = await door.apply({ ops: [move] }, words);
    expect(outcome.is).toBe('failed');
    // It can be written for all that is known here.
    expect(lastToast()).toMatchObject({ tone: 'error', title: `No answer: ${words.title}`, action: { label: 'Try again' } });
    lastToast()?.action?.onSelect();
    await settle();
    const [first, second] = sent();
    expect(first?.[1].once).toMatch(/^[0-9a-f]{24}$/);
    expect(second?.[1]).toEqual(first?.[1]);
    expect(lastToast()?.tone).toBe('success');

    answers(applied(9));
    await door.apply({ ops: [move] }, words);
    expect(sent()[2]?.[1].once).not.toBe(first?.[1].once);
  });

  it('is the same step when Save is pressed again instead of Try again, and another one once it was taken back', async () => {
    const lost = new RpcError('unavailable', 'Nocturne does not answer');
    answers(lost, lost, applied(7), applied(8, { title: 'x', kept: [], rest: [], for_good: [] } as object), applied(9));
    await door.apply({ ops: [move] }, words);
    await door.apply({ ops: [move] }, words);
    await door.apply({ ops: [move] }, words);
    const once = sent().map(([, params]) => params.once);
    expect(new Set(once).size).toBe(1);
    await door.undo(7, 'x');
    await door.apply({ ops: [move] }, words);
    expect(once).not.toContain(sent().at(-1)?.[1].once);
  });

  it('is a new wish once something else was written in between', async () => {
    const lost = new RpcError('unavailable', 'Nocturne does not answer');
    answers(lost, applied(7), applied(8));
    await door.apply({ ops: [move] }, words);
    const retry = lastToast()?.action;
    await door.apply({ ops: [{ op: 'gear.put', ref: 'gear:1', place: 'place:c' }] }, words);
    await door.apply({ ops: [move] }, words);
    const [first, , third] = sent().map(([, params]) => params.once);
    expect(third).not.toBe(first);
    // *Try again* in the old message still means the old one.
    answers(applied(7));
    retry?.onSelect();
    await settle();
    expect(sent().at(-1)?.[1].once).toBe(first);
  });

  it('that arrives only by Try again is told to whoever waits for it', async () => {
    const late = vi.fn();
    answers(new RpcError('unavailable', 'Nocturne does not answer'), applied(7));
    await door.apply({ ops: [move] }, { ...words, late });
    expect(late).not.toHaveBeenCalled();
    lastToast()?.action?.onSelect();
    await settle();
    expect(late).toHaveBeenCalledTimes(1);
    expect(late.mock.calls[0]?.[0]).toMatchObject({ is: 'done', applied: { step: 7 }, sent: [move] });
  });
});

describe('a step that is stopped', () => {
  it('says the cause once, not that what builds on it cannot be done either', async () => {
    const cause: Problem = { level: 'stop', code: 'same_name', text: 'HQ has a Building D already.' };
    const follower: Problem = { level: 'stop', code: 'needs_another', text: 'It needs `tmp:new1`.' };
    const both = new RpcError('invalid', 'no', {
      ...applied(undefined, { counts: { new: 0, changed: 0, same: 0, stopped: 2 } }),
      ops: [
        { i: 0, status: 'stopped', problems: [cause] },
        { i: 1, status: 'stopped', problems: [follower] },
      ],
    });
    answers(both);
    const outcome = door.apply({ ops: [{ op: 'place.save', tmp: 'new1', name: 'Building D' }, { ...move, place: 'tmp:new1' }] }, words);
    await settle();
    expect(dialog()?.textContent).toContain('one thing is in the way');
    expect(dialog()?.textContent).toContain('HQ has a Building D already.');
    expect(dialog()?.textContent).not.toContain('tmp:');
    expect(dialog()?.textContent).not.toContain('Do the other');
    click(byName('button', 'Cancel'));
    await outcome;
  });

  it('asks what was meant, and does it with the answer', async () => {
    const near = [{ ref: 'gear:core', name: 'SW-CORE', line: 'in Building A' }];
    answers(stopped([{ level: 'stop', code: 'not_found', text: 'There is no SW-COER.', said: 'SW-COER', near }]), applied(7));
    const outcome = door.apply({ ops: [move] }, words);
    await settle();
    expect(dialog()?.textContent).toMatch(/There is no SW-COER/);
    click(byName('[role="dialog"] button', /^SW-CORE/));
    expect((await outcome).is).toBe('done');
    await settle();
    expect(sent()[1]?.[1].ops).toEqual([{ ...move, ref: 'gear:core' }]);
    expect(dialog()).toBeNull();
  });

  it('writes nothing when nobody answers', async () => {
    answers(stopped([{ level: 'stop', code: 'not_found', text: 'There is no SW-COER.' }]));
    const outcome = door.apply({ ops: [move] }, words);
    await settle();
    click(byName('[role="dialog"] button', 'Cancel'));
    expect((await outcome).is).toBe('left');
    expect(sent()).toHaveLength(1);
    expect(toasts()).toEqual([]);
  });

  it('that wants a reason takes one, for the operations that need it', async () => {
    answers(stopped([{ level: 'reason', code: 'keep_off', text: 'Do not touch: heart monitor.' }], 1), applied(7));
    const outcome = door.apply({ ops: [move, move] }, words);
    await settle();
    const field = document.querySelector<HTMLInputElement>('[role="dialog"] input');
    if (!field) throw new Error('no field for the reason');
    expect(byName('[role="dialog"] button', 'Do it').hasAttribute('disabled')).toBe(true);
    type(field, 'agreed with the ward');
    press(field, 'Enter');
    expect((await outcome).is).toBe('done');
    expect(sent()[1]?.[1].whys).toEqual({ 1: 'agreed with the ward' });
  });

  it('is handed back to a page that shows it beside what was typed', async () => {
    answers(stopped([{ level: 'stop', code: 'same_name', text: 'There is one of that name.' }]));
    const outcome = await door.apply({ ops: [move] }, { ...words, quiet: true });
    expect(outcome).toMatchObject({ is: 'stopped', applied: { ops: [{ status: 'stopped' }] } });
    expect(dialog()).toBeNull();
    expect(toasts()).toEqual([]);
  });

  it('because somebody was faster says who, and is done only when it is still wanted', async () => {
    const rows = [{ ref: 'gear:core', name: 'SW-CORE', by: 'Sara', at: Date.now() }];
    answers(new RpcError('conflict', 'it was changed', { rows }), applied(7));
    const outcome = door.apply({ ops: [move] }, words);
    await settle();
    expect(dialog()?.textContent).toMatch(/SW-CORE.*Sara/);
    click(byName('[role="dialog"] button', 'Do it all the same'));
    expect((await outcome).is).toBe('done');
    expect(sent()[1]?.[1].ops).toEqual([{ op: 'gear.put', ref: 'SW-COER', place: 'place:b' }]);
  });
});

describe('what cannot be taken back', () => {
  const remove = { op: 'place.remove' as const, ref: 'place:b' };
  const look = (code: 'for_good' | 'also_goes', text: string) =>
    applied(undefined, { ops: [{ i: 0, status: 'changed', problems: [{ level: 'look', code, text }] }] });

  it('does not happen when it could not be found out whether something goes for good', async () => {
    answers(new RpcError('unavailable', 'Nocturne does not answer'), look('for_good', 'The door code goes.'), applied(7));
    const late = vi.fn();
    const outcome = await door.apply({ ops: [remove] }, { ...words, late });
    expect(outcome.is).toBe('failed');
    expect(sent()).toHaveLength(1);
    expect(sent()[0]?.[1]).toMatchObject({ dry_run: true });
    expect(lastToast()).toMatchObject({ tone: 'error', action: { label: 'Try again' } });
    // Trying again begins with looking again.
    lastToast()?.action?.onSelect();
    await settle();
    expect(dialog()?.textContent).toMatch(/The door code goes/);
    click(byName('[role="dialog"] button', 'Do it'));
    await settle();
    await settle();
    expect(sent().map(([, params]) => params.dry_run === true)).toEqual([true, true, false]);
    expect(late).toHaveBeenCalledTimes(1);
  });

  it('is said before it is done', async () => {
    answers(look('for_good', 'The door code goes.'), applied(7));
    const outcome = door.apply({ ops: [remove] }, words);
    await settle();
    expect(sent()).toHaveLength(1);
    expect(sent()[0]?.[1].dry_run).toBe(true);
    expect(dialog()?.textContent).toMatch(/The door code goes/);
    click(byName('[role="dialog"] button', 'Do it'));
    expect((await outcome).is).toBe('done');
    expect(sent()[1]?.[1].dry_run).toBeUndefined();
  });

  it('is said too when it goes only because of a way out, which stands instead of what was stopped', async () => {
    const lift = { ...remove, contents: 'lift' as const };
    const full: Problem = { level: 'stop', code: 'has_contents', text: 'It has 2 things in it.', offers: [{ label: 'Remove it all the same', op: lift }] };
    answers(applied(undefined, { ops: [{ i: 0, status: 'stopped', problems: [full] }] }), look('for_good', 'The door code goes.'), applied(7));
    const outcome = door.apply({ ops: [remove] }, words);
    await settle();
    click(byName('[role="dialog"] button', 'Remove it all the same'));
    await settle();
    expect(sent().every(([, params]) => params.dry_run)).toBe(true);
    expect(dialog()?.textContent).toMatch(/The door code goes/);
    click(byName('[role="dialog"] button', 'Do it'));
    expect((await outcome).is).toBe('done');
    expect(sent()[2]?.[1].ops).toEqual([lift]);
  });

  it('is called what it is when something else was chosen instead: out of service is not removed', async () => {
    const retire = { op: 'gear.retire' as const, ref: 'gear:a', cables: 'take_out' as const };
    const hangs: Problem = { level: 'stop', code: 'hangs_on_it', text: '2 cables hang on it.', offers: [{ label: 'Take it out of service', op: retire }] };
    answers(applied(undefined, { ops: [{ i: 0, status: 'stopped', problems: [hangs] }] }), applied(7));
    const outcome = door.apply({ ops: [{ op: 'gear.remove', ref: 'gear:a' }] }, { title: 'Remove SW-A', done: 'SW-A is removed' });
    await settle();
    click(byName('[role="dialog"] button', 'Take it out of service'));
    expect((await outcome).is).toBe('done');
    expect(sent().at(-1)?.[1].ops).toEqual([retire]);
    expect(lastToast()).toMatchObject({ title: 'Take it out of service', description: 'Instead of: Remove SW-A.' });
  });

  it('is not claimed of what Undo does bring back', async () => {
    answers(look('also_goes', 'With it Floor 1 is removed.'));
    const outcome = door.apply({ ops: [remove] }, words);
    await settle();
    expect(dialog()?.textContent).toMatch(/With it Floor 1 is removed/);
    expect(dialog()?.textContent).toMatch(/Undo brings it back/);
    click(byName('[role="dialog"] button', 'Cancel'));
    expect((await outcome).is).toBe('left');
    expect(sent()).toHaveLength(1);
  });
});

describe('taking back', () => {
  const undone = (step: number) => applied(step, { title: 'x', kept: [], rest: [], for_good: [] } as object);

  it('goes through the steps of this window, last first, and can be done again', async () => {
    answers(applied(7), applied(8), undone(9), undone(10));
    await door.apply({ ops: [move] }, { title: 'first' });
    await door.apply({ ops: [move] }, { title: 'second' });
    await door.undoLast();
    expect(sent()[2]).toMatchObject(['places.undo', { step: 8 }]);
    expect(useSteps.getState().made.map((one) => one.title)).toEqual(['first']);
    // Doing it again takes back the step that had taken it back.
    await door.redoLast();
    expect(sent()[3]).toMatchObject(['places.undo', { step: 9 }]);
    expect(useSteps.getState().made.map((one) => [one.step, one.title])).toEqual([
      [7, 'first'],
      [10, 'second'],
    ]);
  });

  it('is not done again once something else was written', async () => {
    answers(applied(7), undone(8), applied(9));
    await door.apply({ ops: [move] }, { title: 'first' });
    await door.undoLast();
    await door.apply({ ops: [move] }, { title: 'second' });
    await door.redoLast();
    expect(sent()).toHaveLength(3);
    expect(useSteps.getState().made.map((one) => one.title)).toEqual(['second']);
  });

  it('knows a step as soon as it is written, also while the lists are still being read again', async () => {
    answers(applied(7));
    let saidBefore: number | undefined;
    const stop = useSteps.subscribe(() => (saidBefore ??= toasts().length));
    await door.apply({ ops: [move] }, words);
    stop();
    expect(saidBefore).toBe(0);
    expect(toasts()).toHaveLength(1);
  });

  it('does nothing where nothing was done here: a colleague\'s step is never taken back by two keys', async () => {
    await door.undoLast();
    expect(sent()).toEqual([]);
    expect(lastToast()?.title).toBe('Nothing to take back');
  });

  it('whose answer got lost is asked for again as the very same', async () => {
    answers(new RpcError('unavailable', 'Nocturne does not answer'), undone(9));
    expect(await door.undo(7, 'x')).toBe(false);
    lastToast()?.action?.onSelect();
    await settle();
    expect(sent()[1]).toEqual(sent()[0]);
    expect(lastToast()?.title).toBe('Taken back');
  });

  it('asks before it loses a code for good, and leaves it where nobody says yes', async () => {
    losses = ['“Door code” of Closet 2A'];
    answers(undone(9), undone(10));
    const first = door.undo(7, 'Set “Door code” of Closet 2A');
    await settle();
    expect(dialog()?.textContent).toContain('This goes for good');
    expect(dialog()?.textContent).toContain('“Door code” of Closet 2A');
    click(byName('button', 'Cancel'));
    expect(await first).toBe(false);
    expect(sent()).toEqual([]);
    expect(toasts()).toEqual([]);

    const second = door.undo(7, 'Set “Door code” of Closet 2A');
    await settle();
    click(byName('button', 'Take it back'));
    expect(await second).toBe(true);
    await settle();
    expect(sent()).toHaveLength(1);
    expect(dialog()).toBeNull();
  });

  it('does not ask about a code that the step itself had lost, and says that it stays gone', async () => {
    losses = ['“Door code” of Closet 2A'];
    codes = [['Door code'], []];
    answers(applied(9, { title: 'x', kept: [], rest: [], for_good: losses } as object));
    expect(await door.undo(7, 'Remove Closet 2A')).toBe(true);
    expect(dialog()).toBeNull();
    expect(lastToast()?.description).toBe('Remove Closet 2A. Gone for good: “Door code” of Closet 2A.');
  });

  it('asks the same of what is done again', async () => {
    answers(applied(7), undone(8));
    await door.apply({ ops: [move] }, words);
    await door.undoLast();
    losses = ['“PIN” of SW-1'];
    const again = door.redoLast();
    await settle();
    click(byName('button', 'Cancel'));
    await again;
    expect(sent()).toHaveLength(2);
  });

  it('is not done where nobody could look what it loses, and trying again looks again', async () => {
    losses = ['“PIN” of SW-1'];
    answers(undone(9));
    backend.rpc.mockRejectedValueOnce(new RpcError('unavailable', 'Nocturne does not answer'));
    expect(await door.undo(7, 'x')).toBe(false);
    expect(sent()).toEqual([]);
    lastToast()?.action?.onSelect();
    await settle();
    expect(dialog()?.textContent).toContain('“PIN” of SW-1');
    click(byName('button', 'Cancel'));
    await settle();
  });

  it('takes two steps back when the keys are pressed twice, and not one of them twice', async () => {
    answers(applied(7), applied(8), undone(9), undone(10));
    await door.apply({ ops: [move] }, { title: 'first' });
    await door.apply({ ops: [move] }, { title: 'second' });
    await Promise.all([door.undoLast(), door.undoLast()]);
    expect(sent().slice(2).map(([, params]) => (params as { step?: number }).step)).toEqual([8, 7]);
  });

  it('says what cannot be put back, and offers the rest', async () => {
    const details = { kept: [{ ref: 'gear:a', name: 'SW-A', why: 'Sara changed it on 3 March' }], rest: ['gear:b', 'gear:c'] };
    answers(new RpcError('conflict', 'some of it', details), undone(9));
    expect(await door.undo(7, 'Building B')).toBe(false);
    expect(lastToast()?.description).toMatch(/SW-A: Sara changed it on 3 March/);
    expect(lastToast()?.action?.label).toBe('Take back the other 2');
    lastToast()?.action?.onSelect();
    await settle();
    expect(sent()[1]).toMatchObject(['places.undo', { step: 7, only: ['gear:b', 'gear:c'] }]);
  });
});

describe('putting things somewhere', () => {
  it('makes a new place in the same step, so one Undo takes both back', async () => {
    answers(applied(7));
    const to = { is: 'new' as const, under: 'place:hq', levels: [{ name: 'Building D', kind: 'building' as const }] };
    await door.put([{ ref: 'gear:a', name: 'SW-A' }], to, 'Building D');
    expect(sent()[0]).toMatchObject([
      'places.apply',
      {
        ops: [
          { op: 'place.save', tmp: 'new1', name: 'Building D', kind: 'building', parent: 'place:hq' },
          { op: 'gear.put', ref: 'gear:a', place: 'tmp:new1' },
        ],
      },
    ]);
  });

  it('says how many things have a building because of it', async () => {
    answers({ ...applied(7), made: [], sites_filled: 2, behind: 96 });
    await door.put(
      [
        { ref: 'gear:a', name: 'SW-A' },
        { ref: 'gear:b', name: 'SW-B' },
      ],
      { is: 'place', ref: 'place:b' },
      'Building B',
    );
    expect(sent()[0]).toMatchObject(['places.set', { things: ['gear:a', 'gear:b'], to: 'place:b' }]);
    expect(lastToast()).toMatchObject({
      title: '2 things are in Building B',
      description: '96 things behind have a building now. Site was filled for 2.',
    });
  });
});
