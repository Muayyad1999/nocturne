/**
 * What is being dragged. The browser keeps that to itself until it is let go,
 * and a place has to say before that whether it takes it.
 */

import { create } from 'zustand';
import type { Ref } from '@/api/types/places/door';

export interface Dragged {
  what: 'places' | 'things';
  items: readonly { ref: Ref; name: string }[];
}

export const useDragged = create<{ dragged: Dragged | null }>(() => ({ dragged: null }));

/** Our own kind, so that a line dragged into another program is its text and nothing of ours. */
const TYPE = 'application/x-nocturne-places';

export function startDrag(event: React.DragEvent, dragged: Dragged, line: string): void {
  event.dataTransfer.effectAllowed = 'move';
  event.dataTransfer.setData(TYPE, String(dragged.items.length));
  event.dataTransfer.setData('text/plain', line);
  if (dragged.items.length > 1) {
    // The browser shows the one row that was taken hold of.
    const label = document.createElement('div');
    label.textContent = `${dragged.items.length} ${dragged.what}`;
    label.style.cssText =
      'position:fixed;top:-100px;padding:4px 10px;border-radius:6px;background:var(--bg-4);color:var(--text-1);font:13px var(--font-ui)';
    document.body.append(label);
    event.dataTransfer.setDragImage(label, 12, 12);
    setTimeout(() => label.remove(), 0);
  }
  useDragged.setState({ dragged });
}

export const endDrag = () => useDragged.setState({ dragged: null });
