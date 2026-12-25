/** The way to a place, each part standing for itself whatever its script. */

import { Fragment } from 'react';
import { above, type Placed } from './places';
import styles from './Way.module.css';

export function Name({ children }: { children: string }) {
  return <bdi>{children}</bdi>;
}

/** `HQ / Building B`, as text; the parts are links on the page of a place. */
export function Way({ names }: { names: readonly string[] }) {
  return (
    <>
      {names.map((name, at) => (
        <Fragment key={at}>
          {at > 0 && <span className={styles.gap}> / </span>}
          <bdi>{name}</bdi>
        </Fragment>
      ))}
    </>
  );
}

/** What a place is in; nothing at the top. */
export function WayAbove({ placed }: { placed: Placed }) {
  return <Way names={above(placed).map((one) => one.row.name)} />;
}
