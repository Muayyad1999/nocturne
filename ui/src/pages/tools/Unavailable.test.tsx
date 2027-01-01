// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { RpcError, unknownOutcomeError } from '@/api/errors';
import { Refusal } from './Answer';
import { callFailure } from './probes';
import { ProbeFailure } from './Unavailable';

function words(element: React.ReactElement): string {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const host = document.createElement('div');
  const root = createRoot(host);
  act(() => root.render(element));
  const text = host.textContent ?? '';
  act(() => root.unmount());
  return text;
}

it('does not blame the target for a connection to Nocturne that broke', () => {
  const broken = words(<ProbeFailure failure={callFailure(unknownOutcomeError())} what="a ping of 192.0.2.1" />);
  expect(broken).toContain('No answer came back');
  expect(broken).toContain('says nothing about the target');
  expect(broken).not.toMatch(/Nothing answered in time|The engine called this/);

  const silent = words(<ProbeFailure failure={callFailure(new RpcError('timeout', 'no reply in 2 s'))} what="a ping" />);
  expect(silent).toContain('Nothing answered in time');
});

it('does not blame what was typed for it, either', () => {
  expect(words(<Refusal error={unknownOutcomeError()} />)).not.toContain('That input will not do');
  expect(words(<Refusal error={new RpcError('invalid', 'not an address')} />)).toContain('That input will not do');
});
