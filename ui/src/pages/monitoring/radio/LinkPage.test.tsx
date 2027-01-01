// @vitest-environment happy-dom
/**
 * The page of one radio link: the states of it that must read differently,
 * and what a page that shows yesterday's figures, or half of a link, may not
 * leave out.
 */

import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Job } from '@/api/types/core';
import type { ChartMark } from '@/design/TimeSeriesChart';
import { useToasts } from '@/design/Toast';
import {
  channel,
  evaluation,
  ladder,
  link,
  NOW,
  proof,
  Refusal,
  scored,
  SEEN_WITH_MORE,
  survey,
  unprepared,
  type RadioWorld,
} from '../../../../tests/support/radio';
import { emit, newWorld } from '../../../../tests/support/radioClient';
import { control, controls, fill, later, mount, press, rowsOf, text, unmount, where } from '../../../../tests/support/radioScreen';
import { RadioLinkPage } from '.';
import type { ChartLine } from '../MetricChart';
import { UNVERIFIED } from './words';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);

/** What the page has drawn. The drawing itself is `MetricChart.test.tsx`'s and `marks.test.tsx`'s. */
const drawn = new Map<string, { of?: string; lines: readonly ChartLine[]; marks?: readonly ChartMark[] }>();
vi.mock('../MetricChart', () => ({
  MetricChart: ({ title, subtitle, lines, marks }: { title: string; subtitle?: string; lines: readonly ChartLine[]; marks?: readonly ChartMark[] }) => {
    drawn.set(title, { of: subtitle, lines, marks });
    return <figure aria-label={title} />;
  },
}));

let world: RadioWorld;
const back = vi.fn();

beforeEach(() => {
  world = newWorld();
  drawn.clear();
  back.mockClear();
});
afterEach(unmount);

const open = (id = 'rl-tower') => mount(<RadioLinkPage id={id} onBack={back} />, `/monitoring/radio?link=${id}`);

/** The part of the page under a heading. */
function panel(title: string): HTMLElement {
  const heading = [...document.querySelectorAll('h2, h3')].find((entry) => entry.textContent?.startsWith(title));
  const found = heading?.closest('section');
  if (!found) throw new Error(`there is no panel “${title}”; there are: ${[...document.querySelectorAll('h2, h3')].map((entry) => entry.textContent).join(' | ')}`);
  return found;
}

describe('the two ends', () => {
  it('stand side by side, every figure with the age of the read it is from', async () => {
    await open();
    expect(text(panel('Master: TOWER-A'))).toContain('Radio and peer read 2m ago');
    expect(text(panel('Slave: TOWER-B'))).toMatch(/Signal it receives−61\sdBm/);
    expect(text(panel('Slave: TOWER-B'))).toContain('Reached through its own link');
  });

  it('say that a figure is old, and that the peer was read at another time than the radio', async () => {
    const { detail } = world.find('rl-tower');
    Object.assign(detail.ends[0], { read_at: NOW - 3 * 3_600_000, peers_read_at: NOW - 60_000 });
    await open();
    expect(text(panel('Master: TOWER-A'))).toContain('Radio last read 3h ago, its peer read 1m ago');
  });

  it('keep a read that failed apart from one that a change holds back, and from a radio never read', async () => {
    const { detail } = world.find('rl-tower');
    detail.ends[0].read_error = 'held by the change ch-5, which is applying';
    Object.assign(detail.ends[1], { read_at: null, peers_read_at: null, radio: null, peer: null });
    await open();
    expect(text(panel('Master: TOWER-A'))).toContain('Not read at the latest attempt: held by the change ch-5, which is applying. What is shown is from 2m ago.');
    expect(text(panel('Slave: TOWER-B'))).toContain('Radio not read yet');
  });

  it('are honest about one that was not found in the inventory: nothing is read from it, and it can be added or is still to be read', async () => {
    await open('rl-barn');
    const slave = panel('Slave: barn-cpe');
    expect(text(slave)).toContain('This radio was not found in the inventory, so nothing is read from this end and what stands here is what GATE-N reports of it.');
    expect(text(slave)).toContain('If it is there already, its radios have not been read yet.');
    expect(control('Add the device', slave).getAttribute('href')).toBe('/devices');
    expect(text(slave)).not.toContain('Not read');
  });

  it('do not say of a device that has no radio that its radio was read', async () => {
    const { detail } = world.find('rl-tower');
    const slave = detail.ends[1];
    slave.end.manageable = 'read_only';
    Object.assign(slave, { radio: null, peer: null });
    await open();
    const said = () => text(panel('Slave: TOWER-B'));
    expect(said()).toContain('The device was asked for its radios 2m ago, and this one was not among them. What stands here is what TOWER-A reports of it.');
    expect(said()).toMatch(/Signal it receives−60\sdBm/);
    expect(said()).toContain('Nocturne has no way to write the radio of TOWER-B.');
    expect(said()).not.toMatch(/[Rr]ead only|Not read|Radio and peer read/);
    unmount();

    // One that is not asked at all: no command line, or a type that reads none.
    Object.assign(slave, { read_at: null, peers_read_at: null });
    await open();
    expect(said()).toContain('Nocturne cannot read this radio: the device has no command line, or is not known to be of a type whose radios are collected.');
    expect(said()).not.toContain('not read yet');
  });

  it('call an end that no survey can be made at a blind one', async () => {
    await open();
    expect(text(panel('Slave: TOWER-B'))).toContain('blind end');
    expect(text(panel('Master: TOWER-A'))).not.toContain('blind end');
  });

  it('say how the way was worked out, and what could not be seen of it', async () => {
    await open();
    expect(text(panel('Master: TOWER-A'))).toContain('What could not be seen on the way:ROUTER-7 has no command line');
    expect(text(panel('Slave: TOWER-B'))).toContain('Every step of the way could be read.');
  });

  it('say that the way did not hold when the channel was last changed', async () => {
    world.find('rl-tower').detail.reach[0].last_test = { change_id: 'ch-77', at: NOW - 9 * 86_400_000, passed: false, seen: 'TOWER-A answered nothing for 40 s' };
    await open();
    expect(text(panel('Master: TOWER-A'))).toContain('A channel change 9d ago did not bear this out: TOWER-A answered nothing for 40 s.');
  });

  it('never let the name a radio gave itself turn the page around', async () => {
    const { detail } = world.find('rl-barn');
    detail.link.ends[1].seen_as = 'cpe\u202etxt.exe';
    await open('rl-barn');
    expect(text()).not.toContain('\u202e');
    expect(text(panel('Slave: cpe\ufffdtxt.exe'))).toBeTruthy();
  });

  it('say how the radio is set, in its own words, and what of that was not read', async () => {
    const { detail } = world.find('rl-tower');
    Object.assign(detail.ends[0].radio ?? {}, { configured_width: '20\u202e', country: null, ssid: '', tx_power_dbm: null });
    Object.assign(detail.ends[1].radio ?? {}, { scan_list: '5745,default', scan_numbers: '5745', scan_opaque: 'default' });
    await open();
    const facts = (title: string) =>
      Object.fromEntries(
        [...panel(title).querySelectorAll('details dt')].map((label) => [text(label), text(label.nextElementSibling as HTMLElement)]),
      );
    expect(facts('Master: TOWER-A')).toMatchObject({
      'Network name': 'None set',
      'Set to': '5745, 20\ufffd',
      Country: 'Not read',
      Power: 'Not read',
    });
    // Only a slave looks for its master.
    expect(facts('Master: TOWER-A')).not.toHaveProperty('Looks on');
    expect(facts('Slave: TOWER-B')).toMatchObject({ 'Looks on': '5745, “default”', 'Set to': 'Not read' });
  });
});

describe('a read that was never checked against a real device', () => {
  it('is said above everything that is built on it, with what has not been checked', async () => {
    await open();
    const note = document.querySelector('[role="note"]');
    expect(note?.textContent).toContain(UNVERIFIED);
    expect(note?.textContent).toContain('the revert of a wireless radio');
    const first = panel('Master: TOWER-A');
    expect(note && note.compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('is not said of a link that has none', async () => {
    await open('rl-depot');
    expect(text()).not.toContain(UNVERIFIED);
  });
});

describe('the recommendation', () => {
  const said = () => text(panel('Recommendation'));

  it('is a sentence, with what holds it, what is assumed, and who decides', async () => {
    await open();
    expect(said()).toContain('Try 5795/40: a trial, because the evidence for it has gaps.');
    expect(said()).toContain('Evaluated 8h ago.');
    expect(said()).toContain('What the evidence lacksMeasured: 5755/40 at the master: as if every network heard were always transmitting;');
    expect(said()).toContain('Both ends seen: no survey at the slave.');
    expect(said()).toContain('Assumed, because nobody measured itOccupancy at the master.The slave end is no better than now.');
    expect(said()).toContain('5795/40: not a radar channel.');
    expect(said()).toContain('Nocturne does not change this link by itself: every change is a plan you approve in Changes.');
  });

  it('is not taken for one of the present channel when the link has moved since', async () => {
    const { detail } = world.find('rl-tower');
    await open();
    expect(said()).not.toContain('This was worked out while');
    unmount();
    Object.assign(detail.ends[0].radio ?? {}, { frequency_mhz: 5500, configured_frequency: '5500' });
    await open();
    expect(said()).toContain('This was worked out while the link was on 5755/40. It is on 5510/40 now, so none of it is about the present channel.');
  });

  it('is not the last good one when the latest evaluation failed', async () => {
    world.find('rl-tower').detail.evaluation = evaluation('rl-tower', { ok: false, error: 'no traffic was read since Tuesday' });
    await open();
    expect(said()).toContain('FailedThe last evaluation failed, so there is no recommendation.');
    expect(said()).toContain('No traffic was read since Tuesday.');
    expect(said()).not.toContain('What the evidence lacks');
    expect(controls('Move to 5795/40…')).toEqual([]);
  });

  it('is not there yet, and then says when there will be one', async () => {
    await open('rl-barn');
    expect(said()).toContain('Not evaluated yetEvery link is evaluated each day at 12:00, and whenever a survey of it is stored.');
  });

  it('is not made for a link whose evaluation is switched off, nor by a build that cannot', async () => {
    world.find('rl-barn').detail.link.policy.evaluate = false;
    await open('rl-barn');
    expect(said()).toContain('Evaluation is switched off in the settings of this link.');
    unmount();
    world.methods.delete('radio.evaluate');
    await open('rl-barn');
    expect(said()).toContain('No recommendation in this build');
    expect(controls('Evaluate now')).toEqual([]);
  });

  it('is worked out again on request, and the page shows the new one', async () => {
    await open();
    await press('Evaluate now');
    expect(world.asked('radio.evaluate')).toEqual([{ link_id: 'rl-tower' }]);
    await later(100);
    expect(document.querySelector('[data-testid="evaluated-at"]')?.textContent).toMatch(/Evaluated (just now|0s ago|now)/);
  });

  const reason = (button: HTMLElement) => document.getElementById(button.getAttribute('aria-describedby') ?? '')?.textContent;

  it('offers the move with what stops it', async () => {
    await open();
    const move = control('Move to 5795/40…') as HTMLButtonElement;
    expect(move.disabled).toBe(true);
    expect(reason(move)).toBe('A move waits for a passed test of the revert: the revert test on TOWER-A wlan1 no longer counts: the software of TOWER-A is 7.16 now, and it was tested on 7.15.3.');
    expect(controls('Add 5785 MHz to the slave’s list…')).toEqual([]);
  });

  it('is to stay where the better channel waits for the slave’s list, and then that list is what is offered', async () => {
    const { detail } = world.find('rl-tower');
    detail.evaluation = unprepared('rl-tower');
    Object.assign(detail.ends[1].radio ?? {}, { scan_numbers: '5745,5795' });
    await open();
    expect(said()).toContain('Stay on 5755/40.');
    expect(said()).toContain('No channel but the present one is a possible target.');
    expect(said()).toContain('Found on the way5795/40 would gain 0.220, and the slave does not look on 5785: prepare the slave first.');
    expect((control('Add 5785 MHz to the slave’s list…') as HTMLButtonElement).disabled).toBe(false);
    expect(controls('Move to 5795/40…')).toEqual([]);
  });

  it('has the slave made ready before the move where its list lost the channel since', async () => {
    Object.assign(world.find('rl-tower').detail.ends[1].radio ?? {}, { scan_numbers: '5745,5795' });
    await open();
    const add = control('Add 5785 MHz to the slave’s list…');
    expect(add.compareDocumentPosition(control('Move to 5795/40…')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('comes first where another channel, better still, waits for the slave’s list', async () => {
    const { detail } = world.find('rl-tower');
    detail.evaluation = evaluation('rl-tower', {
      candidates: [scored(5785), scored(5825, { gain: 0.3, not_a_target: ['the slave does not look on 5825: prepare it first'], rank: null })],
      findings: [
        { kind: 'slave_cannot_follow', text: '5835/40 would gain 0.300, and the slave does not look on 5825: prepare the slave first' },
      ],
    });
    await open();
    const [move, add] = [control('Move to 5795/40…'), control('Add 5825 MHz to the slave’s list…')];
    expect(move.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('says when it was recorded by an earlier version, and is there all the same', async () => {
    const old = evaluation('rl-tower', { why: undefined });
    for (const entry of [old.current, ...old.candidates]) {
      for (const added of ['rank', 'assumed', 'scan_cannot_tell', 'ends', 'gain'] as const) delete entry?.[added];
    }
    world.find('rl-tower').detail.evaluation = old;
    await open();
    expect(said()).toContain('Evaluated 8h ago by an earlier version of Nocturne, which recorded less of it.');
    expect(said()).toContain('Try 5795/40: a trial, because the evidence for it has gaps.');
  });

  it('is for somebody else where Nocturne cannot write the master, and no button moves it', async () => {
    const theirs = link({
      id: 'rl-theirs',
      state: 'proposal',
      master: { name: 'their-ap', mac: '48:8f:5a:00:00:31' },
      slave: { name: 'DEPOT', device_id: 'd-depot', mac: '48:8f:5a:00:00:32', radio: { frequency_mhz: 5745, scan_numbers: '5745,5785' } },
      evaluation: evaluation('rl-theirs', {
        findings: [{ kind: 'master_cannot_be_asked', text: 'Nocturne can read nothing of the master and cannot write it' }],
      }),
    });
    expect(theirs.detail.link.control).toBe('slave_only');
    world.links.push(theirs);
    await open('rl-theirs');
    expect(said()).toContain('For whoever controls the master: try 5795/40. Nocturne cannot write that radio.');
    expect(text()).toContain('A better channel was found, for whoever controls the master to set. Nocturne cannot write the master');
    expect(controls('Move to 5795/40…')).toEqual([]);
    expect(controls('Move to another channel…')).toEqual([]);
  });

  it('is there for an evaluation that could score nothing', async () => {
    world.find('rl-tower').detail.evaluation = evaluation('rl-tower', {
      need: null,
      current: null,
      achieved: null,
      candidates: [],
      best: null,
      gain: null,
      decision: 'stay',
      why: 'the need cannot be formed: the committed downlink figure is not a finite number of zero or more',
      held_by: [],
    });
    await open();
    expect(said()).toContain('Stay on the present channel.');
    expect(said()).toContain('The need cannot be formed: the committed downlink figure is not a finite number of zero or more.');
    expect(said()).toContain('What the link must carryIt could not be worked out, so no channel was scored.');
    expect(said()).not.toContain('Radar');
  });
});

describe('a link that is held', () => {
  it('says why, where a person looks first', async () => {
    await open('rl-school');
    expect(text()).toContain('Held: nothing is done with this linkMAST-2 chooses its own channel, so Nocturne watches this link and does not move it.');
    // A person's word changes nothing about that.
    expect(controls('Accept the link')).toEqual([]);
  });

  /** Its master was once seen with a second station. */
  const seenWithMore = () => {
    const { detail } = world.find('rl-school');
    detail.link.held_by = [SEEN_WITH_MORE];
    detail.link.pairing.seen_many_at = NOW - 86_400_000;
    return detail;
  };

  it('since its master was seen with more than one station is accepted by a person, and then it is not held', async () => {
    seenWithMore();
    await open('rl-school');
    expect(text()).toContain('Held: nothing is done with this link');
    await press('Accept the link');
    // Nothing but that somebody has looked at it.
    expect(world.asked('radio.link.save')).toEqual([{ id: 'rl-school' }]);
    expect(text()).not.toContain('Held: nothing is done with this link');
  });

  it('cannot be accepted while its master serves several: that is no link, whoever says so', async () => {
    const detail = seenWithMore();
    detail.ends[0].radio!.peers = 3;
    await open('rl-school');
    expect(controls('Accept the link')).toEqual([]);
  });

  it('is accepted once a later count is of one, also where only the radios were read again and not their peers', async () => {
    const detail = seenWithMore();
    detail.ends[0].peers_read_at = NOW - 2 * 86_400_000;
    await open('rl-school');
    expect(controls('Accept the link')).toHaveLength(1);
  });

  it('cannot be accepted either when the radio gives no count and the latest read is the one with several', async () => {
    const detail = seenWithMore();
    detail.ends[0].radio!.peers = null;
    detail.link.pairing.seen_many_at = detail.ends[0].peers_read_at ?? detail.ends[0].read_at;
    await open('rl-school');
    expect(text()).toContain('Held: nothing is done with this link');
    expect(controls('Accept the link')).toEqual([]);
  });
});

describe('the charts', () => {
  it('are of the signal, the noise ratio, the quality, the rates and the frequency, with every move marked', async () => {
    await open();
    expect([...drawn.keys()]).toEqual(['Signal', 'Signal-to-noise', 'Quality', 'Rate in use', 'Frequency']);
    for (const { marks } of drawn.values()) {
      // The read that found the link is no move.
      expect(marks?.map((mark) => mark.label)).toEqual(['to 5755/40', 'to 5805/40']);
    }
    expect(drawn.get('Signal')?.lines.map((line) => line.label)).toEqual(['TOWER-A', 'TOWER-B']);
  });

  it('that are not there are named, with the reason', async () => {
    const { detail } = world.find('rl-tower');
    for (const end of detail.ends) end.not_available = ['quality'];
    await open();
    expect(drawn.has('Quality')).toBe(false);
    expect(text(panel('History of the signal'))).toContain('Not charted: quality (no such figure on wireless');
  });

  it('say so when nothing is recorded, instead of being empty', async () => {
    world.overrides['metrics.series'] = () => [];
    await open();
    expect(text(panel('History of the signal'))).toContain('Nothing is recorded of this link yet');
  });

  const refuse = (wanted: (device: unknown) => boolean) => {
    world.overrides['metrics.series'] = (params) => {
      if (wanted(params['device_id'])) throw new Refusal('internal', 'the store is busy');
      // What the world itself would say.
      const { ['metrics.series']: mine, ...others } = world.overrides;
      world.overrides = others;
      const answer = world.reply('metrics.series', params);
      world.overrides = { ...others, 'metrics.series': mine! };
      return answer;
    };
  };

  it('say that one end’s records could not be read, and claim nothing of what it has', async () => {
    refuse((device) => device === 'd-tower-b');
    await open();
    const history = panel('History of the signal');
    // The slave's signal is still drawn, from what the master is told of it.
    expect(drawn.get('Signal')?.lines.map((line) => line.label)).toEqual(['TOWER-A', 'TOWER-B (reported)']);
    expect(text(history)).toContain('What TOWER-B recorded could not be read (the store is busy).');
    expect(text(history)).toContain('TOWER-B (reported): what TOWER-A records of it.');
    expect(text(history)).not.toContain('no such series');
    delete world.overrides['metrics.series'];
    await press('Try again', history);
    expect(text(history)).not.toContain('could not be read');
    expect(drawn.get('Signal')?.lines.map((line) => line.label)).toEqual(['TOWER-A', 'TOWER-B']);
  });

  it('do not say that nothing is recorded of a figure which the end that was not read may have', async () => {
    refuse((device) => device === 'd-tower-a');
    // The slave has its frequency and no more: every other chart hangs on the master.
    const { detail } = world.find('rl-tower');
    detail.ends[1].peer = null;
    await open();
    const history = text(panel('History of the signal'));
    expect([...drawn.keys()]).toEqual(['Frequency']);
    expect(history).toContain('signal (what was recorded of it could not be read)');
    expect(history).not.toContain('nothing recorded yet');
  });

  it('are read again when one of the two radios was, and not for another', async () => {
    await open();
    const reads = () => world.asked('metrics.series').length;
    const before = reads();
    emit('monitor.radio.updated', { device_id: 'd-gate' });
    await later(3_000);
    expect(reads()).toBe(before);
    emit('monitor.radio.updated', { device_id: 'd-tower-b' });
    await later(3_000);
    expect(reads()).toBeGreaterThan(before);
  });
});

describe('the evidence', () => {
  it('says for each end how many hours of the week were read, and that the others are not known', async () => {
    await open();
    const readout = document.querySelector('[data-testid="week-readout"]')?.textContent ?? '';
    expect(readout).toMatch(/TOWER-A: \d+ of 168 hours read on this channel, .*7 with nothing recorded\./);
    expect(readout).toMatch(/TOWER-B: \d+ of 168 hours read on this channel, .*33 with nothing recorded\./);
  });

  it('does not mark an hour as surveyed in which a survey failed, and tells that it did', async () => {
    const stored = world.find('rl-tower');
    const failed = { ok: false, error: 'no answer', started_at: NOW - 3_600_000 };
    stored.surveys = [survey('sv-f', 'rl-tower', failed)];
    await open();
    const marked = () => document.querySelectorAll('[data-hour][data-survey]').length;
    expect(marked()).toBe(0);
    const hour = document.querySelector('[data-hour="166"]');
    await act(async () => hour?.dispatchEvent(new PointerEvent('pointermove', { bubbles: true })) as never);
    const readout = () => document.querySelector('[data-testid="week-readout"]')?.textContent ?? '';
    expect(readout()).toContain('a survey failed at 19:17');
    expect(readout()).not.toContain('surveyed at');

    // Tried again within the hour, and it worked: that is what the hour is marked for.
    unmount();
    stored.surveys = [survey('sv-g', 'rl-tower', { started_at: NOW - 3_500_000 }), survey('sv-f', 'rl-tower', failed)];
    await open();
    expect(marked()).toBe(1);
  });

  it('keeps the week it had when it could not be read again, and says how old it is', async () => {
    await open();
    world.overrides['metrics.query_many'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    emit('monitor.radio.updated', { device_id: 'd-tower-a' });
    await later(10_000);
    expect(text(panel('Evidence'))).toMatch(/Which hours were read could not be read again \(the store is busy\)\. What is shown is from /);
    expect(document.querySelector('[data-testid="week-readout"]')?.textContent).toContain('of 168 hours read on this channel');
    delete world.overrides['metrics.query_many'];
    await press('Try again', panel('Evidence'));
    expect(text(panel('Evidence'))).not.toContain('Which hours were read');
  });

  it('lists the surveys with their hours, what they measured and what they covered; a failed one has its reason', async () => {
    await open();
    const [latest, failed] = rowsOf('Surveys of this link');
    expect(latest?.slice(1, 6)).toEqual(['TOWER-A', 'Busy hours', 'Networks', '4 channels', '14s']);
    expect(failed?.slice(1)).toEqual([
      'TOWER-A',
      'Not worked out',
      'Networks',
      'Coverage not known',
      'Could not be measured',
      'Failed: TOWER-A did not answer inside the time the scan was given.',
    ]);
  });

  it('says of an end that was never surveyed that nobody knows, and why it cannot be', async () => {
    await open();
    expect(text(panel('Evidence'))).toContain(
      'TOWER-B was never surveyed. What is on other channels there is unknown, which is not the same as quiet. TOWER-B is reached through its own link.',
    );
  });

  it('does not say never of an end when only the latest surveys were asked for', async () => {
    world.overrides['radio.surveys'] = () => ({ rows: world.find('rl-tower').surveys, next_cursor: 'older' });
    await open();
    expect(text(panel('Evidence'))).toContain('Only the latest 2 are shown.');
    expect(text(panel('Evidence'))).toContain('None of the latest 2 surveys is of TOWER-B.');
    expect(text(panel('Evidence'))).not.toContain('was never surveyed');
  });

  it('keeps the surveys it had when they could not be read again, and says how old they are', async () => {
    await open();
    world.overrides['radio.surveys'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    emit('radio.survey.stored', { link_id: 'rl-tower', survey_id: 'sv-9', ok: true });
    await later(3_000);
    expect(rowsOf('Surveys of this link')).toHaveLength(2);
    expect(text(panel('Evidence'))).toMatch(/The surveys could not be read again \(the store is busy\)\. What is shown is from /);
  });

  it.each([
    ['its networks are missing from it', { rows: [{ ...survey('sv-1', 'rl-tower'), networks: undefined }], next_cursor: null }],
    ['it is not in it at all', { rows: [], next_cursor: null }],
  ])('does not say that a survey heard nothing when %s: the answer is short, not the air quiet', async (_, answer) => {
    await open();
    world.overrides['radio.surveys'] = () => answer;
    await press(rowsOf('Surveys of this link')[0]?.[0] ?? '');
    expect(text()).toContain('What this survey heard is not in the answer, so it is not known here.');
    expect(text()).not.toMatch(/No network was decoded|Nothing was decoded/);
  });

  it('says that a survey decoded nothing where that is what it answered', async () => {
    await open();
    world.overrides['radio.surveys'] = () => ({ rows: [{ ...survey('sv-1', 'rl-tower'), networks: [] }], next_cursor: null });
    await press(rowsOf('Surveys of this link')[0]?.[0] ?? '');
    expect(text()).toContain('No network was decoded. Nothing was decoded on 5745, 5765, 5785, 5795 MHz.');
  });

  it('shows a transmitter that was heard twice on one frequency twice', async () => {
    const [once] = survey('sv-1', 'rl-tower').networks ?? [];
    await open();
    world.overrides['radio.surveys'] = () => ({ rows: [{ ...survey('sv-1', 'rl-tower'), networks: [once, { ...once, signal_dbm: -60 }] }], next_cursor: null });
    const complaints = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    await press(rowsOf('Surveys of this link')[0]?.[0] ?? '');
    expect(rowsOf('Networks this survey decoded')).toHaveLength(2);
    expect(complaints.mock.calls.flat().join(' ')).not.toContain('same key');
    complaints.mockRestore();
  });

  it('opens a survey, and does not call a channel quiet on which nothing was decoded', async () => {
    await open();
    await press(rowsOf('Surveys of this link')[0]?.[0] ?? '');
    expect(world.asked('radio.surveys').at(-1)).toEqual({ id: 'sv-1' });
    // Strongest first; a name from the air cannot turn the row around; one of the networks is the person's own.
    expect(rowsOf('Networks this survey decoded').map((cells) => cells.slice(0, 3))).toEqual([
      ['5765/20', expect.stringMatching(/52\sdBm/), 'nr-sector · SECTOR-1yours'],
      ['5775/40', expect.stringMatching(/66\sdBm/), 'free\ufffdwifi'],
      ['5745/20', expect.stringMatching(/78\sdBm/), 'Harbour WISP 3 · hw-sector-3'],
    ]);
    // 5785 is under the wide network at 5775, so only 5795 heard nothing.
    expect(text()).toContain('Nothing was decoded on 5795 MHz. That is not the same as quiet');
    expect(text()).toContain('Left outThis link’s own other end (48:8f:5a:00:00:02)');
  });
});

describe('the ladder', () => {
  const rungs = () => [...panel('What has been shown to work').querySelectorAll('ol > li')].map((entry) => text(entry as HTMLElement));

  it('says which steps are done and what the next one needs', async () => {
    await open();
    expect(rungs()).toHaveLength(4);
    expect(rungs()[0]).toMatch(/^Observedone/);
    expect(rungs()[2]).toMatch(/^Test the revertnext/);
    expect(rungs()[2]).toContain('The revert test on TOWER-A wlan1 no longer counts: the software of TOWER-A is 7.16 now, and it was tested on 7.15.3.');
    expect(rungs()[3]).toMatch(/^Supervised movesnot yet/);
    expect(rungs()[3]).toContain('There is no step after this one: nothing is changed without a person.');
  });

  it('keeps a proof that no longer counts, and says why it does not', async () => {
    await open();
    expect(rungs()[2]).toContain('No longer counts: the software of TOWER-A is 7.16 now, and it was tested on 7.15.3.');
  });

  it('does not let half a test read like a whole one', async () => {
    world.find('rl-tower').detail.proofs = [
      proof('half', { stages: { frame: true, real_line: false } }),
      proof('lent', { stages: { frame: true, real_line: false }, real_line_from: 'pr-9' }),
    ];
    await open();
    expect(rungs()[2]).toContain('so this is half a proof');
    expect(rungs()[2]).toContain('it was seen to work on another radio of the same role and software');
  });

  it('does not let a test whose order never ran as it should read like a passed one', async () => {
    world.find('rl-tower').detail.proofs = [proof('failed', { stages: { frame: false, real_line: false }, valid: false, invalid_because: null })];
    await open();
    expect(rungs()[2]).toContain('The order did not run as it should.');
    expect(rungs()[2]).not.toContain('The order ran on time');
  });

  it('does not hold a move back for a survey that was never made: surveys inform and gate nothing', async () => {
    world.find('rl-tower').detail.ladder = ladder(null, 'neither end has been surveyed', 'the revert has not been tested on TOWER-A', 'the revert has to be tested first');
    await open();
    expect(rungs()[1]).toMatch(/^Surveynot yet/);
    expect(rungs()[2]).toMatch(/^Test the revertnext/);
  });
});

describe('the history of moves', () => {
  it('has what was predicted against what came of it, and claims nothing for a move that was not planned here', async () => {
    await open();
    expect(rowsOf('Moves of this link')).toEqual([
      ['13h ago', '5805/40 to 5755/40', expect.stringContaining('outside Nocturne'), 'Not planned here', 'Not planned here', ''],
      ['9d ago', '5755/40 to 5805/40', expect.stringMatching(/^a change approved in Nocturne/), '+18%', '+11%', 'held up over 48 hours'],
      ['1mo ago', 'First seen on 5755/40', '', '', '', ''],
    ]);
    expect(text(panel('Moves'))).toContain('A gain is a share of the link’s need, or of its top rate where that is not known.');
  });

  it('says that there are older ones, and shows them on request', async () => {
    const shown = world.find('rl-tower');
    shown.moves = Array.from({ length: 205 }, (_, index) => ({ at: NOW - (index + 1) * 60_000, from: channel(5755), to: channel(5805), by: 'unknown' as const }));
    await open();
    expect(text(panel('Moves'))).toContain('The latest 200 are shown.');
    await press('Show older moves', panel('Moves'));
    expect(world.asked('radio.history')).toHaveLength(2);
    expect(text(panel('Moves'))).not.toContain('are shown.');
    expect(controls('Show older moves')).toEqual([]);
  });

  it('keeps what it had when it could not be read again, and says so', async () => {
    await open();
    world.overrides['radio.history'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    emit('radio.moved', { link_id: 'rl-tower' });
    await later(3_000);
    expect(rowsOf('Moves of this link')).toHaveLength(3);
    expect(text(panel('Moves'))).toContain('The history could not be read again (the store is busy).');
  });

  it('explains no figure where there is none', async () => {
    await open('rl-school');
    expect(text(panel('Moves'))).not.toContain('A gain is');
  });
});

describe('a page that cannot be brought up to date', () => {
  it('says that the link is gone when it was deleted, also while the page is open', async () => {
    await open();
    world.links = world.links.filter((entry) => entry.detail.link.id !== 'rl-tower');
    emit('radio.link.changed', { id: 'rl-tower' });
    await later(3_000);
    expect(text()).toContain('This link is no longer there');
    expect(text()).not.toContain('Recommendation');
    await press('Show every link');
    expect(back).toHaveBeenCalledOnce();
  });

  it('says why it could not be read, and is read again on request', async () => {
    world.overrides['radio.link.get'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    await open();
    expect(text()).toContain('This link could not be readthe store is busy');
    delete world.overrides['radio.link.get'];
    await press('Try again');
    expect(text(panel('Master: TOWER-A'))).toBeTruthy();
  });

  it('keeps what it had, and says from when it is', async () => {
    await open();
    world.overrides['radio.link.get'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    await later(5 * 60_000);
    expect(text()).toMatch(/This page could not be brought up to date \(the store is busy\)\. What it shows is from 5m ago\./);
    expect(text(panel('Master: TOWER-A'))).toBeTruthy();
  });

  it('says what could not be asked, for that is not known here', async () => {
    world.find('rl-tower').detail.gaps = ['the ladder: this build has no change engine'];
    await open();
    expect(text()).toContain('What could not be asked, and is therefore not known here:The ladder: this build has no change engine.');
  });
});

describe('what stands beside the link and could not be read', () => {
  const refuse = (method: string) => {
    world.overrides[method] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
  };

  it('is said of the reverts that may still be armed: none shown is not none left', async () => {
    world.ledger = [
      { device_id: 'd-tower-b', mac: '48:8f:5a:00:00:02', name: 'nocturne-guard-7f3a', change_id: 'ch-70', restores: [], armed_at: NOW - 86_400_000, due_at: NOW - 86_000_000, open: true },
    ];
    refuse('changes.guards');
    await open();
    expect(text()).toContain('Whether a revert was left armed on one of these radios could not be read (the store is busy).');
    expect(controls('Remove the leftover revert…')).toEqual([]);
    delete world.overrides['changes.guards'];
    await press('Try again');
    expect(text()).not.toContain('Whether a revert was left armed');
    expect(controls('Remove the leftover revert…')).toHaveLength(1);
  });

  it('is said of the moves back that may be waiting', async () => {
    refuse('radio.status');
    await open();
    expect(text()).toContain('Whether a move back was planned, and waits for you in Changes, could not be read (the store is busy).');
    expect(text(panel('Master: TOWER-A'))).toBeTruthy();
  });

  it('is nothing where everything was read', async () => {
    await open();
    expect(text()).not.toMatch(/Whether a (revert|move back)/);
  });
});

describe('a build that plans nothing', () => {
  it('says so once, and shows no button that would fail', async () => {
    for (const method of ['radio.survey.request', 'radio.retune.propose', 'radio.prepare.propose', 'radio.drill.propose', 'radio.guard.remove.propose']) {
      world.methods.delete(method);
    }
    await open();
    expect(text()).toContain('has no way to plan a change of a radio link');
    expect(text()).not.toContain('every change is a plan you approve');
    for (const name of ['Survey this end…', 'Test the revert…', 'Add to the slave’s list…', 'Move to another channel…']) {
      expect(controls(name)).toEqual([]);
    }
    expect([...world.unknown]).toEqual([]);
    // What could be written, and an end that cannot be surveyed, matter to whoever can ask.
    expect(text()).not.toContain('read and write');
    expect(text(panel('Slave: TOWER-B'))).not.toContain('blind end');
  });

  it('calls no step the next one where no step can be asked for', async () => {
    for (const method of ['radio.survey.request', 'radio.retune.propose', 'radio.prepare.propose', 'radio.drill.propose', 'radio.guard.remove.propose']) {
      world.methods.delete(method);
    }
    world.find('rl-tower').detail.proofs = [];
    await open();
    expect(text()).not.toContain('What has been shown to work');
  });
});

describe('a build with a part of the feature missing', () => {
  it('says that it takes no surveys, and does not ask for them', async () => {
    world.methods.delete('radio.surveys');
    await open();
    expect(text(panel('Evidence'))).toContain('This copy of Nocturne takes no surveys.');
    // Not that they failed, nor that these two ends have none: nobody here can know.
    expect(text(panel('Evidence'))).not.toMatch(/could not be read|was never surveyed/);
    emit('radio.survey.stored', { link_id: 'rl-tower', survey_id: 's9', ok: true });
    await later(3_000);
    expect([...world.unknown]).toEqual([]);
  });

  it('does not say how the way to a radio was worked out where nobody works one out', async () => {
    await open();
    expect(text(panel('Slave: TOWER-B'))).toContain('How that was worked out');
    unmount();
    world.methods.delete('changes.reach');
    await open();
    expect(text(panel('Slave: TOWER-B'))).not.toContain('How that was worked out');
    expect(text(panel('Slave: TOWER-B'))).not.toContain('From what the devices said');
  });

  it('promises no history where nothing records one', async () => {
    world.methods.delete('monitor.radio');
    world.overrides['metrics.series'] = () => [];
    await open();
    expect(text(panel('History of the signal'))).toContain('This copy of Nocturne records no radio figures');
    expect(text(panel('History of the signal'))).not.toContain('The charts fill');
    // Not that no hour was read: nobody kept the hours.
    expect(text(panel('Evidence'))).toContain('keeps no record of the hours in which a radio was read');
    expect(text(panel('Evidence'))).not.toMatch(/of 168 hours/);
    expect([...world.unknown]).toEqual([]);
  });
});

describe('a pair that a person made', () => {
  const marked = () => [...document.querySelectorAll('[title]')].some((entry) => entry.textContent === 'one end only');

  it('is seen from one end only for as long as nothing was read from the other', async () => {
    const { detail } = world.find('rl-tower');
    detail.link.pairing.confidence = 'manual';
    Object.assign(detail.ends[1], { radio: null, peer: null });
    await open();
    expect(marked()).toBe(true);
  });

  it('is of two ends once both were read', async () => {
    world.find('rl-tower').detail.link.pairing.confidence = 'manual';
    await open();
    expect(marked()).toBe(false);
  });
});

describe('two radios that nothing here can read', () => {
  const pairedByHand = () => {
    world.typesRead = false;
    const { detail } = world.find('rl-tower');
    detail.link.pairing.confidence = 'manual';
    detail.link.state = 'observing';
    for (const end of detail.ends) {
      Object.assign(end, { radio: null, peer: null, read_at: null, peers_read_at: null, read_error: null });
      end.end.manageable = 'read_only';
    }
    return detail;
  };

  it('are not said to have been read, by one end or at all, and no reading is offered that would be refused', async () => {
    pairedByHand();
    await open();
    expect(text()).toContain('This version of Nocturne cannot read radios yet, so nothing is known of a link but what was entered by hand.');
    expect(text()).toContain('neither end read');
    expect(text()).not.toContain('one end only');
    expect(text()).not.toContain('Read and recorded');
    expect(controls('Read again…')).toEqual([]);
  });

  it('say that neither was read also where one could be, and there it is offered', async () => {
    pairedByHand();
    world.typesRead = true;
    await open();
    expect(text()).toContain('Nothing has been read from either end');
    expect(text()).not.toContain('cannot read radios yet');
    expect(controls('Read again…')).toHaveLength(1);
  });

  it('are not warned of as not writable where nothing can be written at all', async () => {
    pairedByHand();
    await open();
    expect(text(panel('Slave: TOWER-B'))).toContain('Not writable');
    unmount();
    world.methods.delete('changes.reach');
    for (const method of [...world.methods].filter((it) => /^radio\..*(request|propose)$/.test(it))) world.methods.delete(method);
    await open();
    expect(text(panel('Slave: TOWER-B'))).not.toContain('Not writable');
  });

  it('are shown as they were read before, where the type that read them was taken away', async () => {
    world.typesRead = false;
    await open();
    expect(text()).toContain('No device type here reads radios any more, so nothing is added to what was read.');
    expect(text()).not.toContain('neither end read');
    expect(controls('Read again…')).toEqual([]);
  });
});

describe('reading the two radios again', () => {
  const button = () => control('Read again…');
  const said = () => useToasts.getState().toasts.map(({ tone, title, description }) => [tone, title, description]);
  /** The job ends as the backend ends it: it is stored, and then said. */
  const end = async (outcome: Partial<Job>) => {
    world.reading = { ...world.reading!, state: 'succeeded', finished_at: Date.now(), ...outcome };
    emit('jobs.changed', { ...world.reading, result: undefined });
    await later(200);
  };

  beforeEach(async () => {
    useToasts.setState({ toasts: [], history: [], unread: 0 });
    await open();
    await press('Read again…');
    await press('Read now');
  });

  it('keeps its button busy until the reading has ended, and then shows what was read', async () => {
    expect(world.asked('radio.links.refresh')).toEqual([{ device_ids: ['d-tower-a', 'd-tower-b'] }]);
    expect(button().getAttribute('aria-busy')).toBe('true');
    // A job says how far it is, and that is not its end.
    world.reading!.done = 1;
    emit('jobs.changed', world.reading);
    await later(1_000);
    expect(button().getAttribute('aria-busy')).toBe('true');
    // Where it can be cancelled, and where what it met is written down.
    expect(control('Reading… 1 of 2 devices done').getAttribute('href')).toBe('/ops/jobs?job=job-1');

    world.find('rl-tower').detail.ends[1].peer!.signal_dbm = -71;
    await end({ result: { asked: 2, failed: [], made: [] } });
    expect(button().getAttribute('aria-busy')).toBeNull();
    expect(text()).not.toContain('Reading…');
    expect(text(panel('Slave: TOWER-B'))).toMatch(/Signal it receives−71\sdBm/);
    expect(said()).toEqual([['success', 'The radios were read again', undefined]]);
  });

  it('says what could not be read, on the page and as a message', async () => {
    const why = 'the session to TOWER-B timed out after 10 s';
    // Nothing but the end of the job tells of a read that failed.
    world.find('rl-tower').detail.ends[1].read_error = why;
    await end({ result: { asked: 2, failed: [{ device_id: 'd-tower-b', name: 'TOWER-B', error: why }], made: [] } });
    expect(text(panel('Slave: TOWER-B'))).toContain(`Not read at the latest attempt: ${why}.`);
    // The reason names the device itself, so the message does not name it twice.
    expect(said()).toEqual([['warning', '1 device could not be read', why]]);
  });

  it('names the device where the reason does not, and says how many there are', async () => {
    const failed = [
      { device_id: 'd-tower-a', name: 'TOWER-A', error: 'the session timed out after 10 s' },
      { device_id: 'd-tower-b', name: 'TOWER-B', error: 'no route to it' },
    ];
    await end({ result: { asked: 2, failed, made: [] } });
    const first = 'The first: TOWER-A: the session timed out after 10 s';
    expect(said()).toEqual([['warning', '2 devices could not be read', first]]);
    // A reading that worked for none is a job that failed, which says how many and not why.
    await press('Read again…');
    await press('Read now');
    await end({ state: 'failed', error: 'all 2 failed', result: { asked: 2, failed, made: [] } });
    expect(said().at(-1)).toEqual(['error', 'The radios could not be read again', first]);
  });

  it('says which of them was not asked, and why', async () => {
    const skipped = [{ device_id: 'd-tower-b', name: 'TOWER-B', why: 'it has no command line to ask it on' }];
    await end({ result: { asked: 1, failed: [], incomplete: [], skipped, made: [] } });
    expect(said()).toEqual([
      ['success', 'The radios were read again', '1 device was not asked. TOWER-B: it has no command line to ask it on'],
    ]);
  });

  it('is no success when rows of an answer had to be left out', async () => {
    const incomplete = [{ device_id: 'd-tower-b', name: 'TOWER-B', error: 'what is registered on them: 2 lines could not be read' }];
    await end({ result: { asked: 2, failed: [], incomplete, made: [] } });
    expect(said()).toEqual([
      ['warning', '1 device could be read only in part', 'TOWER-B: what is registered on them: 2 lines could not be read'],
    ]);
  });

  it('says why when nothing was read, and that it was cancelled', async () => {
    await end({ state: 'failed', error: 'the radios were not read: the vault is locked' });
    expect(said()).toEqual([['error', 'The radios could not be read again', 'the radios were not read: the vault is locked']]);
    await press('Read again…');
    await press('Read now');
    await end({ state: 'cancelled' });
    expect(said().at(-1)).toEqual(['info', 'Reading the radios was cancelled', undefined]);
    expect(button().getAttribute('aria-busy')).toBeNull();
  });

  it('does not stay busy over a job that nobody knows any more', async () => {
    world.reading = null;
    emit('jobs.changed', {});
    await later(5_000);
    expect(button().getAttribute('aria-busy')).toBeNull();
    expect(said()).toEqual([]);
  });
});

describe('what a person says about the link', () => {
  it('is deleted only after a question that says what is forgotten and what is not touched', async () => {
    await open();
    await press('More');
    await press('Delete the link…');
    expect(text()).toContain('The radios are not touched. The two are not paired again by themselves');
    expect(world.asked('radio.link.delete')).toEqual([]);
    await press('Delete the link');
    expect(world.asked('radio.link.delete')).toEqual([{ id: 'rl-tower' }]);
    expect(back).toHaveBeenCalledOnce();
  });

  /** A deletion that everybody hears of before whoever asked for it is answered. */
  const newsFirst = (answer: () => null) => {
    world.overrides['radio.link.delete'] = async () => {
      world.links = world.links.filter((entry) => entry.detail.link.id !== 'rl-tower');
      emit('radio.link.changed', { id: 'rl-tower' });
      await new Promise((done) => setTimeout(done, 5_000));
      return answer();
    };
  };

  it('is deleted for whoever deletes it without the words for somebody who finds it gone', async () => {
    newsFirst(() => null);
    await open();
    await press('More');
    await press('Delete the link…');
    await press('Delete the link');
    await later(4_000);
    expect(world.asked('radio.link.get').length).toBeGreaterThan(1);
    expect(text()).not.toContain('This link is no longer there');
    expect(text()).not.toContain('could not be brought up to date');
    expect(back).not.toHaveBeenCalled();
    await later(2_000);
    expect(back).toHaveBeenCalledOnce();
    expect(text()).not.toContain('This link is no longer there');
  });

  it('is gone all the same when somebody else was faster in deleting it', async () => {
    newsFirst(() => {
      throw new Refusal('not_found', 'there is no radio link rl-tower');
    });
    await open();
    await press('More');
    await press('Delete the link…');
    await press('Delete the link');
    await later(6_000);
    expect(back).not.toHaveBeenCalled();
    expect(text()).toContain('This link is no longer there');
  });

  it('is not deleted under a change that is being applied, and the menu says why', async () => {
    world.find('rl-tower').detail.link.state = 'executing';
    await open();
    await press('More');
    expect(control('Not deleted while a change of it runs').getAttribute('aria-disabled')).toBe('true');
    expect(controls('Delete the link…')).toEqual([]);
  });

  it('is saved with an emptied rate as none, so that the old one does not stay', async () => {
    world.find('rl-tower').detail.link.policy = { committed_down_bps: 40_000_000, committed_up_bps: 10_000_000, exclude_mhz: [[5600, 5650]], evaluate: true };
    await open();
    await press('Settings…');
    await fill('TOWER-A to TOWER-B', '');
    await press('Save');
    expect(world.asked('radio.link.save')).toEqual([
      {
        id: 'rl-tower',
        sync_group: null,
        policy: { committed_down_bps: null, committed_up_bps: 10_000_000, exclude_mhz: [[5600, 5650]], evaluate: true },
      },
    ]);
    expect(where()).toBe('/monitoring/radio?link=rl-tower');
  });

  it('is not given its own name to keep: that is made of its two ends, and comes back when a name is taken away', async () => {
    const save = async (name: string) => {
      await press('Settings…');
      await fill('Name', name);
      await press('Save');
      return world.asked('radio.link.save').at(-1);
    };
    await open();
    expect(await save('TOWER-A – TOWER-B')).not.toHaveProperty('name');
    expect(await save(' over the lake ')).toMatchObject({ name: 'over the lake' });
    expect(text(document.querySelector('h1, h2') as HTMLElement)).toBe('over the lake');
    expect(await save('')).toMatchObject({ name: '' });
    expect(text(document.querySelector('h1, h2') as HTMLElement)).toBe('TOWER-A – TOWER-B');
  });
});
