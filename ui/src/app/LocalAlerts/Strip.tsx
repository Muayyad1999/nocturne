/**
 * The alert strip (`docs/dev/spec-local-alerts.md`, "What the screen shows"):
 * one line across the top of the window, in the layout and not over it, so
 * it pushes the window down by one line while something rings and covers
 * nothing a person or a test was about to click. It stays one line however
 * many alerts ring — the page moves once, not once per alert — and names the
 * alert that matters most (the worst, then the newest) before its first tone
 * starts. "N more need attention" opens the list of every alert ringing here.
 *
 * A press on a line's buttons in the half second after the line changed or
 * moved does nothing, and neither does one that began before it did, however
 * long it was held: a click aimed at what was there acknowledges nothing.
 * "Mute here" and the button that opens the list do the same whatever the
 * line says, so they always work: in a storm the line changes several times a
 * second, and that is when somebody reaches for them.
 */

import { BellOff, BellRing, ChevronDown, CircleCheck, ExternalLink, Volume2, VolumeX, X } from 'lucide-react';
import { useEffect, useId, useLayoutEffect, useRef, useState, type ComponentProps, type MouseEvent, type RefObject } from 'react';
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

/** How long after a line changed a press on its buttons is ignored. */
export const PRESS_GUARD_MS = 500;

/** How many alerts the list shows at a time: a network that loses its core rings for hundreds. */
export const LIST_PAGE = 100;

/** Monitoring → Alerts, with the alert's drawer open. */
export function alertPath(alertId: string): string {
  return `/monitoring/alerts?alert=${encodeURIComponent(alertId)}`;
}

function toneOf(line: StripLine) {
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

/**
 * Keeps a press from landing on buttons that have just become another
 * alert's. `target` says what they do and where they are: a press counts when
 * that has been so for half a second, and was so when the press began.
 */
function usePressGuard(target: string, opening?: RefObject<boolean>) {
  // On the clock nobody sets: one set back an hour would refuse every press for that hour.
  const since = useRef(0);
  const pressedOn = useRef<string | null>(null);
  useLayoutEffect(() => {
    // The rows a list opens with take nobody's place.
    since.current = opening?.current ? -PRESS_GUARD_MS : performance.now();
  }, [target, opening]);
  return {
    onPointerDownCapture: () => {
      pressedOn.current = target;
    },
    onClickCapture: (event: MouseEvent) => {
      // A click from the keyboard has no press before it (`detail` is 0).
      const began = event.detail === 0 ? target : (pressedOn.current ?? target);
      pressedOn.current = null;
      if (performance.now() - since.current < PRESS_GUARD_MS || began !== target) event.stopPropagation();
    },
  };
}

interface LineProps {
  line: StripLine;
  runtime: Runtime;
  /** Where the line stands, as far as it can move its buttons. */
  place: string;
  /** The id of the words its buttons are described by, so that each says which alert it is for. */
  describedBy: string;
  /** Said instead of what this screen did about the alert. */
  instead?: string | null;
  /** In the list: whether the list is only now opening, with this line in it. */
  opening?: RefObject<boolean>;
  /** Called when the line takes the person to another page, so that the list can close. */
  onLeave?: () => void;
}

function Line({ line, runtime, place, describedBy, instead, opening, onLeave }: LineProps) {
  const navigate = useNavigate();
  const { alert } = line;
  // Not whether sound waits: the press that turns it on may be one on these
  // buttons, and counts. "Turn on sound here" stands where its coming and
  // going moves none of them.
  const guard = usePressGuard([place, line.key, line.kind, line.silenced].join('|'), opening);
  /** A resolved line's pill says it all; a test's title does, but for why this screen is silent. */
  const words = instead ?? (line.kind === 'ringing' ? line.status : line.silence);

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
        {/* A name in Arabic starts at its right: `dir` has a narrow window cut its end, as it does a Latin one's. */}
        <span className={styles.title} dir="auto" title={alert?.title}>
          {alert ? alert.title : line.status}
        </span>
        <span className={styles.about}>
          {alert?.device && (
            <span className={styles.device} dir="auto" title={alert.device}>
              {alert.device}
            </span>
          )}
          {alert?.lab && <LabPill />}
          {words && (
            <span className={styles.status} data-whole={instead ? '' : undefined} title={words}>
              {words}
            </span>
          )}
        </span>
      </span>
      <span className={styles.actions} {...guard}>
        {/* Once, on the strip: one click turns sound on for every alert in the list. */}
        {line.heldBack && !opening && (
          <Button size="sm" variant="primary" icon={Volume2} className={styles.turnOn} onClick={() => void turnOnSound()}>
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

/** What the list holds: every alert ringing here, or, once none does, those that have just resolved. */
function listTitle(lines: readonly StripLine[]): string {
  return lines.some((line) => line.kind === 'ringing') ? 'Ringing on this screen' : 'Resolved a moment ago';
}

/** Whether the line is about an alert only monitoring can say anything new of: one of its rules'. What a log or a person raised does not wait for it. */
const waitsForMonitoring = (line: StripLine) => line.kind === 'ringing' && line.alert !== null && line.alert.rule_id !== null;

interface StripProps {
  runtime: Runtime;
  /** Says that monitoring is switched off and since when nobody looked, or null while it is on. */
  monitoringOff?: string | null;
}

/** The list, a hundred alerts at once and the rest when asked for. */
function RingingList({ lines, runtime, monitoringOff, close }: StripProps & { lines: readonly StripLine[]; close: () => void }) {
  const id = useId();
  const [shown, setShown] = useState(LIST_PAGE);
  const left = lines.length - shown;
  const opening = useRef(true);
  // Runs after the rows' own layout effects, which read it. Given back for
  // the second time React's strict mode mounts everything.
  useEffect(() => {
    opening.current = false;
    return () => {
      opening.current = true;
    };
  }, []);
  return (
    <>
      <div className={styles.panelHeader}>
        <h2 className={styles.panelTitle}>{listTitle(lines)}</h2>
        <MuteMenu />
      </div>
      {monitoringOff && lines.some(waitsForMonitoring) && <p className={styles.panelNote}>{monitoringOff}.</p>}
      <ul className={styles.list}>
        {lines.slice(0, shown).map((line, row) => (
          <li key={line.key} className={styles.item} data-tone={toneOf(line)}>
            <Line line={line} runtime={runtime} place={`row ${row}`} opening={opening} describedBy={`${id}-${line.key}`} onLeave={close} />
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

/** "3 more need attention", of which a narrow window has room for "3 more"; the button keeps its whole name. */
function OthersWords({ text }: { text: string }) {
  const [, short = text, rest = ''] = /^(\d+ more)( .*)$/.exec(text) ?? [];
  return (
    <>
      {short}
      <span className={styles.spare}>{rest}</span>
    </>
  );
}

/** What the limit of sounds held back. Where the window is narrow the reason gives its room to the alert's name, and is the tooltip. */
function DroppedWords({ count }: { count: number }) {
  const short = `${count === 1 ? '1 alert' : `${count} alerts`} made no sound`;
  const reason = ': too many at once';
  return (
    <span className={styles.dropped} title={short + reason}>
      {short}
      <span className={styles.spare}>{reason}</span>
    </span>
  );
}

export function Strip({ runtime, monitoringOff = null }: StripProps) {
  const lines = useStrip((state) => state.lines);
  const dropped = useStrip((state) => state.dropped);
  const id = useId();
  const primary = lines[0];
  if (!primary) return null;
  const others = othersText(lines);

  return (
    <section className={styles.strip} aria-label="Alerts that need attention" data-tone={toneOf(primary)}>
      {/* What stands after the line pushes its buttons aside when it comes and goes. */}
      <Line
        line={primary}
        runtime={runtime}
        place={`strip, ${others ? 'others' : 'alone'}, ${dropped > 0 ? 'dropped' : 'heard'}`}
        describedBy={id}
        instead={waitsForMonitoring(primary) ? monitoringOff : null}
      />
      {dropped > 0 && <DroppedWords count={dropped} />}
      {others && (
        <Popover
          aria-label={listTitle(lines)}
          placement="bottom-end"
          className={styles.panel}
          trigger={
            <Button size="sm" variant="ghost" trailingIcon={ChevronDown}>
              <OthersWords text={others} />
            </Button>
          }
        >
          {(close) => <RingingList lines={lines} runtime={runtime} monitoringOff={monitoringOff} close={close} />}
        </Popover>
      )}
      <MuteMenu />
    </section>
  );
}
