/**
 * An interface name as a port label: the short form every network engineer
 * writes. Full names (`GigabitEthernet1/0/11`) are four times as wide as the
 * gap between two cards, so a drawing labelled with them is a drawing of
 * overlapping text — which is what the backend's own first attempt looked
 * like. The long form stays in the panels, where there is room for it.
 */
const SHORT_FORMS: readonly (readonly [string, string])[] = [
  ['TenGigabitEthernet', 'Te'],
  ['TwentyFiveGigE', 'Twe'],
  ['FortyGigabitEthernet', 'Fo'],
  ['HundredGigE', 'Hu'],
  ['GigabitEthernet', 'Gi'],
  ['FastEthernet', 'Fa'],
  ['Port-channel', 'Po'],
  ['Bundle-Ether', 'BE'],
  ['TenGigE', 'Te'],
  ['Ethernet', 'Et'],
  ['Loopback', 'Lo'],
  ['Vlan', 'Vl'],
  ['Tunnel', 'Tu'],
  ['Serial', 'Se'],
  ['Management', 'Ma'],
];

export function shortInterface(name: string | undefined): string {
  if (!name) return '';
  for (const [long, short] of SHORT_FORMS) {
    if (name.startsWith(long)) return `${short}${name.slice(long.length)}`;
  }
  return name;
}
