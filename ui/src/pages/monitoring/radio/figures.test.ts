import { describe, expect, it } from 'vitest';
import { formatRate } from '@/lib/format';
import { link, type EndSeed } from '../../../../tests/support/radio';
import { figuresOf, type EndFigure } from './figures';
import { dbm, megahertz } from './words';

/** The figures of each end of a link of A and B, by their label. */
function figures(master: Partial<EndSeed> = {}, slave: Partial<EndSeed> = {}): [Map<string, EndFigure>, Map<string, EndFigure>] {
  const [a, b] = link({
    id: 'rl',
    master: { name: 'A', device_id: 'da', mac: '48:8f:5a:00:00:01', ...master },
    slave: { name: 'B', device_id: 'db', mac: '48:8f:5a:00:00:02', ...slave },
  }).detail.ends;
  const byLabel = (list: EndFigure[]) => new Map(list.map((figure) => [figure.label, figure]));
  return [byLabel(figuresOf(a, b, 'B')), byLabel(figuresOf(b, a, 'A'))];
}

describe('the figures of an end', () => {
  it('are its own, each direction said', () => {
    const [master, slave] = figures();
    expect(master.get('Signal it receives')).toEqual({
      label: 'Signal it receives',
      value: dbm(-58),
      note: 'per chain \u221261, \u221262',
    });
    expect(master.get('Quality')?.value).toEqual(['91% sending', '88% receiving']);
    expect(master.get('Rate in use')?.value).toEqual([`${formatRate(270e6)} sending`, `${formatRate(243e6)} receiving`]);
    expect(master.get('Channel')).toMatchObject({ value: '5755/40', note: `control ${megahertz(5745)}` });
    // The read of a slave has no width, and none is made up for it.
    expect(slave.get('Channel')).toMatchObject({ value: megahertz(5745), note: 'a slave has no width of its own' });
  });

  it('say an error rate as an error rate: 3 of it is good and 3 of quality is not', () => {
    const [master] = figures({ peer: { quality_kind: 'per', tx_quality_pct: 3, rx_quality_pct: null } });
    expect(master.has('Quality')).toBe(false);
    expect(master.get('Packet error rate')?.value).toEqual(['3% sending']);
  });

  it('that a stack does not have are not “not read”', () => {
    const [master] = figures({
      stack: 'wifi',
      radio: { protocol: null },
      peer: { tx_quality_pct: null, rx_quality_pct: null, snr_db: null },
      not_available: ['quality'],
    });
    expect(master.get('Quality')?.why).toBe('No such figure on wifi');
    expect(master.get('Signal-to-noise')?.why).toBe('Not read');
  });

  it('are missing because the link is down, which is a reason of its own', () => {
    const [master] = figures({ radio: { peers: 0 }, peer: null }, { peer: null });
    expect(master.get('Signal-to-noise')?.why).toBe('No peer is registered');
    expect(master.get('Registered for')?.why).toBe('No peer is registered');
    // The radio itself was read, and is still on its channel.
    expect(master.get('Channel')?.value).toBe('5755/40');
  });

  it('of a radio nobody read are not read, and nothing is filled in', () => {
    const [master] = figures({ radio: null, peer: null, read_error: 'the login was refused' }, { peer: null });
    expect([...master.values()].every((figure) => figure.value === undefined && figure.why === 'Not read')).toBe(true);
  });
});

describe('an end that cannot be read', () => {
  it('has the signal the other end is told of, under the name of who said it', () => {
    const [, slave] = figures({}, { peer: null, read_error: 'timed out' });
    expect(slave.get('Signal it receives')).toEqual({ label: 'Signal it receives', value: dbm(-60), note: 'as A reports it' });
  });

  it('has nothing else when it is not in the inventory: nobody asks it anything', () => {
    const [, slave] = figures({}, { device_id: undefined });
    expect([...slave.keys()]).toEqual(['Signal it receives']);
    const [, silent] = figures({ peer: { remote_signal_dbm: null } }, { device_id: undefined });
    expect(silent.size).toBe(0);
  });
});
