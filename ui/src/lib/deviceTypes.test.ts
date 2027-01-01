import { describe, expect, it } from 'vitest';
import { commandLineTypes } from './deviceTypes';

const TYPES = [
  { id: 'cisco_ios' },
  { id: 'dahua_camera', kind: 'camera' as const },
  { id: 'dahua_recorder', kind: 'recorder' as const },
  { id: 'generic' },
];

describe('commandLineTypes', () => {
  it('offers no camera and no recorder for a switch', () => {
    expect(commandLineTypes(TYPES).map((type) => type.id)).toEqual(['cisco_ios', 'generic']);
  });

  it('keeps the type a device already has', () => {
    expect(commandLineTypes(TYPES, 'dahua_camera').map((type) => type.id)).toEqual([
      'cisco_ios',
      'dahua_camera',
      'generic',
    ]);
  });

  it('has nothing to offer before the list is there', () => {
    expect(commandLineTypes(undefined, 'generic')).toEqual([]);
  });
});
