import { describe, expect, it } from 'vitest';
import type { ExampleInfo } from '@/api/types/lab';
import { deletionWords, listWords, nameHint, sizeWords } from './words';

const CAMPUS: ExampleInfo = {
  id: 'demo',
  name: 'Campus',
  description: '',
  nodes: 16,
  devices: 13,
  not_devices: ['Internet', 'Phone1', 'Printer1'],
  teaches: [],
};

describe('what a lab is made of', () => {
  it('tells nodes from devices, and does not when they are the same', () => {
    expect(sizeWords(CAMPUS)).toBe('16 nodes, 13 of them devices');
    expect(sizeWords({ nodes: 4, devices: 4 })).toBe('4 devices');
    expect(sizeWords({ nodes: 2, devices: 1 })).toBe('2 nodes, 1 of them a device');
    expect(sizeWords({ nodes: 1, devices: 0 })).toBe('1 node, none of them devices');
  });

  it('names the nodes that do not become devices', () => {
    expect(nameHint(CAMPUS)).toContain('here Internet, Phone1 and Printer1 do not');
    expect(nameHint({ ...CAMPUS, not_devices: ['Internet'] })).toContain('here Internet does not');
    expect(nameHint(undefined)).not.toContain('here');
  });

  it('says what goes with a lab that is deleted', () => {
    expect(deletionWords(CAMPUS)).toBe(
      'The lab, its 16 simulated nodes and everything collected from the 13 that are devices are removed. This cannot be undone.',
    );
    expect(deletionWords({ nodes: 0, devices: 0 })).toBe('The lab is removed. This cannot be undone.');
    expect(deletionWords({ nodes: 3, devices: 3 })).toContain('everything collected from them');
  });

  it('lists like a person', () => {
    expect(listWords([])).toBe('');
    expect(listWords(['A'])).toBe('A');
    expect(listWords(['A', 'B'])).toBe('A and B');
  });
});
