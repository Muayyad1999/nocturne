// @vitest-environment happy-dom
/**
 * The requests of a link's page: what is said before anything is asked for,
 * and what is sent.
 *
 * None of them changes a radio. Each makes a change that is planned and
 * approved in Changes, so what matters here is that the person is told what
 * it costs, that the right thing is asked for, and that a request that cannot
 * be made says why beside its button.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LedgerGuard, LinkDetail } from '@/api/types/radio';
import {
  channel,
  evaluation,
  ladder,
  link,
  NOW,
  proof,
  Refusal,
  survey,
  unprepared,
  type RadioWorld,
} from '../../../../tests/support/radio';
import { newWorld } from '../../../../tests/support/radioClient';
import { control, field, fill, later, mount, press, text, unmount, where } from '../../../../tests/support/radioScreen';
import { RadioLinkPage } from '.';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);
vi.mock('../MetricChart', () => ({ MetricChart: () => null }));

let world: RadioWorld;
let detail: LinkDetail;

/** A link of two ends reached directly, both tested: everything may be asked of it. */
beforeEach(() => {
  world = newWorld();
  const hill = link({
    id: 'rl-hill',
    master: { name: 'HILL-1', device_id: 'd-tower-a', mac: '48:8f:5a:00:00:11' },
    slave: { name: 'HILL-2', device_id: 'd-tower-b', mac: '48:8f:5a:00:00:12' },
    evaluation: evaluation('rl-hill'),
    ladder: ladder(null, null, null, 'no move has been made through Nocturne'),
    proofs: [proof('p1'), proof('p2', { device_id: 'd-tower-b', role: 'slave' })],
    surveys: [survey('sv-9', 'rl-hill')],
    moves: [{ at: NOW - 86_400_000, from: channel(5765), to: channel(5745), by: 'person', change_id: 'ch-70' }],
  });
  world.links = [hill];
  detail = hill.detail;
});
afterEach(unmount);

const open = () => mount(<RadioLinkPage id="rl-hill" onBack={() => {}} />, '/monitoring/radio?link=rl-hill');
const dialog = () => {
  const found = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!found) throw new Error('no question is open');
  return found;
};
/** Both ends have a button of the same name: this is the one of that end. */
const at = (end: 'Master' | 'Slave') => {
  const heading = [...document.querySelectorAll('h3')].find((entry) => entry.textContent?.startsWith(`${end}:`));
  return heading?.closest('section') as HTMLElement;
};
const plan = () => control('Make the plan', dialog()) as HTMLButtonElement;

describe('a survey', () => {
  it('states the outage before it is asked for, as it was measured last', async () => {
    await open();
    await press('Survey this end…', at('Master'));
    expect(text(dialog())).toContain('The link goes down while TOWER-A listens, and no revert can cut that short.');
    expect(text(dialog())).toContain('The last survey of this end took the link down for 14s (22h ago).');
    expect(world.asked('radio.survey.request')).toEqual([]);

    await press('Make the plan');
    expect(world.asked('radio.survey.request')).toEqual([{ link_id: 'rl-hill', end: 'master' }]);
    expect(where()).toBe('/changes/ch-new');
  });

  it('says that the outage was never measured where it was not, and gives no figure', async () => {
    await open();
    await press('Survey this end…', at('Slave'));
    expect(text(dialog())).toContain('How long has not been measured at this end.');
    // `default` is a name on the list, and nobody here knows which frequencies it stands for.
    expect(text(dialog())).toContain('It hears what is on 5745, 5795 MHz and on what its list calls default');
  });

  it('cannot be asked of an end that is not reached directly, and says why beside the button', async () => {
    detail.reach[1].reach = 'through_link';
    await open();
    const button = control('Survey this end…', at('Slave')) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(document.getElementById(button.getAttribute('aria-describedby') ?? '')?.textContent).toContain(
      'TOWER-B is reached through its own link. A survey takes the link down, and if that radio did not return, nothing could bring it back: this is a blind end.',
    );
  });
});

describe('a test of the revert', () => {
  it('says that the link may drop, and is asked for at the end whose button was pressed', async () => {
    await open();
    await press('Test the revert…', at('Slave'));
    expect(text(dialog())).toContain('Test the revert on TOWER-B?');
    expect(text(dialog())).toContain('The link may drop for a moment');
    await press('Make the plan');
    expect(world.asked('radio.drill.propose')).toEqual([{ link_id: 'rl-hill', end: 'slave' }]);
  });
});

describe('adding to the slave’s list', () => {
  beforeEach(() => {
    detail.evaluation = unprepared('rl-hill');
  });

  it('offers the frequency a better channel waits for, and says that nothing is ever taken off', async () => {
    await open();
    await press('Add to the slave’s list…');
    expect(text(dialog())).toContain('TOWER-B looks for its master on 5745, 5795, “default” (MHz).');
    expect(text(dialog())).toContain('Nocturne adds to this list and never removes from it.');
    // More comes on the list than was typed: a survey hears only what the list walks.
    expect(text(dialog())).toContain('The link is 40 MHz wide, so the plan adds the other parts of each channel as well');
    // 5500 is not on the list either, but it is a radar channel: preparing for it would be for nothing.
    expect(control('Add 5785 MHz', dialog()).parentElement?.querySelectorAll('button')).toHaveLength(1);
    expect(plan().disabled).toBe(true);
    await press('Add 5785 MHz');
    await press('Make the plan');
    expect(world.asked('radio.prepare.propose')).toEqual([{ link_id: 'rl-hill', add: [5785] }]);
  });

  it('comes filled in from the recommendation', async () => {
    await open();
    await press('Add 5785 MHz to the slave’s list…');
    await press('Make the plan');
    expect(world.asked('radio.prepare.propose')).toEqual([{ link_id: 'rl-hill', add: [5785] }]);
  });
});

describe('a move', () => {
  it('to the recommended channel sends exactly that channel, its control frequency included', async () => {
    // The slave looks there, so nothing has to be made ready first.
    Object.assign(detail.ends[1].radio ?? {}, { scan_numbers: '5745,5785' });
    await open();
    await press('Move to 5795/40…');
    expect(text(dialog())).toContain('TOWER-A moves from 5755/40 (control 5745) to 5795/40 (control 5785): 5775 to 5815 MHz.');
    expect(text(dialog())).toContain('The link is down until TOWER-B finds the new channel.');
    await press('Make the plan');
    expect(world.asked('radio.retune.propose')).toEqual([
      { link_id: 'rl-hill', to: { control_mhz: 5785, width_mhz: 40, offset_mhz: 10 } },
    ]);
  });

  it('is stopped where the slave does not look, and the slave can be made ready instead', async () => {
    await open();
    const button = control('Move to 5795/40…') as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(document.getElementById(button.getAttribute('aria-describedby') ?? '')?.textContent).toContain('TOWER-B does not look on');
  });

  it('to a channel of one’s own keeps the width and says which spectrum that is', async () => {
    await open();
    await press('Move to another channel…');
    expect(plan().disabled).toBe(true);
    await fill('Control frequency, in MHz', '5795');
    expect(text(dialog())).toContain('5805/40 (control 5795), from 5785 to 5825 MHz. The width stays 40 MHz.');
    await press('Make the plan');
    expect(world.asked('radio.retune.propose')).toEqual([
      { link_id: 'rl-hill', to: { control_mhz: 5795, width_mhz: 40, offset_mhz: 10 } },
    ]);
  });

  it('to a channel of one’s own is refused where the slave would not look, before anybody plans it', async () => {
    await open();
    await press('Move to another channel…');
    for (const [typed, why] of [
      ['5500', 'TOWER-B does not look on'],
      ['5745', 'The link is on 5755/40 already.'],
      ['57.85', 'A frequency in whole MHz, such as 5785.'],
    ] as const) {
      await fill('Control frequency, in MHz', typed);
      expect(text(dialog())).toContain(why);
      expect(plan().disabled).toBe(true);
    }
  });

  it('back to where the link came from is always offered, whatever the slave’s list says', async () => {
    await open();
    await press('Move to another channel…');
    // The slave's list has only 5745: it must not be said to look on the channel that was left.
    expect(text(dialog())).toContain('Left last, or on the list of TOWER-B:');
    expect(text(dialog())).not.toContain('TOWER-B looks on:');
    await press('5765 (left last)');
    expect(field('Control frequency, in MHz').value).toBe('5765');
    expect(plan().disabled).toBe(false);
  });

  it('says that an old recommendation is worked out again first', async () => {
    Object.assign(detail.ends[1].radio ?? {}, { scan_numbers: '5745,5785' });
    if (detail.evaluation) detail.evaluation.at = NOW - 26 * 3_600_000;
    await open();
    await press('Move to 5795/40…');
    expect(text(dialog())).toContain('It is worked out again before the plan is made.');
  });
});

describe('a leftover revert', () => {
  const entry: LedgerGuard = {
    device_id: 'd-tower-b',
    mac: '48:8f:5a:00:00:12',
    name: 'nocturne-guard-7',
    change_id: 'ch-70',
    restores: [{ property: 'frequency', value: '5745' }],
    armed_at: NOW - 2 * 3_600_000,
    due_at: NOW - 3_600_000,
    open: true,
  };

  it('is shown at the end that has it, says what it would do, and is removed on request', async () => {
    world.ledger = [entry];
    await open();
    expect(text(at('Slave'))).toContain('A revert that a change armed 2h ago has not been seen gone.');
    expect(text(at('Master'))).not.toContain('A revert that a change armed');
    await press('Remove the leftover revert…');
    expect(text(dialog())).toContain('If it runs, it sets frequency to 5745.');
    expect(text(dialog())).toContain('Removing it cannot be undone.');
    await press('Make the plan');
    expect(world.asked('radio.guard.remove.propose')).toEqual([{ device_id: 'd-tower-b', name: 'nocturne-guard-7' }]);
  });

  it('stops what the plan would be refused for, with the reason in sight, and leaves the way home open', async () => {
    world.ledger = [{ ...entry, restores: [{ property: 'scan-list', value: '5745,5765' }] }];
    Object.assign(detail.ends[1].radio ?? {}, { scan_numbers: '5745,5785' });
    await open();
    const why = 'A revert that was left armed on TOWER-B may still run. Nothing else is planned for this link until it is gone.';
    for (const button of [control('Survey this end…', at('Master')), control('Test the revert…', at('Slave')), control('Move to 5795/40…')] as HTMLButtonElement[]) {
      expect(button.disabled).toBe(true);
      expect(document.getElementById(button.getAttribute('aria-describedby') ?? '')?.textContent).toContain(why);
    }
    await press('Move to another channel…');
    await fill('Control frequency, in MHz', '5785');
    expect(plan().disabled).toBe(true);
    await press('5765 (left last)');
    expect(text(dialog())).toContain('This move goes ahead of it');
    expect(plan().disabled).toBe(false);
  });

  it('is removed from the device that is there now, when the one that armed it was deleted and added anew', async () => {
    world.ledger = [{ ...entry, device_id: 'd-of-before' }];
    await open();
    await press('Remove the leftover revert…');
    await press('Make the plan');
    expect(world.asked('radio.guard.remove.propose')).toEqual([{ device_id: 'd-tower-b', name: 'nocturne-guard-7' }]);
  });

  it('of a lab link has no time of day: the lab runs by its own clock', async () => {
    for (const device of world.devices) device.lab = { lab_id: 'lab-1', node: device.name };
    world.ledger = [{ ...entry, armed_at: 180_000, due_at: 280_000 }];
    await open();
    expect(text(at('Slave'))).toContain('A revert that a change armed has not been seen gone.');
    await press('Remove the leftover revert…');
    expect(text(dialog())).toContain('armed it to run 1m 40s later by the lab’s own clock, and nothing has shown it gone since.');
    expect(text(dialog())).not.toContain('1970');
  });

  it('that has run frees the page without anybody asking, because no event says that it is gone', async () => {
    world.ledger = [entry];
    await open();
    expect((control('Test the revert…', at('Slave')) as HTMLButtonElement).disabled).toBe(true);
    world.ledger = [{ ...entry, open: false }];
    await later(61_000);
    expect(text(at('Slave'))).not.toContain('A revert that a change armed');
    expect((control('Test the revert…', at('Slave')) as HTMLButtonElement).disabled).toBe(false);
  });

  it('is said to change nothing when it is one of a test', async () => {
    world.ledger = [{ ...entry, restores: [] }];
    await open();
    await press('Remove the leftover revert…');
    expect(text(dialog())).toContain('it changes nothing on the radio.');
  });
});

describe('a request the backend refuses', () => {
  it('leaves the question open, with the reason', async () => {
    world.overrides['radio.drill.propose'] = () => {
      throw new Refusal('conflict', 'another change holds TOWER-A');
    };
    await open();
    await press('Test the revert…', at('Master'));
    await press('Make the plan');
    expect(text(dialog())).toContain('The change could not be made: another change holds TOWER-A');
    expect(where()).toBe('/monitoring/radio?link=rl-hill');
  });
});
