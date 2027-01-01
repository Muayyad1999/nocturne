/**
 * What the component tests of the device screens share: finding a control the
 * way a person does, by what it says, and using it. Tests only; nothing in the
 * application imports this.
 */

import { act } from 'react';

/** Lets the promises and timers that are due run, and React with them. */
export async function settle(): Promise<void> {
  await act(async () => {
    for (let turn = 0; turn < 8; turn += 1) await new Promise((done) => setTimeout(done, 0));
  });
}

/** What a `<label>` called `name` belongs to. */
function labelled(name: string, within: ParentNode): Element | null {
  const label = [...within.querySelectorAll('label')].find(
    (candidate) => candidate.childNodes[0]?.textContent === name || candidate.textContent === name,
  );
  return label?.htmlFor
    ? document.getElementById(label.htmlFor)
    : (label?.querySelector('input') ?? null);
}

/**
 * The control called `name`. Where a tick box and the field it switches on are
 * called the same, this is the field; {@link flip} is for the tick box.
 */
export function field(name: string, within: ParentNode = document): HTMLInputElement {
  const control =
    within.querySelector(`input[aria-label="${name}"], select[aria-label="${name}"]`) ??
    labelled(name, within);
  if (!control) throw new Error(`there is no field called “${name}”`);
  return control as HTMLInputElement;
}

/** The part of the form called `name`. */
export function group(name: string): Element {
  const found = document.querySelector(`[role="group"][aria-label="${name}"]`);
  if (!found) throw new Error(`there is no part called “${name}”`);
  return found;
}

/** What is said under a control: its hint, or what is wrong with it. */
export function said(control: HTMLElement): string {
  return document.getElementById(control.getAttribute('aria-describedby') ?? '')?.textContent ?? '';
}

/** Types over what a field holds, or chooses in a select. */
export async function type(name: string, value: string, within?: ParentNode): Promise<void> {
  const control = field(name, within);
  const select = control instanceof HTMLSelectElement;
  const prototype = select ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  act(() => {
    Object.getOwnPropertyDescriptor(prototype, 'value')?.set?.call(control, value);
    control.dispatchEvent(new Event(select ? 'change' : 'input', { bubbles: true }));
  });
  await settle();
}

/** Opens a list and takes the option called `option`. */
export async function choose(name: string, option: string): Promise<void> {
  act(() => {
    field(name).dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  });
  const found = [...document.querySelectorAll('[role="option"]')].find((candidate) =>
    candidate.textContent?.startsWith(option),
  );
  if (!(found instanceof HTMLElement)) throw new Error(`“${name}” has no option “${option}”`);
  act(() => found.click());
  await settle();
}

export function button(name: string): HTMLButtonElement {
  const found = [...document.querySelectorAll('button')].find(
    (candidate) => candidate.textContent?.trim() === name,
  );
  if (!found) throw new Error(`there is no button “${name}”`);
  return found;
}

/** Presses a button as a pointer does, which gives it the focus first. */
export async function press(name: string): Promise<void> {
  const found = button(name);
  act(() => {
    found.focus();
    found.click();
  });
  await settle();
}

/** Turns a switch or a tick box over. */
export async function flip(name: string): Promise<void> {
  const control = labelled(name, document);
  if (!(control instanceof HTMLElement)) throw new Error(`there is no switch called “${name}”`);
  act(() => {
    control.focus();
    control.click();
  });
  await settle();
}

/** Presses a key where the focus is. */
export async function key(name: string): Promise<void> {
  act(() => {
    (document.activeElement ?? document.body).dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }),
    );
  });
  await settle();
}
