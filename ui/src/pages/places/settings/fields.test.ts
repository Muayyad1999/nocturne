import { describe, expect, it } from 'vitest';
import type { OwnField } from '../shared/useSettings';
import { fieldProblem, keyFor } from './fields';

const field = (key: string, name: string): OwnField => ({ key, name, kind: 'text' });

describe('a field of one’s own', () => {
  it('has a key of plain letters made from its name', () => {
    expect(keyFor('Cost centre / Dept.', [])).toBe('cost_centre_dept');
    expect(keyFor('Gebäude-Nr', [])).toBe('gebaude_nr');
  });

  it('gets another key where the first is taken, and one even for a name without plain letters', () => {
    expect(keyFor('Cost', [field('cost', 'Cost')])).toBe('cost_2');
    expect(keyFor('قسم', [])).toBe('field_1');
    expect(keyFor('قسم', [field('field_1', 'x')])).toBe('field_2');
  });

  it('needs a name of its own, and choices where there is to choose', () => {
    expect(fieldProblem(field('a', ' '), [])).toMatch(/needs a name/);
    expect(fieldProblem(field('a', 'Cost'), [field('b', 'cost ')])).toMatch(/already/);
    expect(fieldProblem({ key: 'a', name: 'Colour', kind: 'choice', choices: [] }, [])).toMatch(/choose/);
    expect(fieldProblem({ key: 'a', name: 'Colour', kind: 'choice', choices: ['red'] }, [])).toBeNull();
  });
});
