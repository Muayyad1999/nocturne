/**
 * What is said about a refused host key, worked out from what the engine
 * knows of it: whose it is, how it is written down, and whether it is the one
 * in what somebody pasted from the device.
 */

import type { HostKeyRef, PresentedHostKey, RefusedHostKey } from '@/api/types/core';

const SSH_PORT = 22;

/** `192.0.2.10`, `192.0.2.10:2222`, `[2001:db8::1]:2222`. */
export function addressOf({ host, port = SSH_PORT }: HostKeyRef): string {
  if (port === SSH_PORT) return host;
  return host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`;
}

/** The one name of a host in this window: the engine keeps one key for it, whatever case it was typed in. */
export function hostKeyId({ host, port = SSH_PORT }: HostKeyRef): string {
  return `${host.trim().toLowerCase()} ${port}`;
}

/** Whose key it is, for a sentence: the devices at this address, else the address. */
export function whose(key: RefusedHostKey): string {
  const names = key.devices.map((device) => device.name);
  if (names.length === 0) return addressOf(key);
  if (names.length === 1) return names[0] ?? '';
  const last = names.length > 3 ? `${names.length - 2} more` : names.pop();
  return `${names.slice(0, names.length > 3 ? 2 : undefined).join(', ')} and ${last}`;
}

/** What has to be typed to trust it: the device's name, or the address when no single device has it. */
export function nameToType(key: RefusedHostKey): string {
  const [only, ...others] = key.devices;
  return only && others.length === 0 ? only.name : addressOf(key);
}

/** Written the same but for case and the spaces around it: enough to show that somebody meant it. */
export function isTyped(typed: string, name: string): boolean {
  return typed.trim().toLowerCase() === name.trim().toLowerCase();
}

/** A fingerprint as it is compared by eye: its kind, and the rest in blocks of four. */
export function blocksOf(fingerprint: string): { kind: string; blocks: string[] } {
  const colon = fingerprint.indexOf(':');
  // `aa:bb:…` has colons of its own, and is in blocks already.
  if (!/^SHA\d+:/i.test(fingerprint)) return { kind: '', blocks: fingerprint.split(/(?<=:)/) };
  return {
    kind: fingerprint.slice(0, colon + 1),
    blocks: fingerprint.slice(colon + 1).match(/.{1,4}/g) ?? [],
  };
}

/** The commands that print the key on the devices at this address, each once. */
export function commandsOf(key: RefusedHostKey): string[] {
  return [...new Set(key.devices.flatMap((device) => device.command ?? []))];
}

function hexOf(base64: string): string | null {
  try {
    return [...atob(base64)].map((byte) => byte.charCodeAt(0).toString(16).padStart(2, '0')).join('');
  } catch {
    return null;
  }
}

/**
 * Is this key in what somebody pasted from the device? In any of the forms
 * devices print one: the SHA-256 fingerprint in base64 or in hexadecimal, the
 * MD5 one with whatever between its digits, or the key itself, broken into
 * lines as a console breaks it. `null` when nothing was pasted.
 *
 * Only a whole key or a whole fingerprint counts. A key that begins the same
 * proves nothing: whoever wants to be taken for the device can make one.
 */
export function isIn(pasted: string, key: PresentedHostKey): boolean | null {
  const text = pasted.replace(/\s+/g, '');
  if (text === '') return null;
  const sha = key.fingerprint.replace(/^SHA256:/, '');
  const [, blob] = key.openssh.split(' ');
  if ([sha, blob].some((form) => form && text.includes(form))) return true;

  const digits = text.toLowerCase().replace(/[:.-]/g, '');
  const hex = [hexOf(sha), key.md5?.replaceAll(':', '').toLowerCase()];
  return hex.some((form) => form && digits.includes(form));
}
