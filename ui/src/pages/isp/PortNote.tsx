/**
 * The way to a customer's port.
 *
 * What is written about an account changes nothing on the network
 * (`crates/nocturne-isp/tests/boundaries.rs`), and a page that says "shutting
 * their port is a change somebody makes on the router" owes whoever reads it
 * the router. This is that line: which interface, on which device, as a link
 * to the device's own page, where a change is made and approved.
 */

import { Link } from 'react-router';
import type { Service } from '@/api/types/isp';
import { useDeviceNamer } from './data';
import styles from './isp.module.css';

export function PortNote({ service }: { service: Service }) {
  const nameOf = useDeviceNamer();
  const { device_id: device, interface: port } = service;
  return (
    <p className={styles.note}>
      {device === null ? (
        'Which device serves them is not recorded, so there is no way to their port from here.'
      ) : (
        <>
          {port === null ? 'They are served by' : `Their port is ${port} on`}{' '}
          <Link to={`/devices/${device}`}>{nameOf(device)}</Link>. A change to it is made there.
        </>
      )}
    </p>
  );
}
