import { describe, expect, it } from 'vitest';
import type { RadioDeviceCoverage, RadioReadState } from '@/api/types/monitor';
import { countStates, coverageSentence, unread, whyNoLinks, whyNoneToChoose } from './coverage';

function devices(...states: RadioReadState[]): RadioDeviceCoverage[] {
  return states.map((state, index) => ({ device_id: `d${index}`, state, at: null, unverified: false, error: null }));
}

const after = (pair_after_reads: number) => ({ enabled: true, pair_after_reads });

describe('how far the radio reads got', () => {
  it('names every state that occurs, each in its own words', () => {
    const sentence = coverageSentence(countStates(devices('ok', 'ok', 'failed', 'held', 'held', 'never', 'no_radio', 'unsupported')));
    expect(sentence).toBe(
      'At the latest attempt radios were read on 2 devices. Of the others, 1 could not be read; 2 are not read while a radio change holds them; 1 has not been read yet; 1 has no radio; 1 is of a type whose radios are not collected.',
    );
  });

  it('says nothing of others where there are none', () => {
    expect(coverageSentence(countStates(devices('ok')))).toBe('Radios were read on 1 device.');
  });

  it('does not deny the figures that stand beside it when the latest read of every radio failed', () => {
    expect(coverageSentence(countStates(devices('failed', 'failed', 'held')))).toBe(
      'At the latest attempt no radio was read. Of the devices, 2 could not be read; 1 is not read while a radio change holds it.',
    );
    // Nothing went wrong here, so there is no attempt to speak of.
    expect(coverageSentence(countStates(devices('ok', 'never')))).toBe(
      'Radios were read on 1 device. Of the others, 1 has not been read yet.',
    );
  });

  it('does not count a device that was not asked as one without a radio', () => {
    expect(coverageSentence(countStates(devices('unsupported', 'unsupported')))).toBe(
      'No radio was read. Of the devices, 2 are of a type whose radios are not collected.',
    );
  });

  it('lists the devices something can be done about, the failed ones first', () => {
    const rows = unread(devices('never', 'ok', 'failed', 'unsupported', 'held', 'no_radio'));
    expect(rows.map((row) => row.state)).toEqual(['failed', 'held', 'never']);
  });
});

describe('a device with no radio to choose', () => {
  it('says why for each state of its reads, and asks for a name only where there may be one', () => {
    const states: RadioReadState[] = ['no_radio', 'unsupported', 'failed', 'held', 'never'];
    const said = states.map(whyNoneToChoose);
    expect(new Set(said).size).toBe(states.length);
    expect(states.filter((_, index) => said[index]?.includes('Type its interface'))).toEqual(['unsupported', 'failed', 'held', 'never']);
    // What the monitor says nothing of was not read.
    expect(whyNoneToChoose(undefined)).toBe(whyNoneToChoose('never'));
  });
});

describe('an empty list of links', () => {
  it.each([
    [[], 'No device to read radios from', 'add_devices'],
    [['unsupported', 'unsupported'], 'Radios are not collected from your devices', 'device_types'],
    [['no_radio', 'no_radio'], 'None of your devices has a radio', null],
    // Nobody asked the second one: it may well have a radio.
    [['no_radio', 'unsupported'], 'No radio was found', 'device_types'],
    [['failed', 'no_radio'], 'No radio could be read', 'read'],
    [['never', 'no_radio'], 'The radios have not been read yet', 'read'],
    [['held'], 'The radios have not been read yet', null],
    [['ok', 'failed'], 'No point-to-point link was found', 'pair'],
  ] as [RadioReadState[], string, string | null][])('of devices that are %j says “%s”', (states, title, next) => {
    expect(whyNoLinks(devices(...states), after(3))).toMatchObject({ title, next });
  });

  it('says how many reads a pair takes, as the settings have it, and does not guess when they were not read', () => {
    expect(whyNoLinks(devices('ok'), after(5)).description).toContain('on 5 reads running');
    expect(whyNoLinks(devices('ok'), after(1)).description).toContain('on 1 read running');
    expect(whyNoLinks(devices('ok'), undefined).description).toContain('on several reads running');
  });

  it('promises no link by itself where the feature is switched off', () => {
    const { description, next } = whyNoLinks(devices('ok'), { enabled: false, pair_after_reads: 3 });
    expect(description).toBe(
      'Radios were read on 1 device. Radio links are switched off in the settings, so none is listed by itself. Any two radios can be paired by hand.',
    );
    expect(next).toBe('pair');
  });

  it('tells a person what the devices that were not asked are', () => {
    expect(whyNoLinks(devices('no_radio', 'unsupported', 'unsupported'), after(3)).description).toBe(
      'One device was read, and it has none. 2 are of a type whose radios Nocturne cannot read.',
    );
  });
});
