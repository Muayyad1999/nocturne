/**
 * Searching inside one configuration, in the browser.
 *
 * The network-wide search is the backend's (`config.search`) — it is the one
 * that has to look at every device. This is the other kind: the text is
 * already here, on screen, and the engineer wants the next occurrence of
 * `Vlan30` in it. Doing that locally is instant and needs no round trip.
 */

export interface Range {
  from: number;
  to: number;
}

export interface FindResult {
  ranges: Range[];
  /** There are more: these are only the first {@link MAX_MATCHES}. */
  cut?: boolean;
  /** The regular expression could not be read; the engine's words would be nicer but this is local. */
  error?: string;
}

export interface FindOptions {
  regex?: boolean;
  caseSensitive?: boolean;
}

/** Enough to walk through by hand, and few enough to mark without a pause. */
export const MAX_MATCHES = 5_000;

/**
 * Every place `query` occurs in `text`. An empty query matches nothing (not
 * everything), and a pattern that can match an empty string is advanced by
 * hand so it cannot loop for ever.
 *
 * A pattern is tried line by line, as the engine's own search does: `^` is the
 * start of a line, and `\s+` does not run on into the next one. A hit of that
 * search is then a hit here too.
 */
export function findInText(text: string, query: string, options: FindOptions = {}): FindResult {
  if (query === '') return { ranges: [] };

  let pattern: RegExp;
  try {
    const source = options.regex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    pattern = new RegExp(source, options.caseSensitive ? 'g' : 'gi');
  } catch (error) {
    return { ranges: [], error: error instanceof Error ? error.message : 'Not a valid regular expression' };
  }

  const ranges: Range[] = [];
  let start = 0;
  for (const line of text.split('\n')) {
    let at = 0;
    while (at <= line.length) {
      pattern.lastIndex = at;
      const match = pattern.exec(line);
      if (!match) break;
      const from = match.index;
      const to = from + match[0].length;
      if (to > from) {
        if (ranges.length === MAX_MATCHES) return { ranges, cut: true };
        ranges.push({ from: start + from, to: start + to });
      }
      at = to > from ? to : from + 1;
    }
    start += line.length + 1;
  }
  return { ranges };
}

/** Where a line (counted from 1) lies in the text; undefined when it has fewer. */
export function lineRange(text: string, line: number): Range | undefined {
  let from = 0;
  for (let no = 1; no < line; no += 1) {
    const end = text.indexOf('\n', from);
    if (end < 0) return undefined;
    from = end + 1;
  }
  if (line < 1 || (line > 1 && from >= text.length)) return undefined;
  const end = text.indexOf('\n', from);
  return { from, to: end < 0 ? text.length : end };
}

/** The first match that lies on a line, as an index into `ranges`; -1 when none does. */
export function matchOnLine(ranges: readonly Range[], line: Range | undefined): number {
  if (!line) return -1;
  return ranges.findIndex((range) => range.from >= line.from && range.to <= line.to);
}

/** Which match is current, counted from 1, for "3 of 17". */
export function matchAt(ranges: readonly Range[], index: number): Range | undefined {
  if (ranges.length === 0) return undefined;
  const wrapped = ((index % ranges.length) + ranges.length) % ranges.length;
  return ranges[wrapped];
}

/**
 * Splits a line into the parts a query matched and the parts it did not, for
 * rendering a search result without `dangerouslySetInnerHTML`.
 */
export function splitMatches(
  line: string,
  query: string,
  options: FindOptions = {},
): { text: string; match: boolean }[] {
  const { ranges } = findInText(line, query, options);
  if (ranges.length === 0) return [{ text: line, match: false }];
  const parts: { text: string; match: boolean }[] = [];
  let cursor = 0;
  for (const range of ranges) {
    if (range.from > cursor) parts.push({ text: line.slice(cursor, range.from), match: false });
    parts.push({ text: line.slice(range.from, range.to), match: true });
    cursor = range.to;
  }
  if (cursor < line.length) parts.push({ text: line.slice(cursor), match: false });
  return parts;
}
