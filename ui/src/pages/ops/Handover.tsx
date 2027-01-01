/**
 * The shift handover: what happened, what is still open, what the next
 * person has to watch.
 *
 * Three things a person does with one, and an address for each:
 *
 * - `/ops/handover` writes the one of the shift that is going on;
 * - `?saved=<id>` reads one, as it was that night. The audit trail, the
 *   search and the Overview write this address;
 * - `?saved=<id>&change=1` changes that one.
 *
 * Reading and writing are kept apart because they once were not: whoever
 * opened a colleague's handover had their own page turned into it, and the
 * next save went over the colleague's.
 */

import { useSearchParams } from 'react-router';
import { HandoverChange } from './HandoverChange';
import { HandoverReader } from './HandoverReader';
import { HandoverWriter } from './HandoverWriter';

export function HandoverTab() {
  const [search, setSearch] = useSearchParams();
  const saved = search.get('saved');
  if (saved === null || saved === '') return <HandoverWriter />;

  const changing = (on: boolean) => {
    const next = new URLSearchParams(search);
    if (on) next.set('change', '1');
    else next.delete('change');
    setSearch(next, { replace: !on });
  };
  return search.get('change') === null ? (
    <HandoverReader key={saved} id={saved} onChange={() => changing(true)} />
  ) : (
    <HandoverChange key={saved} id={saved} onDone={() => changing(false)} />
  );
}
