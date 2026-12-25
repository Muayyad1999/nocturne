/**
 * The alert strip (`docs/dev/spec-local-alerts.md`, "What the screen shows"):
 * one line across the top of the window, in the layout and not over it, so
 * it pushes the window down by one line while something rings and covers
 * nothing a person or a test was about to click. It stays one line however
 * many alerts ring — the page moves once, not once per alert — and names the
 * alert that matters most (the worst, then the newest) before its first tone
 * starts. "N more need attention" opens the list of every alert ringing here.
 *
 * A press on the strip in the half second after its lines changed does
 * nothing, and neither does one that began before they changed, however long
 * it was held: a click aimed at what was there acknowledges nothing.
 */

import { BellOff, BellRing, ChevronDown, CircleCheck, ExternalLink, Volume2, VolumeX, X } from 'lucide-react';
import { useId, useLayoutEffect, useRef, useState, type ComponentProps, type MouseEvent } from 'react';
import { Link, useNavigate } from 'react-router';
import { Button } from '@/design/Button';
import { DropdownMenu } from '@/design/DropdownMenu';
import type { MenuEntry } from '@/design/Menu';
import { Popover } from '@/design/Popover';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { askToAcknowledge } from './AckDialog';
import { mutedNow } from './prefs';
import { moreText, useStrip, type Runtime, type StripLine } from './runtime';
import { severityTone } from './severity';
import { SeverityMark } from './SeverityMark';
import styles from './Strip.module.css';
import { MUTE_CHOICES, muteThisScreen, turnOnSound, unmuteThisScreen, useThisScreen } from './thisScreen';

/** How long after the strip changed a press on it is ignored. */
export const PRESS_GUARD_MS = 500;

/** How many alerts the list shows at a time: a network that loses its core rings for hundreds. */
export const LIST_PAGE = 100;

/** Monitoring → Alerts, with the alert's drawer open. */
export function alertPath(alertId: string): string {
  return `/monitoring/alerts?alert=${encodeURIComponent(alertId)}`;
}

function toneOf(line: StripLine) {
  if (line.kind === 'test') return 'info';
  if (line.kind === 'resolved') return 'ok';
  return line.alert ? severityTone(line.alert.severity) : 'info';
}

/** A quiet button of the strip: where the window is narrow it keeps its icon and its name, and gives its words' room to the alert. */
function QuietButton({ children, ...rest }: Omit<ComponentProps<typeof Button>, 'size' | 'variant' | 'title' | 'children'> & { children: string }) {
  return (
    <Button size="sm" variant="ghost" title={children} {...rest}>
      <span className={styles.label}>{children}</span>
    </Button>
  );
}

function MuteMenu() {
  const [prefs] = useThisScreen();
  const muted = mutedNow(prefs, Date.now());
  const items: MenuEntry[] = [
    { type: 'label', label: 'Sound and speech on this screen only' },
    ...MUTE_CHOICES.map((choice) => ({ label: choice.label, onSelect: () => muteThisScreen(choice.ms) })),
    ...(muted ? [{ type: 'separator' } as const, { label: 'Unmute this screen', onSelect: unmuteThisScreen }] : []),
  ];
  return (
    <DropdownMenu
      aria-label="Mute this screen"
      placement="bottom-end"
      items={items}
      trigger={
        <QuietButton icon={VolumeX} trailingIcon={ChevronDown}>
          Mute here
        </QuietButton>
      }
    />
  );
}

interface LineProps {
  line: StripLine;
  runtime: Runtime;
  /** In the list: the id of the words its buttons are described by, so that each says which alert it is for. */
  describedBy?: string;
  /** Called when the line takes the person to another page, so that the list can close. */
  onLeave?: () => void;
}

function Line({ line, runtime, describedBy, onLeave }: LineProps) {
  const navigate = useNavigate();
  const { alert } = line;
  /** A resolved line's pill says it all; a test's title does, but for why this screen is silent. */
  const words = line.kind === 'ringing' ? line.status : line.silence;

  return (
    <div className={styles.line}>
      <span className={styles.what} id={describedBy} data-lab={alert?.lab || undefined}>
        {line.kind === 'test' ? (
          <StatusPill tone="info" icon={BellRing}>
            Test
          </StatusPill>
        ) : line.kind === 'resolved' ? (
          <StatusPill tone="ok" icon={CircleCheck}>
            Resolved
          </StatusPill>
        ) : (
          alert && <SeverityMark severity={alert.severity} />
        )}
        <span className={styles.title} title={alert?.title}>
          {alert ? alert.title : line.status}
        </span>
        <span className={styles.about}>
          {alert?.device && (
            <span className={styles.device} title={alert.device}>
              {alert.device}
            </span>
          )}
          {alert?.lab && <LabPill />}
          {words && (
            <span className={styles.status} title={words}>
              {words}
            </span>
          )}
        </span>
      </span>
      <span className={styles.actions}>
        {/* Once, on the strip: one click turns sound on for every alert in the list. */}
        {line.heldBack && !describedBy && (
          <Button size="sm" variant="primary" icon={Volume2} onClick={() => void turnOnSound()}>
            Turn on sound here
          </Button>
        )}
        {line.kind === 'ringing' && alert && (
          <>
            <Button size="sm" aria-describedby={describedBy} onClick={() => askToAcknowledge(alert)}>
              Acknowledge…
            </Button>
            {line.silenced ? (
              <QuietButton icon={X} aria-describedby={describedBy} onClick={() => runtime.dismiss(alert.id)}>
                Dismiss here
              </QuietButton>
            ) : (
              <QuietButton icon={BellOff} aria-describedby={describedBy} onClick={() => runtime.silence(alert.id)}>
                Silence here
              </QuietButton>
            )}
          </>
        )}
        {line.kind === 'test' ? (
          <QuietButton icon={X} onClick={() => runtime.dismissTest()}>
            Dismiss
          </QuietButton>
        ) : (
          alert && (
            <QuietButton
              icon={ExternalLink}
              aria-describedby={describedBy}
              onClick={() => {
                onLeave?.();
                void navigate(alertPath(alert.id));
              }}
            >
              Open
            </QuietButton>
          )
        )}
      </span>
    </div>
  );
}

/** Every alert ringing here, the first hundred at once and the rest when asked for. */
function RingingList({ lines, runtime, close }: { lines: readonly StripLine[]; runtime: Runtime; close: () => void }) {
  const id = useId();
  const [shown, setShown] = useState(LIST_PAGE);
  const left = lines.length - shown;
  return (
    <>
      <div className={styles.panelHeader}>
        <h2 className={styles.panelTitle}>Ringing on this screen</h2>
        <MuteMenu />
      </div>
      <ul className={styles.list}>
        {lines.slice(0, shown).map((line) => (
          <li key={line.key} className={styles.item} data-tone={toneOf(line)}>
            <Line line={line} runtime={runtime} describedBy={`${id}-${line.key}`} onLeave={close} />
          </li>
        ))}
        {left > 0 && (
          <li className={styles.rest}>
            <Button size="sm" onClick={() => setShown(shown + LIST_PAGE)}>
              Show {Math.min(left, LIST_PAGE)} more of {left}
            </Button>
          </li>
        )}
      </ul>
      <Link className={styles.allAlerts} to="/monitoring/alerts" onClick={close}>
        Open Monitoring → Alerts
      </Link>
    </>
  );
}

/** What the list's button says: how many more ring here, else how many have just resolved beside the one on the line. */
function othersText(lines: readonly StripLine[]): string | null {
  const others = lines.slice(1);
  const ringing = others.filter((line) => line.kind === 'ringing').length;
  if (ringing > 0) return moreText(ringing);
  return others.length > 0 ? `${others.length} resolved` : null;
}

export function Strip({ runtime }: { runtime: Runtime }) {
  const lines = useStrip((state) => state.lines);
  const dropped = useStrip((state) => state.dropped);
  // What a press could land on: which lines, in which order, with which buttons.
  const shape = lines.map((line) => `${line.key}:${line.kind}:${line.heldBack}:${line.silenced}`).join('|');
  const changedAt = useRef(0);
  const pressedOn = useRef<string | null>(null);
  useLayoutEffect(() => {
    changedAt.current = Date.now();
  }, [shape]);

  const primary = lines[0];
  if (!primary) return null;
  const others = othersText(lines);

  const onPress = () => {
    pressedOn.current = shape;
  };
  const guard = (event: MouseEvent) => {
    // A click from the keyboard has no press before it (`detail` is 0).
    const began = event.detail === 0 ? shape : (pressedOn.current ?? shape);
    pressedOn.current = null;
    if (Date.now() - changedAt.current >= PRESS_GUARD_MS && began === shape) return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <section
      className={styles.strip}
      aria-label="Alerts that need attention"
      data-tone={toneOf(primary)}
      onPointerDownCapture={onPress}
      onClickCapture={guard}
    >
      <Line line={primary} runtime={runtime} />
      {dropped > 0 && (
        <span className={styles.dropped}>
          {dropped === 1 ? '1 alert' : `${dropped} alerts`} made no sound: too many at once
        </span>
      )}
      {others && (
        <Popover
          aria-label="Ringing on this screen"
          placement="bottom-end"
          className={styles.panel}
          trigger={
            <Button size="sm" variant="ghost" trailingIcon={ChevronDown}>
              {others}
            </Button>
          }
        >
          {(close) => <RingingList lines={lines} runtime={runtime} close={close} />}
        </Popover>
      )}
      <MuteMenu />
    </section>
  );
}
