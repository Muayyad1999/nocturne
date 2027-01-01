// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest';
import type { Tone } from '@/api/types/places/door';
import { ToneSign } from './state';
import { mount, unmount } from './testingDom';

afterEach(unmount);

describe('the sign of how something is', () => {
  it('is a question mark where nobody knows, and never the dot of what was asked', () => {
    const signs = (['ok', 'warn', 'bad', 'quiet', 'unknown'] satisfies Tone[]).map((tone) => {
      const at = mount(<ToneSign tone={tone} />);
      const html = at.innerHTML;
      const isQuestion = at.querySelector('svg.lucide-circle-question-mark') !== null;
      unmount();
      return { tone, html, isQuestion };
    });
    expect(signs.filter((sign) => sign.isQuestion).map((sign) => sign.tone)).toEqual(['unknown']);
    expect(new Set(signs.map((sign) => sign.html)).size).toBe(signs.length);
  });
});
