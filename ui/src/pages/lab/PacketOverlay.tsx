/**
 * The chosen event on the canvas: the way the packet took so far, the cable
 * it has just crossed with the packet moving along it, and the device it
 * happens at.
 *
 * Two layers, because one goes under the devices and one over them. Both are
 * drawn from the event the simulator recorded and the events it names as the
 * ones before it; a cable or a device that has left the lab is not drawn.
 */

import { Mail, X } from 'lucide-react';
import { type CSSProperties } from 'react';
import { useStore } from 'zustand';
import type { LinkView, PacketEvent } from '@/api/types/lab';
import { cx } from '@/lib/cx';
import { cableGeometry, NODE_H, NODE_W, type Point } from './model';
import { cablesOf, hopOf, setsOutFrom, STEP_MS, wayTo } from './packets';
import type { RecorderStore } from './recorder';
import styles from './PacketOverlay.module.css';

export interface PacketOverlayProps {
  store: RecorderStore;
  links: readonly LinkView[];
  /** Where a device is drawn right now, also while it is being dragged. */
  at: (node: number) => Point | undefined;
}

/** Under the devices: the cables of the packet's way. */
export function PacketWay({ store, links, at }: PacketOverlayProps) {
  const current = useStore(store, (recorder) => recorder.current);
  const events = useStore(store, (recorder) => (recorder.current ? recorder.recording.events : NONE));
  if (!current) return null;
  const crossed = new Set(cablesOf(wayTo(events, current)));
  return (
    <g className={styles.way} aria-hidden="true">
      {links.map((link) => {
        const a = at(link.a);
        const b = at(link.b);
        if (!crossed.has(link.id) || !a || !b) return null;
        const line = cableGeometry(a, b);
        return (
          <line
            key={link.id}
            x1={line.a.x}
            y1={line.a.y}
            x2={line.b.x}
            y2={line.b.y}
            data-packet-cable={link.id}
            data-now={current.link === link.id || undefined}
          />
        );
      })}
    </g>
  );
}

const NONE: readonly PacketEvent[] = [];

/** Over the devices: where the event happens, and the packet itself. */
export function PacketMark({ store, links, at }: PacketOverlayProps) {
  const current = useStore(store, (recorder) => recorder.current);
  const speed = useStore(store, (recorder) => recorder.speed);
  if (!current) return null;
  const hop = hopOf(current);
  const here = at(hop.at);
  if (!here) return null;

  const link = hop.crossing && links.find((candidate) => candidate.id === hop.crossing?.link);
  const other = link && at(link.a === hop.at ? link.b : link.a);
  let from: Point | null = null;
  // Above the device where it is not on a cable, so that its icon is seen.
  let to: Point = { x: here.x, y: here.y - NODE_H / 2 };
  if (link && hop.crossing && other) {
    const sender = setsOutFrom(link, hop.crossing.from) === 'a' ? at(link.a) : at(link.b);
    const receiver = setsOutFrom(link, hop.crossing.from) === 'a' ? at(link.b) : at(link.a);
    if (sender && receiver) {
      const line = cableGeometry(sender, receiver);
      from = line.a;
      to = line.b;
    }
  }

  return (
    <g className={styles.mark} data-kind={hop.kind} data-packet-at={hop.at} aria-hidden="true">
      <rect
        className={styles.halo}
        x={here.x - NODE_W / 2 - 4}
        y={here.y - NODE_H / 2 - 4}
        width={NODE_W + 8}
        height={NODE_H + 8}
        rx={13}
      />
      <g
        // Another event is another walk, and begins at its own beginning.
        key={hop.seq}
        className={cx(styles.packet, from !== null && styles.moving)}
        style={
          {
            transform: `translate(${to.x}px, ${to.y}px)`,
            '--from': from ? `translate(${from.x}px, ${from.y}px)` : undefined,
            '--walk': `${Math.round((STEP_MS * 0.8) / speed)}ms`,
          } as CSSProperties
        }
      >
        <circle r={11} />
        {hop.kind === 'dropped' ? (
          <X x={-7} y={-7} width={14} height={14} strokeWidth={3} />
        ) : (
          <Mail x={-6.5} y={-6.5} width={13} height={13} strokeWidth={2.2} />
        )}
      </g>
    </g>
  );
}
