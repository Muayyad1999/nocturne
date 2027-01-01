/**
 * Brings a part of a screen to where it can be seen: with a movement, so that
 * the eye can follow where it went, and in one step for somebody who asked the
 * system for less motion. A browser asked to scroll smoothly by a script does
 * so for them as well, so it has to be asked for something else.
 */
export function bringIntoSight(
  element: Element | null | undefined,
  block: ScrollLogicalPosition,
): void {
  const still = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
  element?.scrollIntoView?.({ block, behavior: still ? 'auto' : 'smooth' });
}
