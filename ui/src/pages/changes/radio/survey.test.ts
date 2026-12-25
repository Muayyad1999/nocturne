import { describe, expect, it } from 'vitest';
import { surveyResult } from '../../../../tests/support/radioChanges';
import { coverageText, stretches, surveyFinding } from './survey';

describe('what a survey may claim', () => {
  it('does not call silence quiet when it only hears what it can decode', () => {
    const nothing = surveyFinding(surveyResult({ networks: [] }));
    expect(nothing).toMatch(/^No network was decoded\. That is not the same as quiet/);
  });

  it('says that a list of networks is not the whole of the air', () => {
    expect(surveyFinding(surveyResult())).toBe(
      '3 networks decoded. Whatever cannot be decoded is not in this list.',
    );
  });

  it('claims a measurement only for a survey that measures', () => {
    const rows = [{ control_mhz: 5745, busy_pct: 12 }];
    expect(surveyFinding(surveyResult({ measures: 'usage', rows }))).toBe('How busy 1 frequency was, as measured.');
    expect(surveyFinding(surveyResult({ measures: 'spectrum', rows }))).toBe('The power on 1 frequency, as measured.');
    expect(surveyFinding(surveyResult({ measures: 'usage', rows: [] }))).toBe('It measured nothing.');
  });

  it('reads a failed survey as a failure, not as an empty one', () => {
    expect(surveyFinding(surveyResult({ ok: false, networks: [], error: 'the session was closed' }))).toBe(
      'The survey failed: the session was closed',
    );
    expect(surveyFinding(surveyResult({ ok: false, networks: [] }))).toBe('The survey failed.');
  });
});

describe('what a survey covers', () => {
  it('rules nothing out where its coverage cannot be told', () => {
    const unknown = { known: false, control_mhz: [] };
    expect(coverageText(unknown, 'before')).toMatch(/whatever it hears rules none of them out/);
    expect(coverageText(unknown, 'after')).toMatch(/what it did not hear rules none of them out/);
  });

  it('names the frequencies, and a long list by its stretches', () => {
    expect(coverageText({ known: true, control_mhz: [5745, 5765] }, 'before')).toBe(
      'It will cover 2 frequencies: 5745, 5765\u00a0MHz.',
    );
    const band = Array.from({ length: 25 }, (_value, index) => 5180 + index * 20);
    expect(stretches([...band, 5825])).toBe('5180–5660, 5825');
  });

  it('does not read an empty list as coverage', () => {
    expect(coverageText({ known: true, control_mhz: [] }, 'after')).toBe('It covered no frequency.');
  });
});
