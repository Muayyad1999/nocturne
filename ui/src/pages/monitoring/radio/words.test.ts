import { describe, expect, it } from 'vitest';
import type { Radio } from '@/api/types/core';
import type { Evaluation, LinkEnd, Move } from '@/api/types/radio';
import { channel, evaluation, scored, survey } from '../../../../tests/support/radio';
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
  gainFigure,
  gainText,
  heldRow,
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
    expect(reachShort({ manageable: 'read_only', reach: 'direct' })).toBe('directly, not writable');
    expect(reachShort({ manageable: 'yes', reach: 'unknown' })).toBe('way not known');
    // A way that was worked out before the device fell silent is no comfort now.
    expect(reachShort({ manageable: 'unreachable', reach: 'direct' })).toBe('does not answer');
    expect(reachShort({ manageable: 'not_in_inventory', reach: 'unknown' })).toBe('not found in the inventory');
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
  it('is a share, and says what of', () => {
    expect(gainText(0.22, 'its need')).toBe('+22% of its need');
    expect(gainText(-0.05, 'its need')).toMatch(/^[-\u2212]5% of its need$/);
  });

  it('has no sign when it rounds to nothing, and is not zero when nobody knows it', () => {
    expect([0, 0.0001, -0.0001].map((gain) => gainFigure(gain))).toEqual(['0%', '0%', '0%']);
    expect(gainFigure(null)).toBe('not known');
    expect(gainText(null, 'its need')).toBe('not known');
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
      'Expected gain: +22% of the link’s need, in the direction that does worse and less what the move would take from your other links; a move is proposed from +20%.',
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

  it('stays for the reason the engine gives, and does not say its figure twice', () => {
    const { sentence: said, grounds } = recommendation(
      changed({
        decision: 'stay',
        why: 'the link has what it needs: it achieves 0.980 of its need in its busy hours',
        achieved: 0.98,
        best: channel(5805),
        gain: 0.02,
      }),
    );
    expect(said).toBe('Stay on 5755/40.');
    expect(grounds).toEqual([
      'The link has what it needs: it achieves 0.980 of its need in its busy hours.',
      'Computed from the master end only; the slave end is assumed no better on any channel than it is now.',
    ]);
  });

  it('says what the figure of a channel is worth where the reason to stay is that figure', () => {
    const { grounds } = recommendation(
      changed({ decision: 'stay', why: '5795/40 would gain 0.050 over 0.710, where a move needs 0.20 and 1.20 times the baseline' }),
    );
    expect(grounds[0]).toContain('5795/40 would gain 0.050 over 0.710');
    expect(grounds[1]).toContain('That is the most 5795/40 can be from what is known');
    // What that 0.710 is, in the figures of the rest of the page.
    expect(grounds[2]).toBe('On 5755/40 the link gets 71% of its need now.');
  });

  it('compares with the best other channel where an evaluation of an earlier version gives no reason', () => {
    const { grounds } = recommendation(
      changed({ why: undefined, decision: 'stay', best: channel(5805), gain: 0.02, required: 0.1 }),
    );
    expect(grounds[0]).toBe('The best other channel, 5815/40, is at +2% of the link’s need; a move is proposed from +10%.');
  });

  it('is there although the channel in use could not be scored', () => {
    const unscored = changed({
      decision: 'stay',
      why: 'the current channel cannot be scored: never surveyed at the master on 5765 MHz',
      current: null,
      achieved: null,
      best: null,
      gain: null,
    });
    const { sentence: said, grounds } = recommendation(unscored);
    expect(said).toBe('Stay on the present channel.');
    expect(grounds[0]).toBe('The current channel cannot be scored: never surveyed at the master on 5765 MHz.');
    expect(radarFacts(unscored)).toEqual([]);
  });

  it('is for whoever controls the master where Nocturne cannot write that radio', () => {
    expect(recommendation(PROPOSAL, 'slave_only').sentence).toBe(
      'For whoever controls the master: try 5795/40. Nocturne cannot write that radio.',
    );
  });

  it('names the channels a scan cannot tell from the one it recommends', () => {
    const tied = changed({ candidates: [scored(5785, { scan_cannot_tell: [channel(5805), channel(5825)] })] });
    expect(recommendation(tied).grounds.at(-1)).toBe('As far as a scan can tell, 5815/40 and 5835/40 would do as well as 5795/40.');
    const many = changed({ candidates: [scored(5785, { scan_cannot_tell: [5500, 5540, 5580, 5620, 5660, 5700].map((mhz) => channel(mhz)) })] });
    expect(recommendation(many).grounds.at(-1)).toContain('5510/40, 5550/40, 5590/40, 5630/40 and 2 more would do as well');
    expect(recommendation(PROPOSAL).grounds.join(' ')).not.toContain('As far as a scan can tell');
  });

  it('recommends nothing while the link is held', () => {
    expect(recommendation(changed({ decision: 'held', best: null, gain: null })).sentence).toBe(
      'Nothing is recommended while this link is held on 5755/40.',
    );
  });

  it('does not turn a proposal into staying where the channel it proposes is missing', () => {
    expect(recommendation(changed({ best: null, gain: null })).sentence).toBe('A better channel was found, and the evaluation does not say which.');
  });

  it('says what the link must carry, or that nobody knows', () => {
    expect(needText(PROPOSAL)).toMatch(/^120\sMb\/s from the master and 18\sMb\/s from the slave, taken from its own traffic\.$/);
    const { need } = PROPOSAL;
    if (!need) throw new Error('the proposal of the tests knows its need');
    expect(needText({ need: { ...need, source: 'committed' } })).toContain('as committed in its settings');
    expect(needText({ need: { source: 'unknown' } })).toBe(
      'Not known: no rate was committed, and its traffic has not been recorded. The channels are compared by what they could carry.',
    );
    expect(needText({ need: null })).toBe('It could not be worked out, so no channel was scored.');
    // One direction may be known and the other not, which is no dash and no zero.
    expect(needText({ need: { ...need, up_bps: null } })).toMatch(
      /^120\sMb\/s from the master, taken from its own traffic\. What the slave sends is not known: its top rate, 300\sMb\/s, stands in for it\.$/,
    );
    // A direction that carries nothing is known to need nothing.
    expect(needText({ need: { ...need, up_bps: 0 } })).toMatch(/^120\sMb\/s from the master and 0\sb\/s from the slave/);
  });

  it('does not call a share of the top rate a share of the need', () => {
    const { grounds } = recommendation(changed({ need: { source: 'unknown', ref_bps: 300_000_000 } }));
    expect(grounds[0]).toContain('+22% of the link’s top rate, in the direction');
    expect(grounds).toContain('On 5755/40 the link gets 71% of its top rate now.');
    expect(grounds.join(' ')).not.toContain('need');
  });

  it('names the radar status of the channel in use and of the one it recommends', () => {
    expect(radarFacts(PROPOSAL)).toEqual(['5755/40: not a radar channel.', '5795/40: not a radar channel.']);
    const unknown = changed({
      current: scored(5745, { radar: 'unknown' }),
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

  it('become sentences whichever of the engine’s own words they begin with', () => {
    expect(['occupancy at the master', 'noise floor at the slave', 'coupling of tower-a/wlan2'].map(sentence)).toEqual([
      'Occupancy at the master.',
      'Noise floor at the slave.',
      'Coupling of tower-a/wlan2.',
    ]);
    expect(sentence('5795/40 would gain 0.220 over 0.710')).toBe('5795/40 would gain 0.220 over 0.710.');
    // What the feature says it could not find out, word for word.
    expect(
      [
        'some radios are shown as they were read before, or are missing: `collect.get` is not in this build',
        'radio links are switched off in the settings: none is made or followed by itself',
        '3 stored links cannot be read by this version of Nocturne and are not shown',
      ].map(sentence),
    ).toEqual([
      'Some radios are shown as they were read before, or are missing: `collect.get` is not in this build.',
      'Radio links are switched off in the settings: none is made or followed by itself.',
      '3 stored links cannot be read by this version of Nocturne and are not shown.',
    ]);
  });

  it('name a rule by what it asks for, not by its place in a table nobody can see', () => {
    expect(heldRow('row 3 (both ends seen): no survey at the slave')).toBe('Both ends seen: no survey at the slave.');
    expect(heldRow('row 7 (fresh): the newest survey of 5795/40 at the master is 80 hours old')).toBe(
      'Fresh: the newest survey of 5795/40 at the master is 80 hours old.',
    );
    expect(heldRow('two moves of this link missed')).toBe('Two moves of this link missed.');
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
