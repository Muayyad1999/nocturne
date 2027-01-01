// @vitest-environment happy-dom
/**
 * What the signature asks for in the words of the change that is signed.
 *
 * A radio change brings its own: what approving lets happen, and what the
 * typed name stands for. Every other change keeps the bar's own sentences,
 * which count commands and speak of protected resources.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Plan } from '@/api/types/changes';
import type { NamedTarget } from './approval';
import { ApproveBar, type ApproveBarProps } from './ApproveBar';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const target = {
  deviceId: 'towera',
  name: 'TOWER-A',
  plan: {
    plan_hash: 'a1',
    commands: ['/interface wireless set wlan1 frequency=5795'],
    protected_hits: [{ kind: 'radio_only_path', subject: 'SW-1', command: '', why: 'It is reached across this link.' }],
  } as unknown as Plan,
} as NamedTarget;

function bar(over: Partial<ApproveBarProps> = {}): string {
  act(() =>
    root.render(
      <ApproveBar
        targets={[target]}
        risk="high"
        typed={new Map()}
        onTyped={() => undefined}
        review={{ seen: new Set<string>(), declared: false }}
        onDeclare={() => undefined}
        note=""
        onNote={() => undefined}
        onApprove={() => undefined}
        pending={false}
        error={null}
        {...over}
      />,
    ),
  );
  return host.textContent ?? '';
}

const disabled = () => [...host.querySelectorAll('button')].filter((button) => button.disabled).length;

describe('what is signed', () => {
  it('is a number of commands and a protected resource, for a change of configuration lines', () => {
    const text = bar();
    expect(text).toContain('Approving sends 1 command to 1 device at high risk');
    expect(text).toContain('This change touches a protected resource.');
    expect(text).toContain('1 protected resource on this device.');
    expect(text).toContain('to read the commands, or tick "I have reviewed the plans"');
    expect(host.querySelector('[data-testid="confirm-statement"]')).toBeNull();
  });

  it('is what the change says it is, where it says so, and the bar’s own sentences are not repeated under it', () => {
    const text = bar({
      lead: 'Approving lets Nocturne move TOWER-A to 5805/40 at high risk.',
      statement: { lead: 'Typing the name of TOWER-A confirms that you accept all of this:', points: ['The link is down now.', 'The list could not be read.'] },
      unread: 'Read the plan above again.',
    });
    expect(text).toContain('Approving lets Nocturne move TOWER-A to 5805/40 at high risk.');
    expect([...host.querySelectorAll('[data-testid="confirm-statement"] li')].map((point) => point.textContent)).toEqual([
      'The link is down now.',
      'The list could not be read.',
    ]);
    expect(host.querySelector('[data-testid="approve-blockers"]')?.textContent).toBe('Read the plan above again.');
    expect(text).not.toContain('Approving sends');
    expect(text).not.toContain('protected resource');
  });

  it('asks for the name either way: a statement that was read is not a name that was typed', () => {
    const statement = { lead: 'Typing the name confirms:', points: ['The link is down now.'] };
    const read = { seen: new Set(['a1']), declared: true };
    bar({ statement, review: read });
    expect(disabled()).toBe(2);
    bar({ statement, review: read, typed: new Map([['towera', 'TOWER-A']]) });
    expect(disabled()).toBe(0);
  });
});
