import type { ProfileSummary } from '@/api/types/core';

/**
 * The device types to offer for something that is driven by commands: a switch,
 * a router, a server. A camera's type knows no prompt and no command, so it is
 * left out, unless it is the one already chosen (`current`): a form must not
 * show an empty field where something is set.
 */
export function commandLineTypes<T extends Pick<ProfileSummary, 'id' | 'kind'>>(
  types: readonly T[] | undefined,
  current?: string | null,
): T[] {
  return (types ?? []).filter((type) => type.kind === undefined || type.id === current);
}
