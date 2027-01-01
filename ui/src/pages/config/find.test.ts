import { describe, expect, it } from 'vitest';
import { findInText, lineRange, matchAt, matchOnLine, MAX_MATCHES, splitMatches } from './find';

const TEXT = 'interface Vlan30\n description Guest\n no ip address\ninterface Vlan40\n';

describe('findInText', () => {
  it('finds every occurrence, ignoring case by default', () => {
    const { ranges } = findInText(TEXT, 'vlan');
    expect(ranges).toHaveLength(2);
    expect(TEXT.slice(ranges[0]!.from, ranges[0]!.to)).toBe('Vlan');
  });

  it('matches case when asked', () => {
    expect(findInText(TEXT, 'vlan', { caseSensitive: true }).ranges).toHaveLength(0);
    expect(findInText(TEXT, 'Vlan', { caseSensitive: true }).ranges).toHaveLength(2);
  });

  it('treats the query as text unless regex is asked for', () => {
    expect(findInText('a.b axb', 'a.b').ranges).toHaveLength(1);
    expect(findInText('a.b axb', 'a.b', { regex: true }).ranges).toHaveLength(2);
  });

  it('reports a broken pattern instead of throwing', () => {
    const result = findInText(TEXT, 'inter(face', { regex: true });
    expect(result.ranges).toHaveLength(0);
    expect(result.error).toBeTruthy();
  });

  it('matches nothing for an empty query', () => {
    expect(findInText(TEXT, '').ranges).toHaveLength(0);
  });

  it('cannot be made to loop by a pattern that matches nothing at all', () => {
    const result = findInText('abc', 'x*', { regex: true });
    expect(result.ranges).toHaveLength(0);
  });

  it('advances past a zero-width alternative', () => {
    const result = findInText('aaa', 'a*', { regex: true });
    expect(result.ranges).toEqual([{ from: 0, to: 3 }]);
  });
});

describe('more matches than are marked', () => {
  it('are said to be more, and only when they are', () => {
    const exactly = 'x\n'.repeat(MAX_MATCHES);
    expect(findInText(exactly, 'x')).toEqual({ ranges: expect.any(Array) });
    expect(findInText(exactly, 'x').ranges).toHaveLength(MAX_MATCHES);
    const more = findInText(`${exactly}x\n`, 'x');
    expect(more.ranges).toHaveLength(MAX_MATCHES);
    expect(more.cut).toBe(true);
  });
});

describe('a pattern that the engine matched line by line', () => {
  it('has its anchors at every line, as it has there', () => {
    const { ranges } = findInText(TEXT, '^interface', { regex: true });
    expect(ranges.map((range) => range.from)).toEqual([0, TEXT.indexOf('interface Vlan40')]);
    expect(findInText(TEXT, 'Vlan\\d+$', { regex: true }).ranges).toHaveLength(2);
  });

  it('does not run on into the next line', () => {
    expect(findInText('ntp\nserver 10.0.0.1', 'ntp\\s+server', { regex: true }).ranges).toHaveLength(0);
    expect(findInText('ntp server 10.0.0.1', 'ntp\\s+server', { regex: true }).ranges).toHaveLength(1);
  });
});

describe('lineRange', () => {
  it('finds a line by the number a configuration is discussed by', () => {
    const second = lineRange(TEXT, 2);
    expect(TEXT.slice(second!.from, second!.to)).toBe(' description Guest');
    expect(lineRange('one', 1)).toEqual({ from: 0, to: 3 });
    expect(lineRange('a\n\nb', 2)).toEqual({ from: 2, to: 2 });
    // Not every text ends its last line.
    expect(lineRange('one\nend', 2)).toEqual({ from: 4, to: 7 });
  });

  it('knows when there is no such line', () => {
    expect(lineRange(TEXT, 5)).toBeUndefined();
    expect(lineRange(TEXT, 0)).toBeUndefined();
    expect(lineRange('', 1)).toEqual({ from: 0, to: 0 });
  });
});

describe('matchOnLine', () => {
  it('starts at the match on the line somebody was sent to, not at the first one', () => {
    const { ranges } = findInText(TEXT, 'interface');
    expect(matchOnLine(ranges, lineRange(TEXT, 4))).toBe(1);
    expect(matchOnLine(ranges, lineRange(TEXT, 2))).toBe(-1);
    expect(matchOnLine(ranges, undefined)).toBe(-1);
  });
});

describe('matchAt', () => {
  it('wraps around in both directions', () => {
    const ranges = [
      { from: 0, to: 1 },
      { from: 5, to: 6 },
    ];
    expect(matchAt(ranges, 0)).toEqual(ranges[0]);
    expect(matchAt(ranges, 2)).toEqual(ranges[0]);
    expect(matchAt(ranges, -1)).toEqual(ranges[1]);
    expect(matchAt([], 3)).toBeUndefined();
  });
});

describe('splitMatches', () => {
  it('splits a line into matched and unmatched parts in order', () => {
    expect(splitMatches('vlan 30 vlan 40', 'vlan')).toEqual([
      { text: 'vlan', match: true },
      { text: ' 30 ', match: false },
      { text: 'vlan', match: true },
      { text: ' 40', match: false },
    ]);
  });

  it('returns the whole line when nothing matches', () => {
    expect(splitMatches('hostname SW1', 'vlan')).toEqual([{ text: 'hostname SW1', match: false }]);
  });

  it('never loses a character', () => {
    const line = 'snmp-server community <secret:2:weak> RO';
    const parts = splitMatches(line, 'secret');
    expect(parts.map((part) => part.text).join('')).toBe(line);
  });
});
