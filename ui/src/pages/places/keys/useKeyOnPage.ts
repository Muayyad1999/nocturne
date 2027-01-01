/** One key with a modifier for the whole page, wherever the focus is; never behind a dialog. */

import { useEffect, useEffectEvent } from 'react';
import { allowsGlobalShortcuts, matchesShortcut } from '@/lib/keyboard';

export function useKeyOnPage(shortcut: string, run: () => void): void {
  const pressed = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.repeat || !matchesShortcut(event, shortcut) || !allowsGlobalShortcuts(event.target)) return;
    // What is behind a dialog cannot be seen, and must not be written.
    if (document.querySelector('[aria-modal="true"]')) return;
    event.preventDefault();
    run();
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => pressed(event);
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [shortcut]);
}
