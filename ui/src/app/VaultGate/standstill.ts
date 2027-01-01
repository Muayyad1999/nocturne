/**
 * What stands still while the vault is locked, in the words of the band and
 * the dialog. Said from what is configured: one that claimed more would be
 * shrugged off the next time, and one that claimed less would leave somebody
 * waiting for a message that is not going to be sent.
 */

import type { AiStatus } from '@/api/types/ai';
import type { Credential } from '@/api/types/core';
import type { Forwarder } from '@/api/types/logs';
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
  /** Switched-on log forwarders whose URL is behind the lock. */
  forwarders: number | null;
  /** There is an assistant, and it takes no message until then. */
  assistant: boolean | null;
}

/** The answers it is worked out from: each missing where it has not come, or its feature is not there. */
export interface Configured {
  /** `credentials.list` */
  credentials?: readonly Credential[];
  /** `notify.channels.list` */
  channels?: readonly ChannelRow[];
  /** `logs.forward.list` */
  forwarders?: readonly Forwarder[];
  /** `ai.status` */
  assistant?: AiStatus;
}

export function standstillOf({ credentials, channels, forwarders, assistant }: Configured): Standstill {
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
    // Of the kinds of forwarder, the one that posts to a URL has it in the vault.
    forwarders: forwarders
      ? forwarders.filter((forwarder) => forwarder.enabled && forwarder.has_secret).length
      : null,
    assistant: assistant ? assistant.configured : null,
  };
}

/** `a`, `a and b`, `a, b, and c`. */
function listed(parts: readonly string[]): string {
  if (parts.length < 3) return parts.join(' and ');
  return `${parts.slice(0, -1).join(', ')}, and ${parts[parts.length - 1]}`;
}

/** What does not happen, as a clause that can follow "The vault is locked:" and "Until then,". */
export function standsStill({ logins, snmp, channels, notices, forwarders, assistant }: Standstill): string {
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
  if (forwarders) parts.push(`${plural(forwarders, 'log forwarder sends', 'log forwarders send')} nothing`);
  if (assistant) parts.push('the assistant takes no message');
  if (parts.length > 0) return listed(parts);
  // Nothing found is only an answer when everything was looked at.
  return [logins, snmp, channels, forwarders, assistant].includes(null)
    ? 'nothing that needs a stored password can run'
    : 'no password can be stored or used';
}
