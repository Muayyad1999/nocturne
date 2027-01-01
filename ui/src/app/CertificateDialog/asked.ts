/**
 * Which certificates this window asks about, and which it was told to leave.
 * It goes as it does for host keys (`HostKeyDialog/asked.ts`): a device that
 * is read every minute is one question, and "Keep refusing" is an answer about
 * that one certificate in the place of the other, until it shows another.
 */

import { create } from 'zustand';
import type { CertificateEvent } from '@/api/types/core';
import { storageKey } from '@/lib/storage';

const KEY = storageKey('certificates.kept');

/** A device and a port. */
export type CertificateRef = Pick<CertificateEvent, 'device_id' | 'port'>;

type Kept = Record<string, string>;

export function certificateId({ device_id, port }: CertificateRef): string {
  return `${device_id} ${port}`;
}

function caseOf({ known, presented }: CertificateEvent): string {
  return `${presented.sha256} instead of ${known.sha256}`;
}

function remembered(): Kept {
  try {
    const stored: unknown = JSON.parse(globalThis.sessionStorage?.getItem(KEY) ?? '{}');
    if (typeof stored !== 'object' || stored === null) return {};
    return Object.fromEntries(Object.entries(stored).filter(([, value]) => typeof value === 'string')) as Kept;
  } catch {
    // Not remembered: the question comes back with a reload.
    return {};
  }
}

interface CertificateQuestions {
  /** What to judge, by `certificateId`; the first is on the screen. */
  asked: string[];
  /** The certificate somebody keeps refusing, by device and port. */
  kept: Kept;
  /** The one somebody has just asked to look at, until it is on the screen. */
  sought: string | null;
}

export const useCertificateQuestions = create<CertificateQuestions>(() => ({ asked: [], kept: remembered(), sought: null }));

/** Brings up the question, whatever was answered before. */
export function lookAtCertificate(at: CertificateRef): void {
  const id = certificateId(at);
  useCertificateQuestions.setState(({ asked }) => ({
    asked: [id, ...asked.filter((entry) => entry !== id)],
    sought: id,
  }));
}

/** Asks after the questions that already wait, unless this was answered here. */
export function askAboutCertificate(event: CertificateEvent): void {
  const id = certificateId(event);
  useCertificateQuestions.setState(({ asked, kept }) =>
    asked.includes(id) || kept[id] === caseOf(event) ? {} : { asked: [...asked, id] },
  );
}

/** The question is over: the certificate is trusted, or the device shows the right one again. */
export function certificateSettled(id: string): void {
  useCertificateQuestions.setState(({ asked }) => ({ asked: asked.filter((entry) => entry !== id) }));
}

/** Leaves these refused, and does not ask about them again in this window. */
export function keepRefusing(events: readonly CertificateEvent[]): void {
  const answered = Object.fromEntries(events.map((event) => [certificateId(event), caseOf(event)]));
  useCertificateQuestions.setState(({ asked, kept }) => ({
    asked: asked.filter((id) => !(id in answered)),
    kept: { ...kept, ...answered },
  }));
  try {
    globalThis.sessionStorage?.setItem(KEY, JSON.stringify(useCertificateQuestions.getState().kept));
  } catch {
    // As above.
  }
}
