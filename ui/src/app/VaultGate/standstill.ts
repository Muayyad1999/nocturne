/**
 * What stands still while the vault is locked, in the words of the band and
 * the dialog. Said from what is configured: one that claimed more would be
 * shrugged off the next time, and one that claimed less would leave somebody
 * waiting for a message that is not going to be sent.
 */

import type { Credential } from '@/api/types/core';
import type { ChannelRow } from '@/api/types/monitor';
import { plural } from '@/lib/format';

export interface Standstill {
  /** Some stored login has a password or a key. `null` while that is not known. */
  logins: boolean | null;
  /** Some stored credential has an SNMP community or password. */
  snmp: boolean | null;
  /** Switched-on notification channels whose URL or password is behind the lock. */
  channels: number | null;
  /** How many notices are kept for them until then. */
  notices: number;
}

/** Works it out from `credentials.list` and `notify.channels.list`; either may be missing. */
export function standstillOf(
  credentials: readonly Credential[] | undefined,
  channels: readonly ChannelRow[] | undefined,
): Standstill {
  const waiting = channels?.filter((channel) => channel.enabled && channel.locked);
  return {
    logins: credentials
      ? credentials.some(
          (credential) => credential.has_password || credential.has_enable_secret || credential.has_private_key,
        )
      : null,
    snmp: credentials
      ? credentials.some(
          ({ snmp }) => snmp.has_community || snmp.has_auth_password || snmp.has_priv_password,
        )
      : null,
    channels: waiting ? waiting.length : null,
    notices: waiting?.reduce((sum, channel) => sum + channel.held, 0) ?? 0,
  };
}

/** `a`, `a and b`, `a, b, and c`. */
function listed(parts: readonly string[]): string {
  if (parts.length < 3) return parts.join(' and ');
  return `${parts.slice(0, -1).join(', ')}, and ${parts[parts.length - 1]}`;
}

/** What does not happen, as a clause that can follow "The vault is locked:" and "Until then,". */
export function standsStill({ logins, snmp, channels, notices }: Standstill): string {
  const parts: string[] = [];
  if (logins) parts.push('devices cannot be logged in to');
  if (snmp) parts.push('SNMP is not read');
  if (channels) {
    parts.push(
      `${plural(channels, 'notification channel sends', 'notification channels send')} nothing${
        notices > 0 ? ` (${plural(notices, 'notice waits', 'notices wait')})` : ''
      }`,
    );
  }
  if (parts.length > 0) return listed(parts);
  // Nothing found is only an answer when everything was looked at.
  return logins === null || snmp === null || channels === null
    ? 'nothing that needs a stored password can run'
    : 'no password can be stored or used';
}
