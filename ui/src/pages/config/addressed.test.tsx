// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAddressedText } from './addressed';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;
const publish = vi.fn();

function Field({ address, clean }: { address: string; clean?: (text: string) => string }) {
  const { text, setText, settled, settle } = useAddressedText(address, { delay: 200, publish, clean });
  return (
    <>
      <input value={text} onChange={(event) => setText(event.target.value)} onBlur={() => settle()} />
      <output>{settled}</output>
    </>
  );
}

const trim = (text: string) => text.trim();
const show = (address: string, clean?: (text: string) => string) =>
  act(() => root.render(<Field address={address} clean={clean} />));
const field = () => host.querySelector('input') as HTMLInputElement;
const settled = () => host.querySelector('output')?.textContent;
const type = (value: string) =>
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field(), value);
    field().dispatchEvent(new Event('input', { bubbles: true }));
  });
const leave = () => act(() => void field().dispatchEvent(new FocusEvent('focusout', { bubbles: true })));
const wait = (ms: number) => act(() => void vi.advanceTimersByTime(ms));

beforeEach(() => {
  vi.useFakeTimers();
  publish.mockReset();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe('a field whose text is in the address', () => {
  it('writes itself there a moment after the last key, not with every one', () => {
    show('');
    type('v');
    wait(150);
    type('vl');
    wait(150);
    expect(publish).not.toHaveBeenCalled();
    wait(50);
    expect(publish).toHaveBeenCalledExactlyOnceWith('vl');
  });

  it('writes itself there before whatever is pressed next, and not once more after it', () => {
    show('');
    type('vlan');
    leave();
    expect(publish).toHaveBeenCalledExactlyOnceWith('vlan');
    wait(1000);
    expect(publish).toHaveBeenCalledOnce();
  });

  it('does not take Back back', () => {
    show('');
    type('vlan');
    act(() => void window.dispatchEvent(new PopStateEvent('popstate')));
    wait(1000);
    expect(publish).not.toHaveBeenCalled();
  });

  it('keeps what was typed while the address was still on its way', () => {
    show('');
    type('ip');
    wait(200);
    type('ip a');
    // Only now the address says what was written into it.
    show('ip');
    expect(field().value).toBe('ip a');
  });

  it('takes over a text that comes from elsewhere', () => {
    show('vlan 10');
    type('vlan 20');
    wait(200);
    show('vlan 20');
    show('ntp server');
    expect(field().value).toBe('ntp server');
    expect(settled()).toBe('ntp server');
    wait(1000);
    expect(publish).toHaveBeenCalledExactlyOnceWith('vlan 20');
  });

  it('leaves a blank at the end in the field, although it does not count', () => {
    show('', trim);
    type('ip ');
    wait(200);
    expect(publish).toHaveBeenCalledExactlyOnceWith('ip');
    show('ip', trim);
    expect(field().value).toBe('ip ');
    expect(settled()).toBe('ip');
  });
});
