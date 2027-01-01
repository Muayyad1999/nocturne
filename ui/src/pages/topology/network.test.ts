import { describe, expect, it } from 'vitest';
import type { LabNetwork, LocateParams, Node } from '@/api/types/topology';
import {
  answerFromDetails,
  askedIn,
  hasToSay,
  labShare,
  labsNamed,
  networkName,
  sameNetwork,
  severalNetworks,
} from './network';

const campus: LabNetwork = { lab_id: 'l1', name: 'Campus' };
const branch: LabNetwork = { lab_id: 'l2', name: 'Branch' };

function device(network?: LabNetwork): Pick<Node, 'device_id' | 'network'> {
  return { device_id: 'x', ...(network ? { network } : {}) };
}

describe('telling networks apart', () => {
  it('takes left out and null for the same thing: the real network', () => {
    expect(sameNetwork(undefined, null)).toBe(true);
    expect(sameNetwork(undefined, campus)).toBe(false);
  });

  it('goes by the id of a lab, because two labs may have one name', () => {
    expect(sameNetwork(campus, { ...campus, name: 'Campus, renamed' })).toBe(true);
    expect(sameNetwork(campus, { ...branch, name: 'Campus' })).toBe(false);
  });

  it('has one network to speak of while somebody is only trying a lab', () => {
    expect(severalNetworks([])).toBe(false);
    expect(severalNetworks([device(campus), device(campus)])).toBe(false);
    expect(severalNetworks([device(), device()])).toBe(false);
    expect(severalNetworks([device(), device(campus)])).toBe(true);
    expect(severalNetworks([device(campus), device(branch)])).toBe(true);
  });

  it('calls them what a person does', () => {
    expect(networkName(null)).toBe('the real network');
    expect(networkName(campus)).toBe('the lab Campus');
  });
});

describe('whether an answer has to say whose it is', () => {
  it('goes without saying where one network is drawn and the answer is of it', () => {
    expect(hasToSay(null, [device(), device()])).toBe(false);
    expect(hasToSay(campus, [device(campus), device(campus)])).toBe(false);
  });

  it('is said of a lab beside anything else', () => {
    expect(hasToSay(campus, [device(), device(campus)])).toBe(true);
    expect(hasToSay(campus, [device(branch), device(campus)])).toBe(true);
    // What is drawn beside it need not even be the lab: a view can leave it out.
    expect(hasToSay(campus, [device()])).toBe(true);
  });

  it('is said of the real network only where nothing real is drawn', () => {
    expect(hasToSay(null, [device(), device(campus)])).toBe(false);
    expect(hasToSay(null, [device(campus), device(campus)])).toBe(true);
    expect(hasToSay(null, [])).toBe(false);
  });
});

describe('how many of the devices are simulated', () => {
  it('says so where real and simulated ones are counted in one number', () => {
    expect(labShare([device(), device(campus), device(campus)])).toBe('2 of them in the lab Campus');
    expect(labShare([device(), device(campus), device(branch)])).toBe('2 of them in 2 labs');
  });

  it('has nothing to explain when the number is of one kind', () => {
    expect(labShare([device(), device()])).toBeNull();
    expect(labShare([device(campus), device(branch)])).toBeNull();
  });

  it('counts devices, and not what a lab’s devices have seen', () => {
    expect(labShare([device(), { network: campus }])).toBeNull();
  });

  it('tells two labs of one name apart', () => {
    expect(labsNamed([device(campus), device({ ...branch, name: 'Campus' })])).toBe('2 labs');
  });
});

describe('asking the same question somewhere else', () => {
  it('names the lab, and names none to go back to the real network', () => {
    const question: LocateParams = { query: '10.0.0.2' };
    const inTheLab = askedIn(question, campus);
    expect(inTheLab).toEqual({ query: '10.0.0.2', lab_id: 'l1' });
    expect(askedIn(inTheLab, branch)).toEqual({ query: '10.0.0.2', lab_id: 'l2' });
    // Not `lab_id: undefined`: two spellings of one question are two entries
    // in the cache and two requests.
    expect(Object.keys(askedIn(inTheLab, null))).toEqual(['query']);
    expect(question).toEqual({ query: '10.0.0.2' });
  });
});

describe('what a refusal says about other networks', () => {
  it('is read from the details of the error', () => {
    expect(
      answerFromDetails({ query: 'x', step: 'arp', network: null, also_in: [campus, branch] }),
    ).toEqual({ network: null, alsoIn: [campus, branch] });
    expect(answerFromDetails({ network: campus, also_in: [null] })).toEqual({
      network: campus,
      alsoIn: [null],
    });
  });

  it('is nothing for an error of another kind', () => {
    for (const details of [undefined, null, 'text', {}, { network: null }, { also_in: [] }, []]) {
      expect(answerFromDetails(details), JSON.stringify(details)).toBeNull();
    }
    expect(answerFromDetails({ network: { name: 'Campus' }, also_in: [] })).toBeNull();
  });
});
