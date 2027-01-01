/**
 * Which host keys this window asks about, and which it was told to leave.
 *
 * A monitored device whose key changed is met by a poll every minute, and
 * stays in the list of refused keys. That is one question; "Keep refusing" is
 * an answer about that one key and is remembered for this window, until the
 * host shows yet another.
 */

import { create } from 'zustand';
import type { HostKeyEvent, HostKeyRef } from '@/api/types/core';
import { storageKey } from '@/lib/storage';
import { hostKeyId } from './words';

const KEY = storageKey('hostkeys.kept');

type Kept = Record<string, string>;

/** A key that was met, and the one it was compared with. */
export type MetHostKey = Pick<HostKeyEvent, 'host' | 'port' | 'known' | 'presented'>;

/**
 * What an answer is about: this key in the place of that one. Of a key alone
 * it would outlive what was decided since: one that was refused, and turns up
 * again after another was trusted for the host, would be met in silence.
 */
function caseOf({ known, presented }: MetHostKey): string {
  return `${presented.fingerprint} instead of ${known?.fingerprint ?? 'none'}`;
}

function isKept(value: unknown): value is Kept {
  return (
    typeof value === 'object' && value !== null && Object.values(value).every((entry) => typeof entry === 'string')
  );
}

function remembered(): Kept {
  try {
    const stored: unknown = JSON.parse(globalThis.sessionStorage?.getItem(KEY) ?? '{}');
    return isKept(stored) ? stored : {};
  } catch {
    // Not remembered: the question comes back with a reload.
    return {};
  }
}

interface HostKeyQuestions {
  /** The hosts to judge, by `hostKeyId`; the first is on the screen. */
  asked: string[];
  /** The key somebody keeps refusing, by host. */
  kept: Kept;
  /** The host somebody has just asked to look at, until it is on the screen. */
  sought: HostKeyRef | null;
}

export const useHostKeyQuestions = create<HostKeyQuestions>(() => ({ asked: [], kept: remembered(), sought: null }));

/** Brings up the question about this host, whatever was answered before: what every "Look at it…" does. */
export function lookAtHostKey(host: HostKeyRef): void {
  const id = hostKeyId(host);
  useHostKeyQuestions.setState(({ asked }) => ({
    asked: [id, ...asked.filter((entry) => entry !== id)],
    sought: host,
  }));
}

/** Was this very key of this host left refused in this window? */
export function isLeft(key: MetHostKey): boolean {
  return useHostKeyQuestions.getState().kept[hostKeyId(key)] === caseOf(key);
}

/** Asks about this host after the questions that are already waiting. */
export function askAboutHostKey(host: HostKeyRef): void {
  const id = hostKeyId(host);
  useHostKeyQuestions.setState(({ asked }) => (asked.includes(id) ? {} : { asked: [...asked, id] }));
}

/** The question about this host is over: its key is trusted, or it shows the old one again. */
export function hostKeySettled(id: string): void {
  useHostKeyQuestions.setState(({ asked }) => ({ asked: asked.filter((entry) => entry !== id) }));
}

/** Leaves these keys refused, and does not ask about them again in this window. */
export function keepRefusing(keys: readonly MetHostKey[]): void {
  const answered = Object.fromEntries(keys.map((key) => [hostKeyId(key), caseOf(key)]));
  useHostKeyQuestions.setState(({ asked, kept }) => ({
    asked: asked.filter((id) => !(id in answered)),
    kept: { ...kept, ...answered },
  }));
  try {
    globalThis.sessionStorage?.setItem(KEY, JSON.stringify(useHostKeyQuestions.getState().kept));
  } catch {
    // As above.
  }
}
