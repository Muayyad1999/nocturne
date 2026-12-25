/**
 * One find, with the evidence for every field.
 *
 * The drawer is where a person decides whether to trust a proposal, so it
 * shows the engine's own sentences ("the server volunteered `SSH-2.0-…`
 * before any login") field by field, and what a device said — banners,
 * sysDescr, the name it gave itself — as plain text. A field nothing measured
 * is said to be unmeasured, not shown as "none"; and where nothing was sent at
 * all, no section reads as if something had been asked and gone unanswered.
 */

import { Ban, CircleCheck, CirclePlus, FlaskConical } from 'lucide-react';
import { Link } from 'react-router';
import type { Found } from '@/api/types/discovery';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { formatDuration } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import {
  evidenceGroups,
  identity,
  liveness,
  methodLabel,
  names,
  rttLabel,
  sourceLabel,
  standing,
  STANDING_LABEL,
  type Standing,
} from './reading';
import styles from './FindDrawer.module.css';

export interface FindDrawerProps {
  found: Found | null;
  onClose: () => void;
  onAdd: (addresses: string[]) => void;
  onIgnore: (addresses: string[]) => void;
}

const NOT_MEASURED = 'not measured';
const NOT_SENT = 'nothing was sent to it';

/** As the table shows it. */
const STANDING_PILL = {
  new: { tone: 'info', icon: CirclePlus },
  managed: { tone: 'ok', icon: CircleCheck },
  lab: { tone: 'maint', icon: FlaskConical },
  ignored: { tone: 'idle', icon: Ban },
} as const;

/** Where it stands, in the sentence under the drawer's title. */
function standingLine(where: Standing, found: Found): string {
  if (where === 'managed') return `In the inventory as ${found.device_name ?? found.device_id}`;
  if (where === 'lab') return 'Only in a lab: there is no such address on the real network to add';
  if (where === 'ignored') return 'On the ignore list: no scan offers it';
  return 'New: not in the inventory, not ignored';
}

function text(value: string | null | undefined, missing = NOT_MEASURED) {
  return value ? value : <span className={styles.quiet}>{missing}</span>;
}

export function FindDrawer({ found, onClose, onAdd, onIgnore }: FindDrawerProps) {
  if (!found) return <Drawer open={false} onClose={onClose} title="" />;
  const where = standing(found);
  const live = liveness(found);
  const asked = live.kind !== 'not_probed';
  const what = identity(found);
  const { own, dns } = names(found);

  const answered: KeyValueItem[] = asked
    ? [
        { label: 'Answered', value: live.label },
        { label: 'How we know', value: live.detail },
      ]
    : [{ label: 'Because', value: live.detail }];
  if (live.kind === 'answered' && live.rttMs !== null) {
    answered.push({ label: 'Round trip', value: rttLabel(live.rttMs) });
  }
  answered.push({ label: 'Found', value: formatDateTime(found.found_at) });

  const naming: KeyValueItem[] = [
    {
      label: 'Its own name',
      value: text(own, found.snmp ? 'the SNMP agent gave none' : asked ? 'no SNMP agent answered' : NOT_SENT),
    },
    { label: 'Reverse DNS', value: text(dns, asked ? 'none recorded' : 'not looked up') },
    {
      label: 'Hardware address',
      value: text(
        found.mac,
        found.told_by ? `${found.told_by.device_name} gave none` : 'not on a segment this machine is attached to',
      ),
      mono: found.mac !== null,
    },
    { label: 'Vendor', value: text(found.vendor, found.mac ? 'not in the OUI registry' : NOT_MEASURED) },
  ];

  const snmp = found.snmp;
  const suggested = found.suggested;

  const told = found.told_by;
  const toldUs: KeyValueItem[] = [];
  if (told) {
    toldUs.push(
      {
        label: 'Device',
        value: (
          <Link className={styles.link} to={`/devices/${told.device_id}`}>
            {told.device_name}
          </Link>
        ),
      },
      { label: 'From its table', value: told.protocol },
    );
    if (told.prefix) toldUs.push({ label: 'Next hop to', value: told.prefix, mono: true });
    toldUs.push({ label: 'On its interface', value: text(told.local_interface, 'not named'), mono: true });
    // An ARP cache and a routing table have no such columns: "not named" would
    // read as something the neighbour was asked and did not say.
    if (told.protocol !== 'arp' && told.protocol !== 'route') {
      toldUs.push(
        { label: 'Its interface', value: text(told.remote_interface, 'not named'), mono: true },
        { label: 'Reported as', value: text(told.reported_name, 'not named') },
        { label: 'Capabilities', value: text(told.capabilities, 'none reported') },
      );
    }
    toldUs.push({
      label: 'Path from the seed',
      value: found.path.length > 0 ? found.path.join(' → ') : text(null),
    });
  }

  return (
    <Drawer
      open
      onClose={onClose}
      size="lg"
      title={found.address}
      description={standingLine(where, found)}
      footer={
        <>
          <Button onClick={onClose}>Close</Button>
          {where === 'new' && (
            <>
              <Button icon={Ban} onClick={() => onIgnore([found.address])}>
                Ignore…
              </Button>
              <Button variant="primary" icon={CirclePlus} onClick={() => onAdd([found.address])}>
                Add to the inventory…
              </Button>
            </>
          )}
        </>
      }
    >
      <div className={styles.body}>
        <section className={styles.section} aria-labelledby="find-standing">
          <h3 id="find-standing" className={styles.title}>
            Standing
          </h3>
          <div className={styles.standing}>
            <StatusPill {...STANDING_PILL[where]}>{STANDING_LABEL[where]}</StatusPill>
            {found.lab_id && (
              <LabPill title="This address exists only inside a lab: simulated, not on the real network" />
            )}
            {where === 'managed' && found.device_id && (
              <Link className={styles.link} to={`/devices/${found.device_id}`}>
                Open {found.device_name ?? 'the device'}
              </Link>
            )}
          </div>
        </section>

        <section className={styles.section} aria-labelledby="find-answered">
          <h3 id="find-answered" className={styles.title}>
            {asked ? 'How it answered' : 'Why it was not probed'}
          </h3>
          <KeyValue items={answered} />
        </section>

        <section className={styles.section} aria-labelledby="find-type">
          <h3 id="find-type" className={styles.title}>
            What it is
          </h3>
          {what.kind === 'profile' ? (
            <KeyValue
              items={[
                { label: 'Device type', value: `${what.name} (${what.id})` },
                { label: 'Matched', value: methodLabel(what.method) },
                { label: 'On', value: what.evidence, mono: true },
              ]}
            />
          ) : what.kind === 'not_asked' ? (
            <p className={styles.note}>
              <strong>Not identified.</strong> Nothing was sent to it, so no device type's detect
              rules had anything to match.
              {found.device_id ? ' Its device type is the one the inventory keeps for it.' : ''}
            </p>
          ) : (
            <p className={styles.note}>
              <strong>Unknown device.</strong> No device type's detect rules matched what it said.
              Nothing is guessed from its open ports, its MAC vendor or its name; the terminal
              still works with the generic profile, and you can say what it is once it is added.
            </p>
          )}
        </section>

        <section className={styles.section} aria-labelledby="find-names">
          <h3 id="find-names" className={styles.title}>
            Names and hardware
          </h3>
          <KeyValue items={naming} />
        </section>

        <section className={styles.section} aria-labelledby="find-ports">
          <h3 id="find-ports" className={styles.title}>
            Open ports
          </h3>
          {found.open_ports.length === 0 ? (
            <p className={styles.note}>
              {asked ? 'None of the ports tried was open, or none was tried.' : 'Nothing was sent to it, so no port was tried.'}
            </p>
          ) : (
            <ul className={styles.ports}>
              {found.open_ports.map((port) => (
                <li key={port.port} className={styles.port}>
                  <span className={styles.portNumber}>
                    {port.port}
                    {port.service && <span className={styles.quiet}> {port.service}</span>}
                  </span>
                  {port.banner ? (
                    <pre className={styles.banner}>{port.banner}</pre>
                  ) : (
                    <span className={styles.quiet}>said nothing first</span>
                  )}
                </li>
              ))}
            </ul>
          )}
          {found.ssh_banner && (
            <KeyValue items={[{ label: 'SSH identification', value: found.ssh_banner, mono: true }]} />
          )}
        </section>

        <section className={styles.section} aria-labelledby="find-snmp">
          <h3 id="find-snmp" className={styles.title}>
            SNMP
          </h3>
          {snmp ? (
            <KeyValue
              items={[
                { label: 'Answered the credential', value: snmp.credential_name || snmp.credential_id },
                { label: 'On UDP port', value: snmp.port === null ? text(null, 'not recorded') : String(snmp.port) },
                { label: 'sysName', value: text(snmp.sys_name, 'not given') },
                { label: 'sysDescr', value: snmp.sys_descr ? <pre className={styles.banner}>{snmp.sys_descr}</pre> : text(null, 'not given') },
                { label: 'sysObjectID', value: text(snmp.sys_object_id, 'not given'), mono: true },
                {
                  label: 'Up for',
                  value: snmp.uptime_s === null ? text(null, 'not given') : formatDuration(snmp.uptime_s * 1000),
                },
              ]}
            />
          ) : (
            <p className={styles.note}>
              {asked
                ? 'No SNMP agent answered: either none of the credentials the scan tried was right, or the scan tried none. Without SNMP a find can say little about itself.'
                : 'Nothing was sent to it, so no SNMP agent was asked.'}
            </p>
          )}
        </section>

        {toldUs.length > 0 && (
          <section className={styles.section} aria-labelledby="find-told">
            <h3 id="find-told" className={styles.title}>
              Who told us
            </h3>
            <KeyValue items={toldUs} />
          </section>
        )}

        {/* One already in the inventory, or only in a lab, cannot be added: no proposal. */}
        {(where === 'new' || where === 'ignored') && (
          <section className={styles.section} aria-labelledby="find-proposal">
            <h3 id="find-proposal" className={styles.title}>
              What adding it would create
            </h3>
            <KeyValue
              items={[
                { label: 'Name', value: suggested.name },
                { label: 'Transport', value: suggested.transport },
                { label: 'Device type', value: text(suggested.profile, 'none: detected on first connection') },
                { label: 'Role', value: text(suggested.role, 'none: only a neighbour can say') },
                { label: 'Site', value: text(suggested.site, 'none') },
              ]}
            />
            <p className={styles.note}>
              A proposal, not a fact. The preview before anything is added shows exactly what would
              be created, with the site, role and credential you choose.
            </p>
          </section>
        )}

        <section className={styles.section} aria-labelledby="find-evidence">
          <h3 id="find-evidence" className={styles.title}>
            Evidence
          </h3>
          {found.evidence.length === 0 ? (
            <p className={styles.note}>The engine recorded no evidence for this find.</p>
          ) : (
            <dl className={styles.evidence}>
              {evidenceGroups(found.evidence).map((group) => (
                <div key={group.field} className={styles.evidenceGroup}>
                  <dt className={styles.evidenceField}>{group.label}</dt>
                  {group.lines.map((line, index) => (
                    <dd key={`${line.source}-${index}`} className={styles.evidenceLine}>
                      <span className={styles.source}>{sourceLabel(line.source)}</span>
                      <span>{line.detail}</span>
                    </dd>
                  ))}
                </div>
              ))}
            </dl>
          )}
        </section>
      </div>
    </Drawer>
  );
}
