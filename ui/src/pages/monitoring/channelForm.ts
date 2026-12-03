/**
 * What the notification-channel form sends, and where a refusal is shown.
 *
 * `notify.channels.save` refuses with `invalid` and names the field the
 * refusal is about in `details.field` (`ChannelSaveRefusal`), so the drawer
 * shows it beside that field rather than above a long form: "the webhook URL
 * is http://…" belongs under the URL, next to the box that answers it.
 */

import { isRpcError } from '@/api/errors';
import type {
  ChannelField,
  ChannelKind,
  ChannelSaveParams,
  EmailSettings,
  Severity,
} from '@/api/types/monitor';

/** The fields a refusal can name, as the backend spells them. */
const FIELDS: readonly ChannelField[] = ['name', 'kind', 'url', 'own_network', 'host', 'from', 'to', 'starttls'];

/** The drawer's state, as typed. */
export interface ChannelForm {
  id?: string;
  name: string;
  kind: ChannelKind;
  enabled: boolean;
  min_severity: Severity;
  /** Kept while the kind is not e-mail, so switching back loses nothing. */
  email: EmailSettings;
  /** `undefined` leaves the stored secret alone; `''` clears it. */
  secret: string | undefined;
  /** Kept while the kind is e-mail, for the same reason. */
  own_network: boolean;
}

/**
 * The parameters for `notify.channels.save`. A URL kind sends the
 * own-network mark; e-mail never does, because the backend refuses it there
 * (an e-mail channel is kept safe by STARTTLS) and a box ticked before the
 * kind was switched must not turn into a refusal nobody can see the reason
 * for. The secret is sent only when it was touched.
 */
export function channelSaveParams(form: ChannelForm): ChannelSaveParams {
  const isEmail = form.kind === 'email';
  const params: ChannelSaveParams = {
    ...(form.id ? { id: form.id } : {}),
    name: form.name.trim(),
    kind: form.kind,
    enabled: form.enabled,
    min_severity: form.min_severity,
  };
  if (isEmail) params.email = form.email;
  else params.own_network = form.own_network;
  if (form.secret !== undefined) {
    if (isEmail) params.password = form.secret;
    else params.url = form.secret;
  }
  return params;
}

/**
 * The field a refusal of the save is about, or `null` when it is about none
 * the form has (it is then shown at the top of the form).
 */
export function refusalField(error: unknown): ChannelField | null {
  if (!isRpcError(error) || error.code !== 'invalid') return null;
  const details = error.details;
  if (typeof details !== 'object' || details === null || !('field' in details)) return null;
  const field = (details as { field: unknown }).field;
  return FIELDS.find((known) => known === field) ?? null;
}
