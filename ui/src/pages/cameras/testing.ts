/** Rows for the tests of this folder, as the engine answers them. */

import type { CameraRow } from '@/api/types/cameras/list';
import type { Where } from '@/api/types/cameras/place';

export function whereOf(part: Partial<Where> = {}): Where {
  return {
    line: 'SW-B2 Gi1/0/7 · Building B',
    word: 'port',
    exact: true,
    building: { name: 'Building B', sure: true, from: 'switch' },
    switch: { device_id: 'sw-b2', name: 'SW-B2', port: 'Gi1/0/7' },
    ...part,
  };
}

export function rowOf(name: string, part: Partial<CameraRow> = {}): CameraRow {
  return {
    device_id: name.toLowerCase(),
    rev: 1,
    name,
    kind: 'camera',
    state: 'in_use',
    tags: [],
    word: 'answers',
    says: 'Answers, a minute ago',
    sentence: `${name} (camera), Building B, switch SW-B2, port Gi1/0/7.`,
    tone: 'ok',
    where: whereOf(),
    ...part,
  };
}
