/**
 * A device that is a real SSH server: a lab router's console on a real port.
 * Serving it again on the same port gives it a new host key, which is what
 * replacing a device, or making its keys again, looks like from here.
 */

import type { Rpc } from './seed';

export interface SshDevice {
  id: string;
  port: number;
  /** Another key from now on, at the same address. */
  replace: () => Promise<void>;
}

export async function sshDevice(rpc: Rpc, name: string): Promise<SshDevice> {
  const lab = await rpc<{ id: string }>('labs.create', { name: `${name} bench` });
  await rpc('labs.node.add', { lab_id: lab.id, model: 'router', name: 'R1' });
  const expose = (port: number) =>
    rpc<{ id: string; address: string }>('labs.expose', { lab_id: lab.id, node: 'R1', protocol: 'ssh', port });
  let exposed = await expose(0);
  const port = Number(exposed.address.split(':').pop());
  const credential = await rpc<{ id: string }>('credentials.create', {
    name: `${name} login`,
    username: 'netops',
    password: 'not-a-real-password',
  });
  const device = await rpc<{ id: string }>('devices.create', {
    name,
    address: '127.0.0.1',
    port,
    transport: 'ssh',
    profile: 'cisco_ios',
    credential_id: credential.id,
  });
  return {
    id: device.id,
    port,
    async replace() {
      await rpc('labs.unexpose', { id: exposed.id });
      exposed = await expose(port);
    },
  };
}
