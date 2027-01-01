/**
 * The list of events: one line each, as many as the lab keeps.
 *
 * It follows the newest while it stands at its end. Anywhere else what is
 * being read stays where it is on the screen, also while the oldest lines go
 * to make room and when a filter changes what is around it.
 */

import { useVirtualizer } from '@tanstack/react-virtual';
import { ArrowDown } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { PacketEvent } from '@/api/types/lab';
import { IconButton } from '@/design/Button';
import { KIND_WORD, packetTime, placeOf, summaryBeside } from './packets';
import styles from './Packets.module.css';

/** One event, one line. Must match `.row` in the stylesheet. */
const ROW = 24;
const AT_END = 8;

export interface PacketListProps {
  events: readonly PacketEvent[];
  /** The number of the event being looked at. */
  current: number | null;
  nameOf: (node: number) => string;
  onPick: (event: PacketEvent) => void;
  /** Shown instead of the lines when there are none. */
  empty: ReactNode;
}

const optionId = (seq: number) => `packet-event-${seq}`;

export function PacketList({ events, current, nameOf, onPick, empty }: PacketListProps) {
  const scroller = useRef<HTMLDivElement>(null);
  const [following, setFollowing] = useState(true);
  /** The line at the top of the view, and how far it is scrolled under it. */
  const anchor = useRef<{ seq: number; under: number } | null>(null);
  const lastTop = useRef(0);

  const virtualizer = useVirtualizer({
    count: events.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 16,
  });

  const remember = () => {
    const element = scroller.current;
    if (!element) return;
    lastTop.current = element.scrollTop;
    const index = Math.floor(element.scrollTop / ROW);
    const event = events[index];
    anchor.current = event ? { seq: event.seq, under: element.scrollTop - index * ROW } : null;
  };

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    if (following) element.scrollTop = element.scrollHeight;
    else if (anchor.current) {
      element.scrollTop = placeOf(events, anchor.current.seq) * ROW + anchor.current.under;
    }
    lastTop.current = element.scrollTop;
  }, [events, following]);

  // The box changes its size with the window and with what is under it.
  useEffect(() => {
    const element = scroller.current;
    if (!element || !following || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      element.scrollTop = element.scrollHeight;
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [following]);

  const place = current === null ? -1 : placeOf(events, current);
  const chosen = current !== null && events[place]?.seq === current ? place : -1;

  // The event being looked at is kept in view while it is stepped or played.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element || chosen < 0) return;
    const top = chosen * ROW;
    const seen = top >= element.scrollTop && top + ROW <= element.scrollTop + element.clientHeight;
    if (seen) return;
    setFollowing(false);
    element.scrollTop = Math.max(0, top - element.clientHeight / 2);
    remember();
    // Only when another event is chosen, and not when lines come and go.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current]);

  const onScroll = () => {
    const element = scroller.current;
    if (!element) return;
    const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
    // Only a scroll upwards is somebody leaving the end; the end itself moves
    // whenever lines are added.
    if (distance <= AT_END) setFollowing(true);
    else if (element.scrollTop < lastTop.current - 1) setFollowing(false);
    remember();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? ROW) / ROW) - 1);
    // Without a chosen event the keys begin at the end that is on the screen.
    const from = chosen >= 0 ? chosen : events.length;
    const to =
      event.key === 'ArrowUp'
        ? from - 1
        : event.key === 'ArrowDown'
          ? from + 1
          : event.key === 'PageUp'
            ? from - page
            : event.key === 'PageDown'
              ? from + page
              : event.key === 'Home'
                ? 0
                : event.key === 'End'
                  ? events.length - 1
                  : null;
    if (to === null) return;
    event.preventDefault();
    const picked = events[Math.min(events.length - 1, Math.max(0, to))];
    if (picked) onPick(picked);
  };

  return (
    <div className={styles.listFrame}>
      <div className={styles.listHead} aria-hidden="true">
        <span>Time</span>
        <span>Device</span>
        <span>Protocol</span>
        <span>What happened</span>
      </div>
      <div
        className={styles.scroller}
        ref={scroller}
        onScroll={onScroll}
        onKeyDown={onKeyDown}
        role="listbox"
        tabIndex={0}
        aria-label="Recorded packets"
        {...(chosen >= 0 && current !== null ? { 'aria-activedescendant': optionId(current) } : {})}
      >
        {events.length === 0 ? (
          <div className={styles.empty}>{empty}</div>
        ) : (
          <div className={styles.rows} style={{ height: virtualizer.getTotalSize() }} role="presentation">
            {virtualizer.getVirtualItems().map((item) => {
              const event = events[item.index];
              if (!event) return null;
              return (
                <div
                  key={event.seq}
                  id={optionId(event.seq)}
                  role="option"
                  aria-selected={event.seq === current}
                  aria-setsize={events.length}
                  aria-posinset={item.index + 1}
                  className={styles.row}
                  data-kind={event.kind}
                  style={{ transform: `translateY(${item.start}px)` }}
                  onClick={() => onPick(event)}
                >
                  <span className={styles.time}>{packetTime(event.time)}</span>
                  <span className={styles.device}>{nameOf(event.at)}</span>
                  <span className={styles.protocol}>{event.protocol}</span>
                  <span className={styles.what} title={event.summary}>
                    <b>{KIND_WORD[event.kind]}</b> {summaryBeside(event)}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>
      {!following && events.length > 0 && (
        <IconButton
          size="sm"
          icon={ArrowDown}
          aria-label="To the newest"
          className={styles.newest}
          onClick={() => setFollowing(true)}
        />
      )}
    </div>
  );
}
