/**
 * One event in full: what the device did and why, in the simulator's words,
 * the packet layer by layer as it has it, and how it got here.
 */

import { CircleCheck, OctagonExclamationPoint } from 'lucide-react';
import type { LinkView, PacketEvent } from '@/api/types/lab';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { KIND_WORD, packetTime, type Recording, wayTo } from './packets';
import styles from './Packets.module.css';

export interface PacketDetailProps {
  event: PacketEvent;
  events: Recording['events'];
  nameOf: (node: number) => string;
  /** The cable an event crossed, when it is still in the lab. */
  linkOf: (link: number) => LinkView | undefined;
  /** The list shows this packet and nothing else. */
  alone: boolean;
  onAlone: () => void;
}

export function PacketDetail({ event, events, nameOf, linkOf, alone, onAlone }: PacketDetailProps) {
  const way = wayTo(events, event);
  // Each device once as the packet reaches it: it begins where the first
  // event is and goes on with every cable it crossed.
  const stations = way.filter((step, index) => index === 0 || step.kind === 'received');
  const begins = way[0]?.parent !== 0;
  const at = nameOf(event.at);

  return (
    <section className={styles.detail} aria-label="The chosen event">
      <header className={styles.detailHead} data-kind={event.kind}>
        {event.kind === 'dropped' && <Icon icon={OctagonExclamationPoint} size={16} />}
        {event.kind === 'delivered' && <Icon icon={CircleCheck} size={16} />}
        <h3>
          {event.kind === 'dropped'
            ? `Dropped at ${at}`
            : event.kind === 'received' && event.from != null
              ? `Came in at ${at} from ${nameOf(event.from)}`
              : `${KIND_WORD[event.kind]} ${event.kind === 'delivered' ? 'at' : 'by'} ${at}`}
        </h3>
      </header>
      <p className={styles.summary}>{event.summary}</p>
      {event.decision && (
        <p className={styles.decision} data-kind={event.kind}>
          {event.decision}
        </p>
      )}

      <dl className={styles.facts}>
        <dt>Time</dt>
        <dd className={styles.mono}>{packetTime(event.time)}</dd>
        {event.interface && (
          <>
            <dt>Port</dt>
            <dd className={styles.mono}>{event.interface}</dd>
          </>
        )}
        {event.link != null && !linkOf(event.link) && (
          <>
            <dt>Cable</dt>
            <dd>It is no longer in this lab.</dd>
          </>
        )}
        {stations.length > 1 && (
          <>
            <dt>Its way</dt>
            <dd>
              {begins && '… '}
              {stations.map((step) => nameOf(step.at)).join(' → ')}
            </dd>
          </>
        )}
      </dl>

      <ol className={styles.layers} aria-label="Layers of the packet">
        {event.layers.map((layer, index) => (
          <li key={index}>
            <h4>
              <span className={styles.layerNumber}>Layer {layer.layer}</span> {layer.title}
            </h4>
            {layer.lines.length > 0 && (
              <ul>
                {layer.lines.map((line, place) => (
                  <li key={place}>{line}</li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ol>

      <div>
        <Button size="sm" aria-pressed={alone} onClick={onAlone}>
          {alone ? 'Show the others again' : 'Only this packet'}
        </Button>
      </div>
    </section>
  );
}
