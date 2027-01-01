/**
 * Two switches to be reached over the network: simulated ones behind SSH
 * ports of this computer, so to the engine they are devices like any others,
 * with an address, a credential and no mark of a lab on them. The VLANs are
 * where a switch keeps them: in `vlan.dat`, and in no line of the
 * configuration.
 */

import type { Rpc } from './seed';

/** The password the two ask for. */
export const SWITCH_PASSWORD = 'Winter-2027';

const LOGIN = `username admin privilege 15 secret ${SWITCH_PASSWORD}
enable secret ${SWITCH_PASSWORD}
!`;

const SOUTH = `hostname SOUTH-CORE
!
${LOGIN}
ip routing
!
interface GigabitEthernet1/0/1
 description To NORTH-SW
 switchport mode trunk
!
interface GigabitEthernet1/0/5
 switchport mode access
 switchport access vlan 10
!
interface Vlan10
 ip address 10.10.10.1 255.255.255.0
!
interface Vlan50
 ip address 10.10.50.1 255.255.255.0
!
interface Vlan99
 ip address 10.10.99.1 255.255.255.0
!
ip route 192.0.2.0 255.255.255.0 10.10.99.2
!
line con 0
 login local
!
end
`;

const NORTH = `hostname NORTH-SW
!
${LOGIN}
interface GigabitEthernet1/0/1
 description To SOUTH-CORE
 switchport mode trunk
!
interface Vlan99
 ip address 10.10.99.2 255.255.255.0
!
line con 0
 login local
!
end
`;

const VLANS = 'vlan 10\n name STAFF\nvlan 50\n name VOICE\nvlan 99\n name MGMT\n';

/** The ids of `south-core` and `north-sw`, which nobody has read or backed up. */
export async function realSwitches(rpc: Rpc): Promise<[string, string]> {
  const site = await rpc<{ id: string }>('labs.import', {
    spec: {
      name: 'Site',
      nodes: [
        {
          name: 'SOUTH-CORE',
          model: 'switch-l3',
          x: 0,
          y: 0,
          powered: true,
          startup_config: SOUTH,
          vlan_dat: VLANS,
        },
        {
          name: 'NORTH-SW',
          model: 'switch-l3',
          x: 300,
          y: 0,
          powered: true,
          startup_config: NORTH,
          vlan_dat: VLANS,
        },
      ],
      links: [
        {
          a: { node: 'SOUTH-CORE', interface: 'GigabitEthernet1/0/1' },
          b: { node: 'NORTH-SW', interface: 'GigabitEthernet1/0/1' },
        },
      ],
    },
  });
  await rpc('labs.start', { id: site.id });
  const credential = await rpc<{ id: string }>('credentials.create', {
    name: 'Site switches',
    username: 'admin',
    password: SWITCH_PASSWORD,
    enable_secret: SWITCH_PASSWORD,
  });
  const add = async (node: string) => {
    const open = await rpc<{ address: string }>('labs.expose', {
      lab_id: site.id,
      node,
      protocol: 'ssh',
      port: 0,
    });
    const [host, port] = open.address.split(':');
    const device = await rpc<{ id: string }>('devices.create', {
      name: node.toLowerCase(),
      address: host,
      port: Number(port),
      transport: 'ssh',
      profile: 'cisco_ios',
      credential_id: credential.id,
      site: 'HQ',
    });
    return device.id;
  };
  return [await add('SOUTH-CORE'), await add('NORTH-SW')];
}
