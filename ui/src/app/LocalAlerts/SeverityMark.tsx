import { Info, OctagonExclamationPoint, TriangleExclamationPoint } from 'lucide-react';
import type { Severity } from '@/api/types/monitor';
import type { LucideIcon } from '@/design/Icon';
import { StatusPill } from '@/design/StatusPill';
import { severityTone, severityWord } from './severity';

const ICON: Record<Severity, LucideIcon> = {
  critical: OctagonExclamationPoint,
  high: TriangleExclamationPoint,
  medium: TriangleExclamationPoint,
  low: Info,
  info: Info,
};

/** A severity as an icon and a word, never as a colour alone. */
export function SeverityMark({ severity }: { severity: Severity }) {
  return (
    <StatusPill tone={severityTone(severity)} icon={ICON[severity] ?? Info}>
      {severityWord(severity)}
    </StatusPill>
  );
}
