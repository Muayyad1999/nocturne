/**
 * The tree of places. One row a place; its sign says how things are in it.
 *
 * The focus stays on the tree itself and one row is the current one
 * (`aria-activedescendant`): of a thousand rows only those in sight are
 * drawn, and a row that is not drawn cannot hold the focus. Enter opens it,
 * Space and Shift select, a letter does what its button does, and Alt with an
 * arrow does what dragging does.
 */

import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import { ChevronRight, Ellipsis, FlaskConical, Archive, Star } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref as ReactRef,
} from 'react';
import type { Ref } from '@/api/types/places/door';
import { IconButton } from '@/design/Button';
import { contextMenuPoint } from '@/design/ContextMenu';
import { Icon } from '@/design/Icon';
import { MenuPopup, type MenuEntry } from '@/design/Menu';
import type { AnchorPoint } from '@/design/overlay/useFloating';
import { formatCount, plural } from '@/lib/format';
import { dayOf } from '../shared/days';
import { type Dragged, endDrag, startDrag, useDragged } from '../shared/drag';
import { PLACE_KINDS } from '../shared/kinds';
import { type Placed, wayTo } from '../shared/places';
import { ToneSign, toneWords } from '../shared/state';
import { apart, middle } from '../shared/text';
import { Name } from '../shared/Way';
import type { GroupLine, PlaceTreeLine, TreeLine } from './lines';
import styles from './Tree.module.css';

/** Where something would go if it were let go now. */
export interface Drop {
  over: Placed;
  how: 'into' | 'before' | 'after';
}

export interface TreeHandle {
  /** With a place, that one becomes the current row: what was just made. */
  focus: (at?: Ref) => void;
  /** After a field in it was closed: only if nobody went somewhere else meanwhile. */
  focusIfFree: (at?: Ref) => void;
}

export interface TreeProps {
  lines: readonly TreeLine[];
  /** The place the page beside it shows. */
  opened: Placed | undefined;
  onOpen: (placed: Placed) => void;
  onToggle: (key: string, open: boolean) => void;
  selected: ReadonlySet<Ref>;
  onSelect: (selected: ReadonlySet<Ref>) => void;
  favourites: ReadonlySet<Ref>;
  /** What the letters and the menu are about; null while that is not in the list yet. */
  onCurrent: (placed: Placed | null | undefined) => void;
  menu: (placed: Placed) => readonly MenuEntry[];
  /** F2, as everywhere else. */
  onRename: (placed: Placed) => void;
  /** Nudged with Alt and an arrow: before the one above, after the one below, out, or in. */
  onNudge: (placed: Placed, way: 'up' | 'down' | 'in' | 'out') => void;
  onDrop: (dragged: Dragged, drop: Drop) => void;
  /** The name of this place is being changed: what stands instead of it. */
  editing: { ref: Ref; field: ReactNode } | undefined;
  /** A new place is being written: under this one, or at the top. */
  making: { under: Ref | null; field: ReactNode } | undefined;
  ref?: ReactRef<TreeHandle>;
}

const VIRTUALIZE_ABOVE = 200;
const ROW_PX = 30;
/** A place that is shut opens when something is held over it for so long. */
const OPEN_AFTER_MS = 700;
/** How long what was just made is waited for, when the list with it is late. */
const AWAIT_MS = 5_000;

export function Tree({
  lines,
  opened,
  onOpen,
  onToggle,
  selected,
  onSelect,
  favourites,
  onCurrent,
  menu,
  onRename,
  onNudge,
  onDrop,
  editing,
  making,
  ref,
}: TreeProps) {
  const treeRef = useRef<HTMLDivElement>(null);
  const id = useId();
  const [current, setCurrent] = useState<string | null>(null);
  // What was just made and is in no list yet. Until it is, no row is the
  // current one: the next F2 is meant for it, and not for another place.
  const [awaited, setAwaited] = useState<string | null>(null);
  const goToMade = (to: Ref | undefined) => {
    if (to === undefined) return;
    setCurrent(to);
    setAwaited(to);
  };
  const [menuAt, setMenuAt] = useState<{ point: AnchorPoint; placed: Placed } | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const anchor = useRef<string | null>(null);
  const openTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useImperativeHandle(ref, () => ({
    focus: (to) => {
      goToMade(to);
      treeRef.current?.focus();
    },
    focusIfFree: (to) => {
      goToMade(to);
      // Closed with a key: the next key is already one of the tree.
      if (treeRef.current?.contains(document.activeElement)) {
        treeRef.current.focus();
        return;
      }
      // A press elsewhere closes the field too, and the focus arrives there
      // only after this.
      setTimeout(() => {
        if (document.activeElement === null || document.activeElement === document.body) treeRef.current?.focus();
      });
    },
  }));

  const at = lines.findIndex((line) => line.key === current);
  const line = lines[at];
  const isThere = at >= 0;
  const isAwaited = awaited !== null && current === awaited && !isThere;
  const report = line?.line === 'place' ? line.placed : isAwaited ? null : undefined;
  useLayoutEffect(() => onCurrent(report), [onCurrent, report]);

  // What is opened elsewhere (a link, another tab's address) is the current
  // row here too; so is the first one, for whoever comes with the Tab key.
  // It can be in the list later than it is opened, after what it is in was
  // unfolded.
  const openedRef = opened?.row.ref;
  const openedAt = opened ? lines.findIndex((one) => one.key === opened.row.ref) : -1;
  const isOpenedThere = openedAt >= 0;
  const arrivedAt = useRef<Ref | undefined>(undefined);
  useEffect(() => {
    if (openedRef === undefined) arrivedAt.current = undefined;
    // Once for each: folded away and back, the cursor stays where it is.
    else if (isOpenedThere && arrivedAt.current !== openedRef) {
      arrivedAt.current = openedRef;
      setCurrent(openedRef);
    }
  }, [openedRef, isOpenedThere]);
  useEffect(() => {
    if (awaited === null) return;
    if (!isAwaited) {
      setAwaited(null);
      return;
    }
    const timer = setTimeout(() => setAwaited(null), AWAIT_MS);
    return () => clearTimeout(timer);
  }, [awaited, isAwaited]);
  const isGone = current !== null && !isThere && !isAwaited;
  const first = lines[0]?.key ?? null;
  useEffect(() => {
    if (current === null || isGone) setCurrent(openedRef !== undefined && lines.some((one) => one.key === openedRef) ? openedRef : first);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isGone, first]);

  const isVirtual = lines.length > VIRTUALIZE_ABOVE;
  const editingAt = editing ? lines.findIndex((one) => one.key === editing.ref) : -1;
  const virtualizer = useVirtualizer({
    count: lines.length,
    enabled: isVirtual,
    getScrollElement: () => treeRef.current,
    getItemKey: (index) => lines[index]?.key ?? index,
    estimateSize: () => ROW_PX,
    overscan: 12,
    // A half typed name is not lost by scrolling.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      return editingAt < 0 || shown.includes(editingAt) ? shown : [...shown, editingAt].sort((a, b) => a - b);
    },
  });

  const show = useCallback(
    (index: number) => {
      if (index < 0) return;
      if (isVirtual) virtualizer.scrollToIndex(index);
      else treeRef.current?.querySelector(`[data-index="${index}"]`)?.scrollIntoView({ block: 'nearest' });
    },
    [isVirtual, virtualizer],
  );
  useEffect(() => {
    show(openedAt);
    // Only when another place is opened: scrolling by hand is not undone.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openedRef, isOpenedThere]);

  const goTo = (index: number, extend = false) => {
    const next = lines[Math.max(0, Math.min(lines.length - 1, index))];
    if (!next) return;
    if (extend) {
      anchor.current ??= current;
      selectRange(anchor.current, next.key);
    } else if (selected.size > 0) onSelect(new Set());
    if (!extend) anchor.current = null;
    setCurrent(next.key);
    show(lines.indexOf(next));
  };

  const selectRange = (from: string | null, to: string) => {
    const a = lines.findIndex((one) => one.key === from);
    const b = lines.findIndex((one) => one.key === to);
    if (a < 0 || b < 0) return;
    onSelect(
      new Set(
        lines
          .slice(Math.min(a, b), Math.max(a, b) + 1)
          .filter((one) => one.line === 'place')
          .map((one) => one.key),
      ),
    );
  };

  const toggleSelected = (key: string) => {
    const next = new Set(selected);
    if (!next.delete(key)) next.add(key);
    onSelect(next);
    anchor.current = key;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // A name being written in a row is not a key of the tree.
    if (event.target !== event.currentTarget || !line) return;
    const { key } = event;
    const placed = line.line === 'place' ? line.placed : undefined;
    if (event.altKey && placed) {
      const way = { ArrowUp: 'up', ArrowDown: 'down', ArrowRight: 'in', ArrowLeft: 'out' }[key] as
        | 'up'
        | 'down'
        | 'in'
        | 'out'
        | undefined;
      if (!way) return;
      onNudge(placed, way);
    } else if (event.ctrlKey || event.metaKey) {
      if (key.toLowerCase() !== 'a') return;
      onSelect(new Set(lines.filter((one) => one.line === 'place').map((one) => one.key)));
    } else if (event.altKey) return;
    else if (key === 'ArrowDown') goTo(at + 1, event.shiftKey);
    else if (key === 'ArrowUp') goTo(at - 1, event.shiftKey);
    else if (key === 'Home') goTo(0, event.shiftKey);
    else if (key === 'End') goTo(lines.length - 1, event.shiftKey);
    else if (key === 'PageDown') goTo(at + 15, event.shiftKey);
    else if (key === 'PageUp') goTo(at - 15, event.shiftKey);
    else if (key === 'ArrowRight') {
      if (line.isOpen) goTo(at + 1);
      else if (line.line === 'group' || line.hasChildren) onToggle(line.key, true);
    } else if (key === 'ArrowLeft') {
      if (line.isOpen) onToggle(line.key, false);
      else if (placed?.parent) goTo(lines.findIndex((one) => one.key === placed.parent?.row.ref));
    } else if (key === 'Enter') {
      if (placed) onOpen(placed);
      else onToggle(line.key, !line.isOpen);
    } else if (key === ' ') {
      if (placed) toggleSelected(line.key);
      else onToggle(line.key, !line.isOpen);
    } else if (key === 'F2' && placed && !placed.closed) onRename(placed);
    else if (key === 'Escape' && selected.size > 0) onSelect(new Set());
    else if ((key === 'ContextMenu' || (key === 'F10' && event.shiftKey)) && placed) {
      const row = treeRef.current?.querySelector(`[data-index="${at}"]`)?.getBoundingClientRect();
      if (!row) return;
      setMenuAt({ placed, point: { x: row.left + 48, y: row.bottom } });
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };

  const onRowClick = (event: MouseEvent, one: PlaceTreeLine) => {
    treeRef.current?.focus({ preventScroll: true });
    if (event.shiftKey) selectRange(anchor.current ?? current, one.key);
    else if (event.ctrlKey || event.metaKey) toggleSelected(one.key);
    else {
      if (selected.size > 0) onSelect(new Set());
      anchor.current = one.key;
      onOpen(one.placed);
    }
    setCurrent(one.key);
  };

  // --------------------------------------------------------------- dragging

  const dragStart = (event: DragEvent, placed: Placed) => {
    const isOneOfMany = selected.has(placed.row.ref) && selected.size > 1;
    const taken = isOneOfMany
      ? lines.filter((one) => one.line === 'place' && selected.has(one.key)).map((one) => (one as PlaceTreeLine).placed)
      : [placed];
    startDrag(
      event,
      { what: 'places', items: taken.map((one) => ({ ref: one.row.ref, name: one.row.name })) },
      taken.map(wayTo).join('\n'),
    );
  };

  const dropAt = (event: DragEvent, placed: Placed): Drop | null => {
    const { dragged } = useDragged.getState();
    if (!dragged || placed.closed) return null;
    if (dragged.what === 'things') return { over: placed, how: 'into' };
    // Into itself, or into something in it: there is no such place.
    const isItself = dragged.items.some(({ ref: one }) => {
      for (let up: Placed | undefined = placed; up; up = up.parent) if (up.row.ref === one) return true;
      return false;
    });
    if (isItself) return null;
    const box = event.currentTarget.getBoundingClientRect();
    const part = (event.clientY - box.top) / box.height;
    return { over: placed, how: part < 0.25 ? 'before' : part > 0.75 && !isOpenOf(lines, placed) ? 'after' : 'into' };
  };

  const dragOver = (event: DragEvent, one: PlaceTreeLine) => {
    const next = dropAt(event, one.placed);
    if (next?.over !== drop?.over) {
      clearTimeout(openTimer.current);
      if (next && one.hasChildren && !one.isOpen) {
        openTimer.current = setTimeout(() => onToggle(one.key, true), OPEN_AFTER_MS);
      }
    }
    if (!next) {
      if (drop) setDrop(null);
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = 'move';
    if (next.over !== drop?.over || next.how !== drop.how) setDrop(next);
  };
  const letGo = () => {
    clearTimeout(openTimer.current);
    setDrop(null);
  };
  useEffect(() => () => clearTimeout(openTimer.current), []);

  // ------------------------------------------------------------------- rows

  const drawn = (one: TreeLine, index: number) =>
    one.line === 'group' ? (
      <GroupRow
        key={one.key}
        id={`${id}-${index}`}
        index={index}
        line={one}
        isCurrent={one.key === current}
        onToggle={() => {
          setCurrent(one.key);
          onToggle(one.key, !one.isOpen);
        }}
      />
    ) : (
      <div key={one.key} role="none">
        <div
          id={`${id}-${index}`}
          role="treeitem"
          aria-level={one.depth + 1}
          aria-expanded={one.hasChildren ? one.isOpen : undefined}
          aria-selected={selected.has(one.key)}
          aria-current={one.placed === opened ? 'page' : undefined}
          aria-label={labelOf(one.placed)}
          className={styles.row}
          data-index={index}
          data-place={one.placed.row.id}
          data-current={one.key === current || undefined}
          data-opened={one.placed === opened || undefined}
          data-selected={selected.has(one.key) || undefined}
          data-closed={one.placed.closed || undefined}
          data-drop={drop?.over === one.placed ? drop.how : undefined}
          style={{ '--depth': one.depth } as React.CSSProperties}
          draggable={editing?.ref !== one.key && !one.placed.closed}
          onDragStart={(event) => dragStart(event, one.placed)}
          onDragEnd={() => {
            endDrag();
            letGo();
          }}
          onDragOver={(event) => dragOver(event, one)}
          onDragLeave={letGo}
          onDrop={(event) => {
            const { dragged } = useDragged.getState();
            const where = dropAt(event, one.placed);
            event.preventDefault();
            endDrag();
            letGo();
            if (dragged && where) onDrop(dragged, where);
          }}
          onClick={(event) => onRowClick(event, one)}
          onContextMenu={(event) => {
            event.preventDefault();
            setCurrent(one.key);
            setMenuAt({ placed: one.placed, point: contextMenuPoint(event) });
          }}
        >
          <span
            className={styles.chevron}
            data-open={one.isOpen || undefined}
            data-none={!one.hasChildren || undefined}
            aria-hidden="true"
            onClick={(event) => {
              event.stopPropagation();
              setCurrent(one.key);
              if (one.hasChildren) onToggle(one.key, !one.isOpen);
            }}
          >
            <Icon icon={ChevronRight} size={14} />
          </span>
          <Icon icon={PLACE_KINDS[one.placed.row.kind].icon} size={14} className={styles.kind} />
          {editing?.ref === one.key ? (
            <span className={styles.field} onClick={(event) => event.stopPropagation()}>
              {editing.field}
            </span>
          ) : (
            <span className={styles.name} title={wayTo(one.placed)}>
              <Name>{middle(one.placed.row.name, 60)}</Name>
            </span>
          )}
          {favourites.has(one.key) && <Icon icon={Star} size={12} className={styles.star} />}
          {one.placed.row.closed !== undefined && (
            <span className={styles.note}>closed {dayOf(one.placed.row.closed, { short: true })}</span>
          )}
          <span className={styles.end}>
            {one.placed.row.worst !== undefined && one.placed.row.worst !== 'ok' && one.placed.row.worst !== 'quiet' && (
              <ToneSign tone={one.placed.row.worst} />
            )}
            {one.placed.row.devices > 0 && <span className={styles.count}>{formatCount(one.placed.row.devices)}</span>}
            <IconButton
              size="sm"
              tabIndex={-1}
              tooltip={false}
              icon={Ellipsis}
              className={styles.more}
              aria-label={`What can be done with ${apart(one.placed.row.name)}`}
              onClick={(event) => {
                event.stopPropagation();
                setCurrent(one.key);
                setMenuAt({ placed: one.placed, point: contextMenuPoint(event) });
              }}
            />
          </span>
        </div>
        {making?.under === one.key && (
          <div className={styles.new} style={{ '--depth': one.depth + 1 } as React.CSSProperties}>
            {making.field}
          </div>
        )}
      </div>
    );

  const activeRow = at >= 0 ? `${id}-${at}` : undefined;
  return (
    <>
      <div
        ref={treeRef}
        role="tree"
        tabIndex={0}
        aria-label="Places"
        aria-multiselectable="true"
        aria-activedescendant={activeRow}
        className={styles.tree}
        onKeyDown={onKeyDown}
      >
        {making?.under === null && (
          <div className={styles.new} style={{ '--depth': 0 } as React.CSSProperties}>
            {making.field}
          </div>
        )}
        {isVirtual ? (
          <div role="none" className={styles.virtual} style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const one = lines[item.index];
              return (
                one && (
                  <div
                    key={item.key}
                    ref={virtualizer.measureElement}
                    data-index={item.index}
                    role="none"
                    className={styles.virtualRow}
                    style={{ transform: `translateY(${item.start}px)` }}
                  >
                    {drawn(one, item.index)}
                  </div>
                )
              );
            })}
          </div>
        ) : (
          lines.map(drawn)
        )}
      </div>
      {menuAt && (
        <MenuPopup
          anchor={menuAt.point}
          items={menu(menuAt.placed)}
          onClose={() => setMenuAt(null)}
          aria-label={`What can be done with ${apart(menuAt.placed.row.name)}`}
        />
      )}
    </>
  );
}

const isOpenOf = (lines: readonly TreeLine[], placed: Placed) =>
  lines.some((one) => one.line === 'place' && one.placed === placed && one.isOpen);

/** What a screen reader says of a row, in one breath. */
function labelOf(placed: Placed): string {
  const { row } = placed;
  const parts = [apart(row.name), PLACE_KINDS[row.kind].label];
  if (row.closed !== undefined) parts.push(`closed ${dayOf(row.closed)}`);
  if (row.devices > 0) parts.push(plural(row.devices, 'device'));
  if (row.worst !== undefined) parts.push(toneWords(row.worst));
  return parts.join(', ');
}

function GroupRow({
  id,
  index,
  line,
  isCurrent,
  onToggle,
}: {
  id: string;
  index: number;
  line: GroupLine;
  isCurrent: boolean;
  onToggle: () => void;
}) {
  return (
    <div
      id={id}
      role="treeitem"
      aria-level={1}
      aria-expanded={line.isOpen}
      aria-selected={false}
      data-index={index}
      data-current={isCurrent || undefined}
      className={styles.group}
      onClick={onToggle}
    >
      <span className={styles.chevron} data-open={line.isOpen || undefined} aria-hidden="true">
        <Icon icon={ChevronRight} size={14} />
      </span>
      <Icon icon={line.id === 'labs' ? FlaskConical : Archive} size={14} className={styles.kind} />
      <span className={styles.name}>{line.id === 'labs' ? 'Labs' : 'Closed'}</span>
      <span className={styles.end}>
        <span className={styles.count}>{line.count}</span>
      </span>
    </div>
  );
}

