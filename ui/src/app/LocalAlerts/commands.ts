/**
 * The command palette's part (`docs/dev/spec-local-alerts.md`,
 * "Accessibility"): muting this screen, and acknowledging the alert the strip
 * names — which opens the strip's own dialog, so the palette asks first too.
 */

import { Check, Volume2, VolumeX } from 'lucide-react';
import { useEffect } from 'react';
import { registerCommand } from '@/app/CommandPalette/commands';
import { useNow } from '@/lib/useNow';
import { askToAcknowledge } from './AckDialog';
import { LONGEST_MUTE_MS, mutedNow } from './prefs';
import { useStrip } from './runtime';
import { muteThisScreen, unmuteThisScreen, useThisScreen } from './thisScreen';

const GROUP = 'This screen';
const KEYWORDS = ['sound', 'silence', 'quiet', 'alerts', 'speaker'];

export const MUTE_COMMANDS: readonly { id: string; title: string; ms: number | 'manual' }[] = [
  { id: 'screen.mute.15m', title: 'Mute this screen for 15 minutes', ms: 15 * 60_000 },
  { id: 'screen.mute.1h', title: 'Mute this screen for an hour', ms: 60 * 60_000 },
  { id: 'screen.mute.4h', title: 'Mute this screen for four hours', ms: LONGEST_MUTE_MS },
  { id: 'screen.mute.manual', title: 'Mute this screen until I unmute it', ms: 'manual' },
];

export function useLocalAlertCommands(): void {
  const [prefs] = useThisScreen();
  // A mute that runs out takes "Unmute" away again.
  useNow(30_000);
  const muted = mutedNow(prefs, Date.now());
  const named = useStrip((state) => state.lines.find((line) => line.kind === 'ringing')?.alert ?? null);

  useEffect(() => {
    const off = MUTE_COMMANDS.map((command) =>
      registerCommand({
        id: command.id,
        title: command.title,
        group: GROUP,
        keywords: KEYWORDS,
        icon: VolumeX,
        run: () => muteThisScreen(command.ms),
      }),
    );
    if (muted) {
      off.push(
        registerCommand({ id: 'screen.unmute', title: 'Unmute this screen', group: GROUP, keywords: KEYWORDS, icon: Volume2, run: unmuteThisScreen }),
      );
    }
    return () => {
      for (const unregister of off) unregister();
    };
  }, [muted]);

  useEffect(() => {
    if (!named) return;
    return registerCommand({
      id: 'screen.acknowledge',
      title: 'Acknowledge the alert on the strip…',
      group: GROUP,
      keywords: ['ack', 'alert', 'strip', 'acknowledge'],
      icon: Check,
      run: () => askToAcknowledge(named),
    });
  }, [named]);
}
