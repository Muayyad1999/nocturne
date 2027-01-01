/** Words about where a camera is, beside the lines the engine writes. */

import type { Reading, Where } from '@/api/types/cameras/place';
import { formatCount, plural } from '@/lib/format';

/** How a fact came to be: what its mark says. */
export type Mark = 'seen' | 'written' | 'follows' | 'assumed';

export const MARK: Record<Mark, string> = {
  seen: 'Seen in the table of a switch',
  written: 'Written by a person',
  follows: 'Follows from others on the same port',
  assumed: 'Assumed, not proven',
};

/** The mark of a place; none where nothing is known. */
export function markOf(where: Where): Mark | null {
  switch (where.word) {
    case 'port':
      return where.exact ? 'seen' : 'assumed';
    case 'shared':
    case 'behind':
    case 'conflict':
    case 'last':
      return 'seen';
    case 'box_port':
      return 'written';
    case 'box':
      return 'follows';
    case 'one_of':
    case 'behind_switch':
      return 'assumed';
    default:
      return null;
  }
}

export const PLACE = {
  title: 'Where it is',
  notKnown: 'Not known',
  buildingNotWritten: 'No building is written',
  hangsOn: 'Where it hangs',
  why: 'How that is known',
  doubt: (doubt: string) => `Doubtful: ${doubt}`,
  written: (building: string) => `On the camera itself ${building} is written`,
  assumed: (building: string) => `probably ${building}`,
};

/**
 * The line in three: what stands before the port, the port, the rest. A narrow
 * column cuts the rest first and the name of the switch next, and never the
 * port. Null where the line names no port.
 */
export function partsOfLine(where: Where, text: string): [string, string, string] | null {
  const port = (where.box ?? where.switch)?.port;
  if (!port) return null;
  const label = /^\d+$/.test(port) ? `port ${port}` : port;
  const at = text.indexOf(label);
  if (at < 0) return null;
  const end = at + label.length;
  return [text.slice(0, at), text.slice(at, end), text.slice(end)];
}

/** How much was looked at, in one line. */
export function readingLine(reading: Reading): string {
  if (reading.missing) return reading.missing;
  if (reading.of === 0) {
    return 'No switch here can say where a camera hangs. Write building and box by hand.';
  }
  if (reading.read === 0) {
    return reading.asking
      ? 'The tables of the switches are being read.'
      : `None of ${plural(reading.of, 'switch', 'switches')} has been read yet.`;
  }
  const count =
    reading.read === reading.of
      ? `${plural(reading.of, 'switch', 'switches')} read`
      : `${formatCount(reading.read)} of ${plural(reading.of, 'switch', 'switches')} read`;
  return reading.asking ? `${count}; being read again now` : count;
}

export const READING = {
  oldest: 'oldest table',
  notRead: (count: number) => `${formatCount(count)} could not be asked`,
  notReadTitle: 'Switches that could not be asked',
  notReadHelp: 'What hangs on them is not in any number here.',
  neverRead: 'never read',
};
