import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/**
 * The words on these screens, read from the source.
 *
 * Whoever sells the plans and takes the money reads these sentences. "Sent as
 * 37 000 minor units of IQD", "Replaced by jsj4qyga2ryum5x3" and a parameter's
 * name in backticks were all on screen at once, and each had come in with a
 * sentence that was right about the program and said nothing to the reader.
 */
const folder = dirname(fileURLToPath(import.meta.url));
const sources = readdirSync(folder)
  .filter((name) => /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name))
  .map((name) => ({ name, text: withoutComments(readFileSync(join(folder, name), 'utf8')) }));

/**
 * The code without what is said to its next reader. Comments may name minor
 * units and ids: they are what the code is about. Strings are stepped over
 * whole, so that `https://` in one is not taken for a comment.
 */
function withoutComments(source: string): string {
  return source.replace(
    /("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')|\{\s*\/\*[\s\S]*?\*\/\s*\}|\/\*[\s\S]*?\*\/|(^|[^:])\/\/[^\n]*/g,
    (_, quoted: string | undefined, before: string | undefined) => quoted ?? before ?? '',
  );
}

describe('what these screens say', () => {
  it('is read from every file of them', () => {
    // A folder that was not found would pass every test below.
    expect(sources.length).toBeGreaterThan(25);
    expect(sources.map((source) => source.name)).toContain('InvoiceDrawer.tsx');
    expect(withoutComments("const a = 'https://x'; // minor units\n/* minor units */ b")).toBe(
      "const a = 'https://x'; \n b",
    );
  });

  /** Every place that matches, as `file: what stands there`, so a failure names the sentence. */
  const found = (pattern: RegExp) =>
    sources.flatMap(({ name, text }) =>
      text
        .split('\n')
        .filter((line) => pattern.test(line))
        .map((line) => `${name}: ${line.trim()}`),
    );

  it('never speaks of minor units', () => {
    expect(found(/minor[ -]unit/i)).toEqual([]);
  });

  it('puts no backtick in a sentence', () => {
    // In a template literal it has to be escaped; in quotes it stands as it
    // is; and in the text of an element it follows a word, where code would
    // have an operator, a bracket or a keyword.
    expect(found(/\\`/)).toEqual([]);
    const quoted = sources.flatMap(({ name, text }) =>
      (text.match(/"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`/g) ?? [])
        .filter((token) => !token.startsWith('`') && token.includes('`'))
        .map((token) => `${name}: ${token}`),
    );
    expect(quoted).toEqual([]);
    const afterAWord = found(/[a-z] `/).filter(
      (line) => !/\b(return|case|throw|await|else|default) `/.test(line),
    );
    expect(afterAWord).toEqual([]);
    expect(found(/[a-z]>`/)).toEqual([]);
  });

  it('shows no id of a record as if it were a name', () => {
    // The fallbacks that did: a customer, an invoice or a device that is not
    // on the page was written as its id.
    expect(found(/\?\?\s*[\w.]+\.(customer|invoice|device|subscription)_id\b/)).toEqual([]);
    expect(found(/get\(([\w.]+)\)\s*\?\?\s*\1/)).toEqual([]);
    expect(found(/<code>\{[\w.]*\b(id|replaces|replaced_by)\}<\/code>/)).toEqual([]);
  });
});
