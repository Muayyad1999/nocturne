/**
 * Days as a person writes them: "3 Dec 2026", never 03/12, which is two days
 * depending on who reads it. The rest of the application writes times as logs
 * do (`2026-12-03 14:02:05`), and that stands behind each of these when it is
 * pointed at.
 */

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

const two = (value: number) => String(value).padStart(2, '0');

/** "3 Dec 2026"; the year is left out where it is this one and `short`. */
export function dayOf(at: number, { short = false, now = Date.now() } = {}): string {
  const date = new Date(at);
  const day = `${date.getDate()} ${MONTHS[date.getMonth()] ?? ''}`;
  return short && date.getFullYear() === new Date(now).getFullYear() ? day : `${day} ${date.getFullYear()}`;
}

/** "3 Dec 2026, 14:02". */
export function momentOf(at: number): string {
  const date = new Date(at);
  return `${dayOf(at)}, ${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** "14:02" today, "yesterday, 14:02", "3 Dec, 14:02", "3 Dec 2025". */
export function lately(at: number, now: number = Date.now()): string {
  const date = new Date(at);
  const clock = `${two(date.getHours())}:${two(date.getMinutes())}`;
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  if (at >= midnight.getTime()) return clock;
  // A day of the clock change has 23 or 25 hours: the calendar counts.
  const yesterday = new Date(midnight);
  yesterday.setDate(yesterday.getDate() - 1);
  if (at >= yesterday.getTime()) return `yesterday, ${clock}`;
  const sameYear = date.getFullYear() === midnight.getFullYear();
  return sameYear ? `${dayOf(at, { short: true, now })}, ${clock}` : dayOf(at);
}

/** For `<input type="date">`: the day in this place, not in UTC. */
export function dayField(at: number | undefined): string {
  if (at === undefined) return '';
  const date = new Date(at);
  return `${String(date.getFullYear()).padStart(4, '0')}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
}

/** The end of the day a date field says: "until March 3" includes the third. */
export function endOfDay(field: string): number | undefined {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(field);
  if (!match) return undefined;
  const at = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 23, 59, 59, 999).getTime();
  return Number.isFinite(at) ? at : undefined;
}
