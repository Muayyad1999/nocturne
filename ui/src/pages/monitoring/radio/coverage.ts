/**
 * What the list does not show, and why: how far the radio reads got.
 *
 * An empty list has at least six different meanings, from "no device of a
 * type whose radios are collected" to "every read failed", and the person in
 * front of it can only do something about it when it says which.
 */

import type { RadioDeviceCoverage, RadioReadState } from '@/api/types/monitor';
import type { RadioSettings } from '@/api/types/radio';
import { formatCount, plural } from '@/lib/format';

export type Counts = Record<RadioReadState, number>;

export function countStates(devices: readonly RadioDeviceCoverage[]): Counts {
  const counts: Counts = { ok: 0, unsupported: 0, no_radio: 0, failed: 0, held: 0, never: 0 };
  for (const { state } of devices) counts[state] += 1;
  return counts;
}

/** `1 has`, `3 have`. */
function have(count: number): string {
  return `${formatCount(count)} ${count === 1 ? 'has' : 'have'}`;
}

function be(count: number): string {
  return `${formatCount(count)} ${count === 1 ? 'is' : 'are'}`;
}

/**
 * Every state that occurs, each in words of its own. The list beside it goes
 * on showing what was read before, so where a read failed or was put off this
 * says that it speaks of the latest attempt.
 */
export function coverageSentence(counts: Counts): string {
  const rest = [
    counts.failed > 0 ? `${formatCount(counts.failed)} could not be read` : null,
    counts.held > 0 ? `${be(counts.held)} not read while a radio change holds ${counts.held === 1 ? 'it' : 'them'}` : null,
    counts.never > 0 ? `${have(counts.never)} not been read yet` : null,
    counts.no_radio > 0 ? `${have(counts.no_radio)} no radio` : null,
    counts.unsupported > 0 ? `${be(counts.unsupported)} of a type whose radios are not collected` : null,
  ].filter((entry) => entry !== null);
  if (rest.length === 0) return `Radios were read on ${plural(counts.ok, 'device')}.`;
  const lately = counts.failed + counts.held > 0;
  return counts.ok === 0
    ? `${lately ? 'At the latest attempt no radio' : 'No radio'} was read. Of the devices, ${rest.join('; ')}.`
    : `${lately ? 'At the latest attempt radios' : 'Radios'} were read on ${plural(counts.ok, 'device')}. Of the others, ${rest.join('; ')}.`;
}

/** Why no radio of a device can be chosen by name when two are paired by hand. */
export function whyNoneToChoose(state: RadioReadState | undefined): string {
  const instead = 'Type its interface as the device names it.';
  switch (state) {
    case 'no_radio':
      return 'This device had no radio when it was last read.';
    case 'unsupported':
      return `Radios are not collected from a device of this type. ${instead}`;
    case 'failed':
      return `Its radios could not be read at the latest attempt. ${instead}`;
    case 'held':
      return `Its radios are not read while a radio change holds the device. ${instead}`;
    default:
      return `No radio has been read on this device yet. ${instead}`;
  }
}

/** The devices a person can do something about: the read failed, waits, or never ran. */
export function unread(devices: readonly RadioDeviceCoverage[]): RadioDeviceCoverage[] {
  const order: RadioReadState[] = ['failed', 'held', 'never'];
  return devices
    .filter(({ state }) => order.includes(state))
    .sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
}

/**
 * What a device is, is found out when Nocturne first connects to it. Until
 * then its entry says so in `error`, and a reading of every device passes it by.
 */
const typeUnknown = ({ state, error }: RadioDeviceCoverage) => state === 'never' && error != null;

/** Whether a reading of every device would find one to ask. Without one it is refused. */
export function anyToAsk(devices: readonly RadioDeviceCoverage[]): boolean {
  return devices.some((device) => device.state !== 'unsupported' && !typeUnknown(device));
}

export interface WhyEmpty {
  title: string;
  description: string;
  /** What fills the list from here. */
  next: 'add_devices' | 'read' | 'pair' | 'device_types' | null;
}

export interface Reading {
  /** Whether a device type that can read a radio exists; `undefined`: not known. */
  typesRead: boolean | undefined;
  /** Whether radios are read without anybody asking. */
  byItself: boolean;
}

/** What to do where nothing reads a radio unless somebody asks. */
const ONLY_WHEN_ASKED =
  'This version of Nocturne does not read radios by itself: read them here, or let a schedule collect from the devices.';

/** Where the type that read them has been taken away since. */
const NO_MORE = 'No device type here reads radios any more, so nothing is added to what was read.';

/**
 * Said where there are links, and so no empty list to say it: why nothing is
 * read of them, and nothing more will be.
 */
export function nothingReads(anyRead: boolean): string {
  return anyRead
    ? NO_MORE
    : 'This version of Nocturne cannot read radios yet, so nothing is known of a link but what was entered by hand. Reading MikroTik radios comes with a later version.';
}

/** Why no link is listed when no filter hides one. */
export function whyNoLinks(
  devices: readonly RadioDeviceCoverage[],
  settings: Pick<RadioSettings, 'enabled' | 'pair_after_reads'> | undefined,
  { typesRead, byItself }: Reading,
): WhyEmpty {
  const counts = countStates(devices);
  // Ahead of an empty inventory: no device that is added would change it.
  if (typesRead === false && counts.unsupported === devices.length) {
    return {
      title: 'This version of Nocturne cannot read radios yet',
      description:
        'The reason is not your radios or your settings, and this page has sent nothing to them. Reading MikroTik radios comes with a later version. Until then only a device type of your own can read one.',
      next: 'device_types',
    };
  }
  if (devices.length === 0) {
    return {
      title: 'No device to read radios from',
      description: 'Radio links are found in what Nocturne reads from the devices in the inventory, and there are none yet.',
      next: 'add_devices',
    };
  }
  if (counts.ok > 0) {
    return {
      title: 'No point-to-point link was found',
      description:
        settings?.enabled === false
          ? `Radios were read on ${plural(counts.ok, 'device')}. Radio links are switched off in the settings, so none is listed by itself. Any two radios can be paired by hand.`
          : `Radios were read on ${plural(counts.ok, 'device')}. A link is listed by itself when a master has had the same single peer ${
              settings?.pair_after_reads == null ? 'on several reads' : `on ${plural(settings.pair_after_reads, 'read')}`
            } running, and that peer is a radio Nocturne knows or the only one the master can serve. Any other two radios can be paired by hand.${
              byItself ? '' : ` ${typesRead === false ? NO_MORE : ONLY_WHEN_ASKED}`
            }`,
      // Reading once more is what is missing where nobody else does it.
      next: byItself || typesRead === false || settings?.enabled === false ? 'pair' : 'read',
    };
  }
  if (counts.failed > 0) {
    return {
      title: 'No radio could be read',
      description: `The read failed on ${plural(counts.failed, 'device')}. The reasons are listed below.`,
      next: 'read',
    };
  }
  const unknown = devices.filter(typeUnknown).length;
  if (unknown > 0 && counts.held === 0 && unknown === counts.never) {
    return {
      title: 'No radio has been read',
      description: `What ${unknown === 1 ? 'one of your devices is' : `${formatCount(unknown)} of your devices are`} has not been found out yet, and radios are read only where the device type is known. Test the connection on the device’s page, or choose its type there.`,
      next: 'add_devices',
    };
  }
  if (counts.never > 0 || counts.held > 0) {
    return {
      title: 'The radios have not been read yet',
      description:
        counts.never > 0
          ? byItself
            ? 'Nocturne reads them by itself at its next turn. Read them now to see the links at once.'
            : ONLY_WHEN_ASKED
          : 'A radio change holds the devices. They are read again when it has ended.',
      next: counts.never > 0 ? 'read' : null,
    };
  }
  const others =
    counts.unsupported > 0 ? ` ${be(counts.unsupported)} of a type whose radios Nocturne cannot read.` : '';
  if (counts.no_radio > 0) {
    return {
      // What was not asked has no radio only as far as anybody knows.
      title: counts.unsupported > 0 ? 'No radio was found' : 'None of your devices has a radio',
      description:
        counts.no_radio === 1
          ? `One device was read, and it has none.${others}`
          : `${plural(counts.no_radio, 'device was', 'devices were')} read, and none of them has one.${others}`,
      next: counts.unsupported > 0 ? 'device_types' : null,
    };
  }
  return {
    title: 'Radios are not collected from your devices',
    description:
      counts.unsupported === 1
        ? 'The one device in your inventory is of a type whose radios Nocturne cannot read.'
        : `None of your ${plural(counts.unsupported, 'device')} is of a type whose radios Nocturne can read.`,
    next: 'device_types',
  };
}
