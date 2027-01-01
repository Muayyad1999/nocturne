import { describe, expect, it } from 'vitest';
import type { RadioDeviceCoverage, RadioReadState } from '@/api/types/monitor';
import { anyToAsk, countStates, coverageSentence, unread, whyNoLinks, whyNoneToChoose } from './coverage';

function devices(...states: RadioReadState[]): RadioDeviceCoverage[] {
  return states.map((state, index) => ({ device_id: `d${index}`, state, at: null, unverified: false, error: null }));
}

const after = (pair_after_reads: number) => ({ enabled: true, pair_after_reads });
const ALL = { typesRead: true, byItself: true };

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
    expect(whyNoLinks(devices(...states), after(3), ALL)).toMatchObject({ title, next });
  });

  it('says how many reads a pair takes, as the settings have it, and does not guess when they were not read', () => {
    expect(whyNoLinks(devices('ok'), after(5), ALL).description).toContain('on 5 reads running');
    expect(whyNoLinks(devices('ok'), after(1), ALL).description).toContain('on 1 read running');
    expect(whyNoLinks(devices('ok'), undefined, ALL).description).toContain('on several reads running');
  });

  it('promises no link by itself where the feature is switched off', () => {
    const { description, next } = whyNoLinks(devices('ok'), { enabled: false, pair_after_reads: 3 }, ALL);
    expect(description).toBe(
      'Radios were read on 1 device. Radio links are switched off in the settings, so none is listed by itself. Any two radios can be paired by hand.',
    );
    expect(next).toBe('pair');
  });

  it('tells a person what the devices that were not asked are', () => {
    expect(whyNoLinks(devices('no_radio', 'unsupported', 'unsupported'), after(3), ALL).description).toBe(
      'One device was read, and it has none. 2 are of a type whose radios Nocturne cannot read.',
    );
  });

  it.each([[[]], [['unsupported', 'unsupported']]] as [RadioReadState[]][])(
    'is laid on the device types, and not on the devices %j, where no type can read a radio',
    (states) => {
      const { title, description, next } = whyNoLinks(devices(...states), after(3), { typesRead: false, byItself: false });
      expect(title).toBe('This version of Nocturne cannot read radios yet');
      // Whose fault it is not, what was done to the radios, and what will change it, in this order.
      expect(description).toBe(
        'Nothing is wrong with your radios or your settings, and this page has sent nothing to them. Reading MikroTik radios comes with a later version. Until then only a device type of your own can read one.',
      );
      expect(next).toBe('device_types');
    },
  );

  it('blames no device type for what it does not know of them', () => {
    const unknown = { typesRead: undefined, byItself: true };
    expect(whyNoLinks(devices('unsupported'), after(3), unknown).title).toBe('Radios are not collected from your devices');
    // What was read before the type that read it was taken away was read all the same.
    expect(whyNoLinks(devices('ok'), after(3), { ...ALL, typesRead: false }).title).toBe('No point-to-point link was found');
  });

  it('says what a device waits for whose type nobody has found out, and that no reading would ask it', () => {
    const [known, auto] = devices('never', 'never');
    const unknown = { ...auto!, error: 'what kind of device it is has not been found out yet' };
    const asked = { typesRead: true, byItself: false };
    const { title, description, next } = whyNoLinks([unknown, ...devices('unsupported')], after(3), asked);
    expect(title).toBe('No radio has been read');
    expect(description).toContain('What one of your devices is has not been found out yet');
    expect(next).toBe('add_devices');
    expect(anyToAsk([unknown, ...devices('unsupported')])).toBe(false);
    // One that is known to have a way is asked, whatever the others are.
    expect(whyNoLinks([unknown, known!], after(3), asked).next).toBe('read');
    expect(anyToAsk([unknown, known!])).toBe(true);
  });

  it('offers no further reading of radios whose device type was taken away', () => {
    const { description, next } = whyNoLinks(devices('ok'), after(3), { typesRead: false, byItself: false });
    expect(description).toContain('No device type here reads radios any more');
    expect(description).not.toContain('read them here');
    expect(next).toBe('pair');
  });

  it('promises no reading by itself where nothing reads radios unasked', () => {
    const asked = { typesRead: true, byItself: false };
    const never = whyNoLinks(devices('never'), after(3), asked);
    expect(never.description).toBe(
      'This version of Nocturne does not read radios by itself: read them here, or let a schedule collect from the devices.',
    );
    // A pair takes several reads, and here each of them is a person's.
    const read = whyNoLinks(devices('ok'), after(3), asked);
    expect(read.description).toContain('on 3 reads running');
    expect(read.description).toContain('does not read radios by itself');
    expect(read.next).toBe('read');
  });
});
