/** Where a camera is, as every list and page shows it: text, mark and ways out. */

import { Eye, Link2, Pencil } from 'lucide-react';
import type { Where } from '@/api/types/cameras/place';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Popover } from '@/design/Popover';
import { TimeAgo } from '@/design/TimeAgo';
import { cx } from '@/lib/cx';
import { useOffers } from '../offers';
import { MARK, markOf, partsOfLine, PLACE } from '../words/place';
import styles from './frame.module.css';

const ICON = { seen: Eye, written: Pencil, follows: Link2 } as const;

/** Eye, pen, chain or tilde: how the fact beside it came to be. */
export function PlaceMark({ where, className }: { where: Where; className?: string }) {
  const mark = markOf(where);
  if (!mark) return null;
  return (
    <span className={cx(styles.mark, className)} role="img" aria-label={MARK[mark]} title={MARK[mark]}>
      {mark === 'assumed' ? '~' : <Icon icon={ICON[mark]} size={12} />}
    </span>
  );
}

/** The building, or the word for not knowing it. */
export function BuildingText({ where }: { where: Where }) {
  const { building, floor, written } = where;
  if (!building) return <span className={styles.unknown}>{PLACE.notKnown}</span>;
  const text = floor ? `${building.name}, ${floor}` : building.name;
  return (
    <span className={styles.building} title={written ? PLACE.written(written) : text}>
      {!building.sure && (
        <span className={styles.mark} role="img" aria-label={MARK.assumed} title={MARK.assumed}>
          ~
        </span>
      )}
      <span className={styles.cut} dir="auto">
        {text}
      </span>
      {building.from === 'written' && (
        <span className={styles.mark} role="img" aria-label={MARK.written} title={MARK.written}>
          <Icon icon={Pencil} size={12} />
        </span>
      )}
      {written && (
        <span className={styles.warnMark} role="img" aria-label={PLACE.written(written)}>
          ≠
        </span>
      )}
    </span>
  );
}

/**
 * The short line of a place. Where something can be done about it, it is a
 * door: a press shows why it is so and what would settle it. `whole` breaks it
 * over lines instead of cutting it off. `under` a heading that names the
 * building and the switch it says only what the heading does not.
 */
export function PlaceLine({ where, whole, under }: { where: Where; whole?: boolean; under?: boolean }) {
  const words = (under && where.under) || where.line;
  const parts = whole ? null : partsOfLine(where, words);
  const text = (
    <>
      <PlaceMark where={where} />
      {parts ? (
        <span className={styles.line} dir="auto">
          <span className={styles.before}>{parts[0]}</span>
          <span className={styles.port}>{parts[1]}</span>
          <span className={styles.rest}>{parts[2]}</span>
        </span>
      ) : (
        <span className={styles.cut} dir="auto">
          {words}
        </span>
      )}
    </>
  );
  if (!where.offers?.length && !where.doubt && !where.written) {
    return (
      <span className={styles.place} data-whole={whole || undefined} title={where.line}>
        {text}
      </span>
    );
  }
  return (
    <Popover
      aria-label={PLACE.hangsOn}
      className={styles.popover}
      trigger={
        <button
          type="button"
          className={cx(styles.place, styles.door)}
          data-whole={whole || undefined}
          title={where.line}
          onDoubleClick={(event) => event.stopPropagation()}
        >
          {text}
        </button>
      }
    >
      {(close) => <PlaceDoor where={where} onDone={close} />}
    </Popover>
  );
}

/**
 * The line in a list, and beside it what is so often the answer that it is one
 * press: that a small switch stands between.
 */
export function PlaceCell({
  of,
  ...props
}: {
  /** The camera: one button a row, and each says for which. */
  of: string;
  where: Where;
  whole?: boolean;
  under?: boolean;
}) {
  const offers = useOffers();
  const beside = props.where.offers?.filter((offer) => offer.beside) ?? [];
  if (beside.length === 0) return <PlaceLine {...props} />;
  return (
    <span className={styles.cell} data-whole={props.whole || undefined}>
      <PlaceLine {...props} />
      {beside.map((offer) => (
        <Button
          key={offer.label}
          size="sm"
          className={styles.beside}
          aria-label={`${offer.label}, ${of}`}
          title={offer.label}
          loading={offers.busy}
          onDoubleClick={(event) => event.stopPropagation()}
          onClick={() => void offers.run(offer)}
        >
          {offer.beside}
        </Button>
      ))}
    </span>
  );
}

function PlaceDoor({ where, onDone }: { where: Where; onDone: () => void }) {
  return (
    <div className={styles.doorBody}>
      <p className={styles.doorLine} dir="auto">{where.line}</p>
      {where.written && <p className={styles.quiet}>{PLACE.written(where.written)}</p>}
      {where.at !== undefined && (
        <p className={styles.quiet}>
          <TimeAgo at={where.at} />
        </p>
      )}
      <OfferButtons where={where} onDone={onDone} />
    </div>
  );
}

/** What would make the place better known. */
export function OfferButtons({ where, onDone }: { where: Where; onDone?: () => void }) {
  const offers = useOffers();
  if (!where.offers?.length) return null;
  return (
    <div className={styles.offers}>
      {where.offers.map((offer) => (
        <Button
          key={offer.label}
          size="sm"
          loading={offers.busy}
          onClick={() => {
            onDone?.();
            void offers.run(offer);
          }}
        >
          {offer.label}
        </Button>
      ))}
    </div>
  );
}
