/** What a person typed as a number: null for nothing, undefined for no number. */
export function wholeNumber(text: string, most: number): number | null | undefined {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const number = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
  return number >= 1 && number <= most ? number : undefined;
}

export const MOST_NUMBER = 999_999;
