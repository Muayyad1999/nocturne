/**
 * Local alerts: sound, speech, a strip and a sign wherever Nocturne is open
 * (`docs/dev/spec-local-alerts.md`). The shell mounts `<LocalAlerts />`;
 * Settings → This screen and the screen-channel editor build on the rest.
 */

export { LocalAlerts } from './LocalAlerts';
export { useElectionMode, type ElectionMode } from './election';
export {
  askForBrowserNotifications,
  MUTE_CHOICES,
  muteThisScreen,
  playSample,
  unmuteThisScreen,
  useGate,
  useIsDesktop,
  useLocalVoices,
  useSoundState,
  useThisScreen,
} from './thisScreen';
export { removeOwnSound, saveOwnSound, useOwnSoundProblem, OWN_SOUND_MAX_BYTES, OWN_SOUND_MAX_MS } from './ownSound';
export { notificationWords, spokenLine, testNotificationWords, testSpokenLine, type AlertWords, type WordChoice } from './speech';
export type { OwnSoundInfo, SampleResult, SoundState, ThisScreenPrefs } from './types';
