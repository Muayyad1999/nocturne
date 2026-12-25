/**
 * A search field whose text is in the address too, so that what it finds can
 * be handed on.
 *
 * The field moves with every key. The address follows a moment after the last
 * one, or at once when the field is left: whatever was pressed instead asks
 * for an address as well, and a text that came late would take that back. A
 * text from elsewhere (a link, Back) is taken over into the field.
 */

import { useEffect, useEffectEvent, useRef, useState } from 'react';

export interface AddressedText {
  /** What is in the field. */
  text: string;
  setText: (text: string) => void;
  /** What was last written into the address, or came from it. */
  settled: string;
  /** Writes it now: for leaving the field, and for a text that is acted on at once. */
  settle: (text?: string) => void;
}

export interface AddressedTextOptions {
  /** How long after the last key the address follows. */
  delay: number;
  publish: (text: string) => void;
  /** What of the text counts: blanks around it, or not. */
  clean?: (text: string) => string;
}

const asTyped = (text: string) => text;

export function useAddressedText(
  address: string,
  { delay, publish, clean = asTyped }: AddressedTextOptions,
): AddressedText {
  const [text, setText] = useState(address);
  const [settled, setSettled] = useState(address);
  const [followed, setFollowed] = useState(address);
  if (followed !== address) {
    setFollowed(address);
    // What was written from here comes back as well, and more may have been typed by then.
    if (address !== settled) {
      setText(address);
      setSettled(address);
    }
  }

  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const settle = (now = text) => {
    clearTimeout(timer.current);
    const next = clean(now);
    if (next === settled) return;
    setSettled(next);
    publish(next);
  };

  const late = useEffectEvent(() => settle());
  useEffect(() => {
    timer.current = setTimeout(() => late(), delay);
    const cancel = () => clearTimeout(timer.current);
    // Back leaves the cursor where it is, so the field is left without being left.
    window.addEventListener('popstate', cancel);
    return () => {
      cancel();
      window.removeEventListener('popstate', cancel);
    };
  }, [text, delay]);

  return { text, setText, settled, settle };
}
