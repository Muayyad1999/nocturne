/**
 * Local alerts: sound, speech, a strip and a sign wherever Nocturne is open
 * (`docs/dev/spec-local-alerts.md`). The shell mounts `<LocalAlerts />`;
 * Settings → This screen and the screen-channel editor build on the rest, and
 * on nothing else in this folder.
 */

export { LocalAlerts } from './LocalAlerts';
export { useElectionMode, type ElectionMode } from './election';
export { acknowledgeAsSeen, AUTHOR_MAX, NOTE_MAX, standsFirst } from './answered';
export type { GateSnapshot, GateState, WaitReason } from './gate';
export { monitoringOffWords, useMonitoringOff } from './monitoringOff';
export {
  canKeepOwnSound,
  OWN_SOUND_MAX_BYTES,
  OWN_SOUND_MAX_MS,
  removeOwnSound,
  saveOwnSound,
  useOwnSoundProblem,
} from './ownSound';
export type { PrefsChange } from './prefs';
export { alertAcknowledged, readFiringAgain } from './reach';
export {
  chooseVoice,
  notificationWords,
  spokenLine,
  testNotificationWords,
  testSpokenLine,
  type AlertWords,
  type Stage,
  type VoiceInfo,
  type WordChoice,
} from './speech';
export {
  askForBrowserNotifications,
  MUTE_CHOICES,
  muteThisScreen,
  playSample,
  turnOnSound,
  unmuteThisScreen,
  useGate,
  useIsDesktop,
  useLocalVoices,
  useNotificationAccess,
  useSoundRefusedAtLoad,
  useSoundState,
  useThisScreen,
  type NotificationAccess,
} from './thisScreen';
export type { OwnSoundInfo, SampleResult, SoundState, ThisScreenPrefs } from './types';
