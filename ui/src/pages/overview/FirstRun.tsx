/**
 * What the very first person sees: an inventory with nothing in it.
 *
 * Three doors, one sentence each. The first builds the demo campus — simulated
 * devices that behave like real ones, so within a few seconds this screen has
 * something true to show; everything from it carries the LAB mark for ever.
 * The second goes to the inventory, where "Add device" is the primary action.
 * The third, *Discover my network*, opens Discovery, which offers this
 * machine's own networks as places to start. It asks `app.methods` itself
 * and is left out of a build without discovery: a door that leads to "not in
 * this build" is worse than a door that is not there.
 */

import { FlaskConical, Plus, Radar, Rocket } from 'lucide-react';
import { Link } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import styles from './FirstRun.module.css';

export interface FirstRunProps {
  /** Whether this build can simulate a network at all. */
  canSimulate: boolean;
  onExploreDemo: () => void;
  starting: boolean;
}

export function FirstRun({ canSimulate, onExploreDemo, starting }: FirstRunProps) {
  const canDiscover = useHasMethod('discovery.scan') === true;
  return (
    <section className={styles.welcome} aria-labelledby="overview-welcome">
      <h2 id="overview-welcome" className={styles.title}>
        Nothing is in the inventory yet
      </h2>
      <p className={styles.lead}>
        This screen opens the morning with what is down, what is firing and what changed. It has
        nothing to read until Nocturne knows about a device.
      </p>

      <div className={styles.doors}>
        {canSimulate && (
          <article className={styles.door}>
            <span className={styles.icon}>
              <Icon icon={FlaskConical} size={18} />
            </span>
            <h3 className={styles.doorTitle}>Explore the demo network</h3>
            <p className={styles.doorText}>
              A simulated campus runs inside the engine — devices, links, configurations and
              findings — so you can try everything, safely, before touching your own network.
            </p>
            <Button variant="primary" icon={Rocket} loading={starting} onClick={onExploreDemo}>
              Start the demo network
            </Button>
          </article>
        )}

        <article className={styles.door}>
          <span className={styles.icon}>
            <Icon icon={Plus} size={18} />
          </span>
          <h3 className={styles.doorTitle}>Add a device</h3>
          <p className={styles.doorText}>
            Name it, give it an address and a credential, and test the connection before saving
            anything. Nothing is read from it until you ask.
          </p>
          <Link className={styles.secondary} to="/devices">
            Go to Devices
          </Link>
        </article>

        {canDiscover && (
          <article className={styles.door}>
            <span className={styles.icon}>
              <Icon icon={Radar} size={18} />
            </span>
            <h3 className={styles.doorTitle}>Discover my network</h3>
            <p className={styles.doorText}>
              Sweep the networks this machine is on, or ranges you name, and see what answers and
              what it is. Nothing joins the inventory until you choose it.
            </p>
            <Link className={styles.secondary} to="/discovery">
              Go to Discovery
            </Link>
          </article>
        )}
      </div>
    </section>
  );
}
