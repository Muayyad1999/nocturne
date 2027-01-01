/**
 * *Follow packets*, the right-hand side: what has been recorded, a line for
 * each event, the buttons that step and play, and the chosen event in full.
 */

import {
  CircleCheck,
  CircleDotDashed,
  OctagonExclamationPoint,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  StepBack,
  StepForward,
  X,
} from 'lucide-react';
import { useMemo } from 'react';
import { useStore } from 'zustand';
import type { LabView, NodeView } from '@/api/types/lab';
import { Button, IconButton } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Select } from '@/design/Select';
import { Spinner } from '@/design/Spinner';
import { formatCount } from '@/lib/format';
import { nodeIndex } from './model';
import { PacketDetail } from './PacketDetail';
import { PacketList } from './PacketList';
import {
  deathOf,
  EVERYTHING,
  hopsOf,
  isFiltered,
  placeOf,
  PLAY_SPEEDS,
  shown,
  type PacketFilter,
} from './packets';
import { usePlayer } from './player';
import type { RecorderStore } from './recorder';
import styles from './Packets.module.css';

export interface PacketPanelProps {
  lab: LabView;
  store: RecorderStore;
  filter: PacketFilter;
  onFilter: (filter: PacketFilter) => void;
  /** Records again after it was turned off elsewhere or failed. */
  onAgain: () => void;
  onStart: () => void;
  starting: boolean;
  /** The device chosen on the canvas. */
  device: NodeView | null;
  onSendFrom: (node: NodeView) => void;
  onSendTo: (node: NodeView) => void;
  onClose: () => void;
}

export function PacketPanel(props: PacketPanelProps) {
  const { lab, store, filter, onFilter, device, onClose } = props;
  const state = useStore(store, (recorder) => recorder.state);

  return (
    <section className={styles.panel} aria-label="Packets">
      <header className={styles.head}>
        <h2>Packets</h2>
        {state.name === 'on' && (
          <span className={styles.recording} data-paused={lab.speed === 0 || undefined}>
            {lab.speed === 0 ? 'The lab is paused' : 'Recording'}
          </span>
        )}
        <IconButton
          size="sm"
          icon={X}
          aria-label="Stop following packets"
          onClick={onClose}
          className={styles.close}
        />
      </header>

      {!lab.running ? (
        <EmptyState
          icon={Play}
          size="compact"
          title="The lab is not running"
          description="Nothing moves in a stopped lab. Start it, and every packet is listed here as it goes."
          action={
            <Button variant="primary" size="sm" icon={Play} loading={props.starting} onClick={props.onStart}>
              Start the lab
            </Button>
          }
        />
      ) : state.name === 'failed' ? (
        <ErrorState
          size="compact"
          title="The packets could not be read"
          error={state.error}
          onRetry={props.onAgain}
        />
      ) : (
        <>
          {device && (
            <div className={styles.chosen} role="group" aria-label={`Packets and ${device.name}`}>
              <b>{device.name}</b>
              <Button
                size="sm"
                aria-pressed={filter.device === device.name}
                onClick={() =>
                  onFilter({ ...filter, device: filter.device === device.name ? null : device.name })
                }
              >
                Only here
              </Button>
              <Button size="sm" onClick={() => props.onSendFrom(device)}>
                Send from here
              </Button>
              <Button size="sm" onClick={() => props.onSendTo(device)}>
                Send to here
              </Button>
            </div>
          )}
          <Recorded {...props} waiting={state.name === 'off' || state.name === 'starting'} />
        </>
      )}
    </section>
  );
}

function Recorded({ lab, store, filter, onFilter, onAgain, waiting }: PacketPanelProps & { waiting: boolean }) {
  const recording = useStore(store, (recorder) => recorder.recording);
  const current = useStore(store, (recorder) => recorder.current);
  const playing = useStore(store, (recorder) => recorder.playing);
  const speed = useStore(store, (recorder) => recorder.speed);
  const ended = useStore(store, (recorder) => recorder.state.name === 'ended');

  const nodes = nodeIndex(lab.snapshot.nodes);
  const nameOf = (id: number) => nodes.get(id)?.name ?? 'a device that is gone';
  const deviceId = lab.snapshot.nodes.find((node) => node.name === filter.device)?.id;
  const { events } = recording;
  const list = useMemo(() => shown(events, filter, deviceId), [events, filter, deviceId]);
  const player = usePlayer(store, list, filter, true);

  const place = current ? placeOf(list, current.seq) : -1;
  const held = current !== null && list[place]?.seq === current.seq;
  const filtered = isFiltered(filter);

  return (
    <>
      <div className={styles.filters} role="group" aria-label="Show only">
        <Select
          size="sm"
          aria-label="Protocol"
          value={filter.protocol ?? ''}
          onChange={(event) => onFilter({ ...filter, protocol: event.target.value || null })}
          options={withChosen(
            [
              { value: '', label: 'Every protocol' },
              ...recording.protocols.map((name) => ({ value: name, label: name })),
            ],
            filter.protocol,
          )}
        />
        <Select
          size="sm"
          aria-label="Device"
          value={filter.device ?? ''}
          onChange={(event) => onFilter({ ...filter, device: event.target.value || null })}
          options={withChosen(
            [
              { value: '', label: 'Every device' },
              ...lab.snapshot.nodes
                .map((node) => ({ value: node.name, label: node.name }))
                .sort((a, b) => a.label.localeCompare(b.label, 'en', { numeric: true })),
            ],
            filter.device,
          )}
        />
        <Button
          size="sm"
          aria-pressed={filter.dropped}
          onClick={() => onFilter({ ...filter, dropped: !filter.dropped })}
        >
          Only dropped
        </Button>
        {filter.pdu !== null && (
          <Button size="sm" icon={X} aria-pressed onClick={() => onFilter({ ...filter, pdu: null })}>
            Only one packet
          </Button>
        )}
        {filter.trace !== null && (
          <Button size="sm" icon={X} aria-pressed onClick={() => onFilter({ ...filter, trace: null })}>
            Only the test packet
          </Button>
        )}
      </div>

      {ended && (
        <p className={styles.note} role="status">
          Somebody turned the recording off.
          <Button size="sm" onClick={onAgain}>
            Record again
          </Button>
        </p>
      )}
      {filter.trace !== null && <TraceVerdict lab={lab} store={store} trace={filter.trace} />}

      <PacketList
        events={list}
        current={current?.seq ?? null}
        nameOf={nameOf}
        onPick={(event) => store.setState({ current: event, playing: false })}
        empty={
          waiting ? (
            <>
              <Spinner size={14} /> Reading what has been recorded…
            </>
          ) : filtered && events.length > 0 ? (
            <>
              <p>Nothing recorded so far fits what you asked for.</p>
              <Button size="sm" onClick={() => onFilter(EVERYTHING)}>
                Show everything
              </Button>
            </>
          ) : lab.speed === 0 ? (
            <p>The lab is paused, so nothing moves. Give it a speed above.</p>
          ) : (
            <p>Nothing has moved yet. Send a packet, or wait: devices talk to each other by themselves.</p>
          )
        }
      />

      <p className={styles.count}>
        {filtered
          ? `${formatCount(list.length)} of ${formatCount(events.length)} events`
          : `${formatCount(events.length)} events`}
        {recording.forgotten > 0 &&
          `. Only the last ${formatCount(recording.capacity)} are kept; ${formatCount(recording.forgotten)} older ones are gone`}
      </p>

      <div className={styles.player} role="toolbar" aria-label="Play the packets">
        <IconButton size="sm" icon={SkipBack} aria-label="First event" disabled={list.length === 0} onClick={player.first} />
        <IconButton
          size="sm"
          icon={StepBack}
          aria-label="One event back"
          tooltip="One event back (←)"
          disabled={list.length === 0 || (held && place === 0)}
          onClick={player.back}
        />
        <IconButton
          size="sm"
          variant="primary"
          icon={playing ? Pause : Play}
          aria-label={playing ? 'Pause' : 'Play'}
          tooltip={playing ? 'Pause (Space)' : 'Play (Space)'}
          disabled={!playing && list.length === 0}
          onClick={player.toggle}
        />
        <IconButton
          size="sm"
          icon={StepForward}
          aria-label="One event on"
          tooltip="One event on (→)"
          disabled={list.length === 0 || (held && place === list.length - 1)}
          onClick={player.forward}
        />
        <IconButton size="sm" icon={SkipForward} aria-label="Last event" disabled={list.length === 0} onClick={player.last} />
        <Select
          size="sm"
          aria-label="How fast they are played"
          className={styles.pace}
          value={String(speed)}
          onChange={(event) => store.setState({ speed: Number(event.target.value) })}
          options={PLAY_SPEEDS.map((value) => ({ value: String(value), label: `${value}×` }))}
        />
        <span className={styles.position}>
          {held ? `${formatCount(place + 1)} of ${formatCount(list.length)}` : ''}
        </span>
      </div>

      {current ? (
        <PacketDetail
          event={current}
          events={events}
          nameOf={nameOf}
          linkOf={(id) => lab.snapshot.links.find((link) => link.id === id)}
          alone={filter.pdu === current.pdu}
          onAlone={() =>
            onFilter(
              filter.pdu === current.pdu ? { ...filter, pdu: null } : { ...EVERYTHING, pdu: current.pdu },
            )
          }
        />
      ) : (
        <p className={styles.hint}>
          Choose a line to see that packet on the canvas and layer by layer. ← and → step, Space plays.
        </p>
      )}
      <p className={styles.spoken} role="status">
        {current && !playing ? `${nameOf(current.at)}: ${current.summary}. ${current.decision}` : ''}
      </p>
    </>
  );
}

/** The choices, with the chosen one among them also when nothing offers it any more. */
function withChosen(options: { value: string; label: string }[], chosen: string | null) {
  return chosen === null || options.some((option) => option.value === chosen)
    ? options
    : [...options, { value: chosen, label: chosen }];
}

/** How the packet that was sent from here fared. */
export function TraceVerdict({ lab, store, trace }: { lab: LabView; store: RecorderStore; trace: number }) {
  const end = useStore(store, (recorder) => recorder.recording.ends.get(trace));
  const events = useStore(store, (recorder) => recorder.recording.events);
  const death = useMemo(() => (end ? deathOf(events, end) : undefined), [end, events]);
  const looked = useStore(store, (recorder) => death !== undefined && recorder.current?.seq === death.seq);
  const hops = useMemo(() => (end?.ok ? hopsOf(events, trace) : null), [end, events, trace]);

  return (
    <div className={styles.verdict} role="status" data-ok={end?.ok}>
      <Icon icon={end ? (end.ok ? CircleCheck : OctagonExclamationPoint) : CircleDotDashed} size={16} />
      <div>
        <b>
          {!end
            ? 'The test packet is on its way'
            : end.ok
              ? hops === null
                ? 'It arrived'
                : `It arrived after ${hops} ${hops === 1 ? 'hop' : 'hops'}`
              : 'It did not arrive'}
        </b>
        {/* While the place where it died is looked at, the reason is there. */}
        {!looked && (
          <p>
            {end
              ? end.summary
              : lab.speed === 0
                ? 'The lab is paused. It goes on when the lab does.'
                : 'It is played as it goes.'}
          </p>
        )}
        {death && !looked && (
          <Button size="sm" onClick={() => store.setState({ current: death, playing: false })}>
            Show where
          </Button>
        )}
      </div>
    </div>
  );
}
