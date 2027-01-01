/** The rows below one another; of very many only those in sight are drawn. */

import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import { useEffect, useRef, type ReactNode } from 'react';
import styles from './SetBuildings.module.css';

const VIRTUALIZE_ABOVE = 150;
const ROW_PX = 36;

export interface SheetListProps {
  keys: readonly string[];
  /** The row that is being worked on: it is always there, also out of sight. */
  active: string | null;
  head: ReactNode;
  row: (key: string, index: number) => ReactNode;
  /** Instead of rows. */
  empty?: ReactNode;
}

export function SheetList({ keys, active, head, row, empty }: SheetListProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const isVirtual = keys.length > VIRTUALIZE_ABOVE;
  const activeIndex = active === null ? -1 : keys.indexOf(active);
  const virtualizer = useVirtualizer({
    count: keys.length,
    enabled: isVirtual,
    getScrollElement: () => scrollRef.current,
    getItemKey: (index) => keys[index] ?? index,
    estimateSize: () => ROW_PX,
    overscan: 10,
    // The head stands above the rows in the same scrolled box, which the
    // arithmetic does not know: without it the row one types in would be just
    // below the edge. And one more row, to see what comes next.
    scrollPaddingEnd: 2 * ROW_PX,
    scrollPaddingStart: ROW_PX,
    // Its field has the focus and maybe a half typed name: scrolled away, it
    // must not be gone when one comes back.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      return activeIndex < 0 || shown.includes(activeIndex)
        ? shown
        : [...shown, activeIndex].sort((a, b) => a - b);
    },
  });

  useEffect(() => {
    if (isVirtual && activeIndex >= 0) virtualizer.scrollToIndex(activeIndex);
    // Only when the row changes: scrolling by hand is not to be undone.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeIndex, isVirtual]);

  return (
    <div className={styles.scroll} ref={scrollRef}>
      <div role="table" aria-label="Switches and their buildings" aria-rowcount={keys.length + 1} className={styles.sheet}>
        {head}
        {empty}
        {isVirtual ? (
          <div role="rowgroup" className={styles.virtual} style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => (
              <div
                key={item.key}
                ref={virtualizer.measureElement}
                data-index={item.index}
                role="presentation"
                className={styles.virtualRow}
                style={{ transform: `translateY(${item.start}px)` }}
              >
                {row(keys[item.index] ?? '', item.index)}
              </div>
            ))}
          </div>
        ) : (
          <div role="rowgroup">{keys.map((key, index) => row(key, index))}</div>
        )}
      </div>
    </div>
  );
}
