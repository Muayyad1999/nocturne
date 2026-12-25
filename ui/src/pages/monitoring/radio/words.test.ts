import { describe, expect, it } from 'vitest';
import type { Radio } from '@/api/types/core';
import type { Evaluation, LinkEnd, Move } from '@/api/types/radio';
import { channel, evaluation, survey } from '../../../../tests/support/radio';
import {
  airText,
  channelInFull,
  channelOf,
  channelSpan,
  channelText,
  coverageText,
  doesNotExist,
  ended,
  endName,
  gainText,
  instruction,
  isFirstSeen,
  megahertz,
  movedFrom,
  movedTo,
  needText,
  nothingDecodedOn,
  oneSidedText,
  outageText,
  predictionText,
  qualifiers,
  radarFacts,
  reachShort,
  recommendation,
  sentence,
} from './words';

/** The proposal of the tests' world: 5785 is the control frequency of 5795/40. */
const PROPOSAL = evaluation('rl');

function changed(over: Partial<Evaluation>): Evaluation {
  return { ...PROPOSAL, ...over };
}

describe('a channel in words', () => {
  it('is its centre and its width, whichever side the second half is on', () => {
    expect(channelText(channel(5785, 40, 10))).toBe('5795/40');
    expect(channelText(channel(5785, 40, -10))).toBe('5775/40');
    expect(channelText(channel(5745, 20, 0))).toBe('5745/20');
  });

  it('has the number the radio is set to beside it, where that is not the centre', () => {
    expect(channelInFull(channel(5785))).toBe('5795/40 (control 5785)');
    expect(channelInFull(channel(5745, 20, 0))).toBe('5745/20');
  });

  it('names the spectrum it takes, which is what two channels collide in', () => {
    expect(channelSpan(channel(5785))).toBe(`5775 to ${megahertz(5815)}`);
  });

  it('is not made up for a radio whose width was not read', () => {
    const slave = { interface: 'wlan1', stack: 'wireless', role: 'slave', frequency_mhz: 5745 } as Radio;
    expect(channelOf(slave)).toBeNull();
    expect(channelOf({ ...slave, width_mhz: 40, offset_mhz: 10 })).toEqual(channel(5745));
    // A width with no offset could be either of two channels.
    expect(channelOf({ ...slave, width_mhz: 40 })).toBeNull();
  });
});

describe('text that strangers chose', () => {
  it('cannot turn round the text after it, nor hide in it', () => {
    expect(airText('free\u202ewifi')).toBe('free\ufffdwifi');
    expect(airText('a\u200bb\u0007c\u2066d')).toBe('a\ufffdb\ufffdc\ufffdd');
  });

  it('is otherwise what it was, in any script', () => {
    for (const name of ['Müllerhof', '北塔', 'мост 2', 'hw-sector 3 (old)', '📡']) expect(airText(name)).toBe(name);
  });
});

describe('a figure that is not there', () => {
  it('does not exist only where the stack is said to lack it, by either of its names', () => {
    expect(doesNotExist('quality', ['quality'])).toBe(true);
    expect(doesNotExist('quality', ['tx_quality_pct'])).toBe(true);
    expect(doesNotExist('snr', ['quality', 'retries'])).toBe(false);
    expect(doesNotExist('snr', [])).toBe(false);
  });
});

describe('an end of a link', () => {
  const end: LinkEnd = { role: 'slave', device_id: 'd1', mac: '48:8f:5a:00:00:02', seen_as: 'cpe\u202e7', manageable: 'yes' };

  it('goes by its inventory name, else what the other end calls it, else its address', () => {
    expect(endName(end, new Map([['d1', 'TOWER-B']]))).toBe('TOWER-B');
    expect(endName(end, new Map())).toBe('cpe\ufffd7');
    expect(endName({ ...end, seen_as: null }, new Map())).toBe('48:8f:5a:00:00:02');
    expect(endName({ role: 'slave', manageable: 'not_in_inventory' }, new Map())).toBe('the slave');
  });

  it('says how it is reached only where that is worth anything', () => {
    expect(reachShort({ manageable: 'yes', reach: 'through_link' })).toBe('through its own link');
    expect(reachShort({ manageable: 'read_only', reach: 'direct' })).toBe('directly, read only');
    expect(reachShort({ manageable: 'yes', reach: 'unknown' })).toBe('way not known');
    // A way that was worked out before the device fell silent is no comfort now.
    expect(reachShort({ manageable: 'unreachable', reach: 'direct' })).toBe('does not answer');
    expect(reachShort({ manageable: 'not_in_inventory', reach: 'unknown' })).toBe('not in the inventory');
  });
});

describe('a move', () => {
  const move: Move = { at: 0, from: channel(5745), to: channel(5785), by: 'person' };

  it('goes from channel to channel, or says the frequency when that is all that was read', () => {
    expect(`${movedFrom(move)} to ${movedTo(move)}`).toBe('5755/40 to 5795/40');
    expect(movedTo({ ...move, to: null, to_mhz: 5785 })).toBe(megahertz(5785));
    expect(movedTo({ ...move, to: null })).toBe('a channel that was not read');
  });

  it('is none where a link was only found: the first row of a history has no from', () => {
    expect(isFirstSeen({ ...move, from: null })).toBe(true);
    expect(isFirstSeen({ ...move, from: null, from_mhz: 5745 })).toBe(false);
  });
});

describe('a gain', () => {
  it('is a share of what the link needs, and is never printed bare', () => {
    expect(gainText(0.22)).toBe('+22% of its need');
    expect(gainText(-0.05)).toMatch(/^[-\u2212]5% of its need$/);
  });

  it('has no sign when it rounds to nothing, and is not zero when nobody knows it', () => {
    expect(gainText(0)).toBe('0% of its need');
    expect(gainText(0.0001)).toBe('0% of its need');
    expect(gainText(-0.0001)).toBe('0% of its need');
    expect(gainText(null)).toBe('not known');
  });
});

describe('a survey', () => {
  it('says how much of the band it can be shown to have walked', () => {
    expect(coverageText(survey('s', 'rl'))).toBe('4 channels');
    expect(coverageText({ covered: { known: true, control_mhz: [5745] } })).toBe('1 channel');
    expect(coverageText({ covered: { known: true, control_mhz: [] } })).toBe('No channel');
    // The entries of a list a parser could not place are not coverage.
    expect(coverageText({ covered: { known: false, control_mhz: [5745] } })).toBe('Coverage not known');
  });

  it('says that the outage was not measured, not that there was none', () => {
    expect(outageText({ outage_s: null })).toBe('Could not be measured');
    expect(outageText({ outage_s: 14 })).toBe('14s');
  });

  it('was silent only where no network reaches: a wide one is there on both of its halves', () => {
    const covered = { known: true, control_mhz: [5745, 5765, 5785, 5795] };
    const wide = { address: 'a', control_mhz: 5765, width_mhz: 40, offset_mhz: 10, own: false };
    expect(nothingDecodedOn({ covered }, [wide])).toEqual([5745, 5795]);
    expect(nothingDecodedOn({ covered }, [])).toEqual(covered.control_mhz);
    // Without a width only its own frequency is known to be taken.
    expect(nothingDecodedOn({ covered }, [{ address: 'a', control_mhz: 5765, own: false }])).toEqual([5745, 5785, 5795]);
  });
});

describe('what a predicted figure is worth', () => {
  const at = channel(5785);

  it('is what its weaker end is worth', () => {
    expect(predictionText({ channel: at, evidence: { master: 'measured', slave: 'nothing_decoded' } })).toContain(
      'the most 5795/40 can be',
    );
    expect(predictionText({ channel: at, evidence: { master: 'heard', slave: 'measured' } })).toContain(
      'transmitting all the time',
    );
  });

  it('never calls a channel nobody surveyed quiet', () => {
    expect(predictionText({ channel: at, evidence: { master: 'no_better_than_now', slave: 'no_better_than_now' } })).toBe(
      'No survey has seen 5795/40.',
    );
  });

  it('names the end it was computed from, and what is assumed of the other', () => {
    expect(oneSidedText(PROPOSAL.basis)).toBe(
      'Computed from the master end only; the slave end is assumed no better on any channel than it is now.',
    );
    expect(oneSidedText({ ...PROPOSAL.basis, ends: { master: 'blind', slave: 'blind' } })).toBe(
      'Computed without a survey of either end.',
    );
    expect(oneSidedText({ ...PROPOSAL.basis, one_sided: false })).toBeNull();
  });
});

describe('the recommendation', () => {
  it('is a trial, and says so in the sentence itself', () => {
    const { sentence: said, grounds } = recommendation(PROPOSAL);
    expect(said).toBe('Try 5795/40: a trial, because the evidence for it has gaps.');
    expect(grounds[0]).toBe(
      'Expected gain: +22% of its need, in the direction that does worse and less what the move would take from your other links; a move is proposed from +20% of its need.',
    );
    expect(grounds.join(' ')).toContain('That is the most 5795/40 can be from what is known');
    expect(grounds.join(' ')).toContain('Computed from the master end only');
  });

  it('names both channels when it is no trial', () => {
    expect(recommendation(changed({ trial: false })).sentence).toBe('Move from 5755/40 to 5795/40.');
  });

  it('is not made of the success before a failure', () => {
    const { sentence: said, grounds, tone } = recommendation(
      changed({ ok: false, error: 'no traffic was read since Tuesday' }),
    );
    expect(tone).toBe('crit');
    expect(said).toBe('The last evaluation failed, so there is no recommendation.');
    expect(grounds).toEqual(['No traffic was read since Tuesday.']);
  });

  it('stays, with the best other channel and how far it is from a proposal', () => {
    const { sentence: said, grounds } = recommendation(
      changed({ decision: 'stay', best: channel(5805), gain: 0.02, required: 0.1 }),
    );
    expect(said).toBe('Stay on 5755/40.');
    expect(grounds[0]).toBe('The best other channel, 5815/40, is at +2% of its need; a move is proposed from +10% of its need.');
  });

  it('recommends nothing while the link is held', () => {
    expect(recommendation(changed({ decision: 'held', best: null, gain: null })).sentence).toBe(
      'Nothing is recommended while this link is held on 5755/40.',
    );
  });

  it('says what the link must carry, or that nobody knows', () => {
    expect(needText(PROPOSAL)).toMatch(/^120\sMb\/s from the master and 18\sMb\/s from the slave, taken from its own traffic\.$/);
    expect(needText({ need: { ...PROPOSAL.need, source: 'committed' } })).toContain('as committed in its settings');
    expect(needText({ need: { source: 'unknown' } })).toMatch(/^Not known/);
  });

  it('names the radar status of the channel in use and of the one it recommends', () => {
    expect(radarFacts(PROPOSAL)).toEqual(['5755/40: not a radar channel.', '5795/40: not a radar channel.']);
    const unknown = changed({
      current: { ...PROPOSAL.current, radar: 'unknown' },
      candidates: PROPOSAL.candidates.map((entry) => ({ ...entry, radar: 'radar' as const })),
    });
    expect(radarFacts(unknown)).toEqual(['5755/40: radar status unknown.', '5795/40: a radar channel.']);
    expect(radarFacts(changed({ best: null }))).toEqual(['5755/40: not a radar channel.']);
  });
});

describe('what a recommendation in a list may not travel without', () => {
  const brief = { at: 0, ok: true, decision: 'proposal', one_sided: false, assumed: false, trial: true, unverified: false } as const;

  it('is each of its qualities, in the row and in full', () => {
    const { short, full } = qualifiers({ ...brief, one_sided: true, assumed: true, unverified: true });
    expect(short).toEqual(['one end', 'assumptions', 'unchecked']);
    expect(full).toHaveLength(3);
    expect(full[2]).toContain('not been checked against a real device');
  });

  it('is nothing where nothing is wrong with it', () => {
    expect(qualifiers(brief)).toEqual({ short: [], full: [] });
  });
});

describe('the backend’s words on a page', () => {
  it('become sentences', () => {
    expect(sentence('the slave end is no better than now')).toBe('The slave end is no better than now.');
    expect(sentence('No survey was made. ')).toBe('No survey was made.');
    expect(ended('no station is registered on TOWER-B wlan1')).toBe('no station is registered on TOWER-B wlan1.');
  });

  it('leave the name of a device as it is written', () => {
    expect(sentence('tower-a is set to 5745 and is on 5500')).toBe('tower-a is set to 5745 and is on 5500.');
    expect(sentence('one-2 does not answer')).toBe('one-2 does not answer.');
  });

  it('tell a person what to do with a capital, whatever verb they begin with', () => {
    expect(instruction('choose another channel by hand')).toBe('Choose another channel by hand.');
    expect(instruction('tower-a must be moved by hand')).toBe('tower-a must be moved by hand.');
  });

  it('are cleaned like everything that came from a device', () => {
    expect(sentence('the peer calls itself x\u202ey')).toBe('The peer calls itself x\ufffdy.');
  });
});
