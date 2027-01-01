// @vitest-environment happy-dom
/** Buttons that may not be available, and what is said beside them. */

import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RadioStatusSummary } from '@/api/types/radio';
import { control, mount, press, text, unmount } from '../../../../tests/support/radioScreen';
import { AskButtons, HeldBy, Notices, type Asking } from './parts';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);

afterEach(unmount);

describe('a button that is not available', () => {
  const entries = (survey: string | null, drill: string | null) => [
    { label: 'Survey', why: survey, onClick: vi.fn() },
    { label: 'Test', why: drill, onClick: vi.fn() },
  ];
  const reasonOf = (name: string) =>
    document.getElementById(control(name).getAttribute('aria-describedby') ?? '')?.textContent ?? null;

  it('has its reason beside it, in sight and as its description', async () => {
    await mount(<AskButtons entries={entries('It is not reached directly.', null)} />);
    expect((control('Survey') as HTMLButtonElement).disabled).toBe(true);
    expect(reasonOf('Survey')).toBe('It is not reached directly.');
    expect(reasonOf('Test')).toBeNull();
  });

  it('shares the sentence with its neighbour when one thing stops both', async () => {
    await mount(<AskButtons entries={entries('It does not answer.', 'It does not answer.')} />);
    expect(text()).toBe('SurveyTestIt does not answer.');
    expect(reasonOf('Survey')).toBe('It does not answer.');
    expect(reasonOf('Test')).toBe('It does not answer.');
  });

  it('keeps its own when the neighbour is stopped by something else', async () => {
    await mount(<AskButtons entries={entries('It is not reached directly.', 'It does not answer.')} />);
    expect([reasonOf('Survey'), reasonOf('Test')]).toEqual(['It is not reached directly.', 'It does not answer.']);
  });

  it('is no obstacle to the one that is', async () => {
    const both = entries('It is not reached directly.', null);
    await mount(<AskButtons entries={both} />);
    await press('Test');
    expect(both[1]?.onClick).toHaveBeenCalledOnce();
  });
});

describe('what the feature cannot do by itself', () => {
  const answered = (data: RadioStatusSummary): Asking<RadioStatusSummary> => ({ data, error: null, dataUpdatedAt: 0, refetch: () => undefined });
  const status: RadioStatusSummary = {
    links: 2,
    proposals: 0,
    held: 0,
    in_probation: 0,
    unverified: [],
    planned: [{ link_id: 'a', change_id: 'ch-1', what: 'move A back to 5755/40', why: 'the link did worse than before' }],
    refused: [{ link_id: 'b', what: 'move B back to 5190/40', why: 'its list does not allow that channel now', what_to_do: 'choose another channel by hand' }],
    alerts: [{ link_id: 'a', severity: 'high', text: 'the slave has not come back since the move', at: 0 }],
  };

  it('is told on the page of the link it is about, and not on another’s', async () => {
    await mount(<Notices status={answered(status)} linkId="a" />);
    expect(text()).toContain('Planned, and waiting for you: move A back to 5755/40');
    expect(text()).not.toContain('Could not be planned');
    unmount();
    await mount(<Notices status={answered(status)} linkId="b" />);
    expect(text()).toContain('Could not be planned: move B back to 5190/40Its list does not allow that channel now.Choose another channel by hand.');
    expect(text()).not.toContain('Planned, and waiting');
  });

  it('includes the alerts of a build that raises none: they would be told nowhere else', async () => {
    await mount(<Notices status={answered(status)} nameOf={(id) => id} />);
    expect(text()).toContain('This build raises no alerts, so these are told here and nowhere else');
    expect(text()).toContain('The slave has not come back since the move.');
  });

  it('is nothing where there is nothing to say', async () => {
    await mount(<Notices status={answered({ ...status, planned: [], refused: [], alerts: undefined })} />);
    expect(text()).toBe('');
  });
});

describe('a link that is held without a reason', () => {
  it('says that none was given, and does not look like one that is not held', async () => {
    await mount(<HeldBy reasons={[]} />);
    expect(text()).toBe('Held: nothing is done with this linkThe backend gave no reason.');
  });
});
