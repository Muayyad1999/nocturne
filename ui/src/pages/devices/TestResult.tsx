/**
 * What "Test connection" came back with, in words.
 *
 * This is where a user decides whether to trust Nocturne with their network,
 * so the answer is read like a sentence and not like JSON: how far it got,
 * what answered, what Nocturne decided the device is, and anything that
 * deserves a second look (legacy SSH algorithms, an unknown host key). Two
 * failures are not the device's and are put right here: its host key waits
 * to be judged, or the vault with its password is locked.
 *
 * A device has two ways to answer, a command line and SNMP, and one says
 * nothing about the other: a login that fails must not hide that the counters
 * can be read. So each has a box of its own, and only the ones that were asked
 * are there.
 */

import { CircleCheck, CircleX, TriangleAlert } from 'lucide-react';
import { Fragment } from 'react';
import { lookAtHostKey } from '@/app/HostKeyDialog';
import { openVaultGate } from '@/app/VaultGate';
import { isBehindTheVault, refusedKeyOf } from '@/app/wayBackIn';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Skeleton } from '@/design/Skeleton';
import { formatDuration } from '@/lib/format';
import { Quoted } from '@/pages/config/Quoted';
import type { ConnectionTest, SnmpAnswer, TestStage } from '@/api/types/core';
import { NamedButton } from './NamedButton';
import styles from './TestResult.module.css';

/** The stages a test goes through, in order. */
const STAGES: { id: TestStage | 'ready'; label: string }[] = [
  { id: 'connect', label: 'Reach the device' },
  { id: 'login', label: 'Log in' },
  { id: 'ready', label: 'Read the prompt' },
];

/** A failure whose reason says more than where the connection broke off. */
interface Cause {
  /** The stage it belongs to; `null` when the device was not tried at all. */
  stage: TestStage | null;
  hint: string;
  /** What puts it right, from here. */
  way?: { label: string; go: () => void };
}

/**
 * The codes of what stops a connection in Nocturne itself: no login, a camera,
 * a lab that does not run, a device that is busy with something else. What the
 * network or the device says comes with a code of its own (`refused`, `auth`…).
 */
const OURS: readonly string[] = ['unauthorized', 'invalid', 'not_found', 'unavailable', 'internal'];

function causeOf(result: ConnectionTest): Cause | null {
  const { error } = result;
  if (!error) return null;
  const key = refusedKeyOf(error);
  if (key) {
    return {
      // It was reached: it answered with a key.
      stage: 'login',
      hint: 'The device answered, and Nocturne hung up before anything was sent to it.',
      way: { label: 'Look at the key…', go: () => lookAtHostKey(key) },
    };
  }
  if (isBehindTheVault(error)) {
    return {
      stage: null,
      hint: 'The device was not tried: what to log in with is in the vault.',
      way: { label: 'Unlock the vault…', go: openVaultGate },
    };
  }
  // Over SSH the login is part of connecting, so that is where it breaks off.
  if (error.code === 'auth') return { stage: 'login', hint: STAGE_HINT.login };
  // Stopped here, before anything was sent: the address is not what is wrong.
  if (result.failed_at === 'connect' && OURS.includes(error.code)) {
    const { field } = (error.details ?? {}) as { field?: unknown };
    return {
      stage: null,
      hint:
        field === 'credential_id'
          ? 'The device was not tried. If it only has a web page, there is nothing to log in to: choose “Monitor only” as its connection.'
          : 'The device was not tried.',
    };
  }
  return null;
}

function stageState(
  stage: TestStage | 'ready',
  result: ConnectionTest,
  failedAt: TestStage | null | undefined,
): 'done' | 'failed' | 'todo' {
  if (result.ok) return 'done';
  const failedIndex = STAGES.findIndex((entry) => entry.id === failedAt);
  const index = STAGES.findIndex((entry) => entry.id === stage);
  if (failedIndex < 0) return 'todo';
  if (index < failedIndex) return 'done';
  return index === failedIndex ? 'failed' : 'todo';
}

/** What a failure at each stage usually means, in one sentence. */
const STAGE_HINT: Record<TestStage, string> = {
  connect:
    'Nocturne never reached the device: check the address and port, that it is powered up, and that a firewall is not in the way.',
  login:
    'The device answered but the session never got to a usable prompt: check the credential, and whether the device type is right.',
};

export interface TestResultProps {
  result: ConnectionTest;
  /**
   * Whether the device is one that is logged in to. For one that is only
   * monitored SNMP is the whole test, and nothing is said about a login.
   */
  login?: boolean;
  /** How the device type is spelled for a person (`cisco_ios` → "Cisco IOS"). */
  profileName?: (id: string) => string;
  /** The device type as it is set; `''` when it is to be worked out. */
  profile?: string;
  /** Offers the type a device was recognised as over SNMP. */
  onUseProfile?: (id: string) => void;
  /** Offers what the device calls itself as its name, when that is worth it. */
  onUseName?: (name: string) => void;
  /** Offers a ping to a device that is silent over SNMP: is it there at all? */
  onPing?: () => void;
}

/** The outcome of one `devices.test` call. */
export function TestResult({ result, login = true, ...rest }: TestResultProps) {
  return (
    <div className={styles.results} role="status">
      {login && <LoginResult result={result} profileName={rest.profileName} />}
      {result.snmp && (
        <SnmpResult
          snmp={result.snmp}
          loggedInTo={login && result.ok ? (result.profile ?? null) : null}
          // One lock, one button: the login above has it when it waits too.
          offerUnlock={!(login && result.error && isBehindTheVault(result.error))}
          {...rest}
        />
      )}
      {!login && !result.snmp && <NothingTested result={result} />}
    </div>
  );
}

/** A device that is only monitored and has nothing switched on that could be asked. */
function NothingTested({ result }: { result: ConnectionTest }) {
  return (
    <div className={styles.result}>
      <div className={styles.head}>
        <h4 className={styles.headline}>There is nothing to test</h4>
      </div>
      {result.error && (
        <p className={styles.message}>
          <Quoted text={result.error.message} />
        </p>
      )}
    </div>
  );
}

function LoginResult({
  result,
  profileName,
}: {
  result: ConnectionTest;
  profileName?: (id: string) => string;
}) {
  const info = result.info;
  const cause = causeOf(result);
  // `snmp` is where a device fails that is only monitored: no stage of a login.
  const brokeOffAt = result.failed_at === 'snmp' ? null : result.failed_at;
  const failedAt = cause ? cause.stage : brokeOffAt;
  const hint = cause?.hint ?? (failedAt && STAGE_HINT[failedAt]);
  const type = result.profile ? (profileName?.(result.profile) ?? result.profile) : null;

  const facts: KeyValueItem[] = [];
  if (result.hostname) facts.push({ label: 'Calls itself', value: result.hostname, mono: true });
  if (type) {
    facts.push({
      label: 'Device type',
      value: result.profile_detected ? `${type} (detected)` : type,
    });
  }
  if (info?.peer) facts.push({ label: 'Answered at', value: info.peer, mono: true });
  if (info?.via?.length) facts.push({ label: 'Through', value: info.via.join(' → '), mono: true });
  if (info?.host_key_fingerprint) {
    facts.push({
      label: 'Host key',
      value: `${info.host_key_algorithm ?? ''} ${info.host_key_fingerprint}`.trim(),
      mono: true,
    });
  }

  const crypto: KeyValueItem[] = [
    { label: 'Key exchange', value: info?.kex ?? null, mono: true },
    { label: 'Cipher', value: info?.cipher ?? null, mono: true },
    { label: 'MAC', value: info?.mac ?? null, mono: true },
    { label: 'Identification', value: info?.server_banner?.split('\n')[0] ?? null, mono: true },
  ];
  const hasCrypto = crypto.some((item) => item.value != null);

  return (
    <div className={styles.result} data-tone={result.ok ? 'ok' : 'crit'}>
      <div className={styles.head}>
        <Icon icon={result.ok ? CircleCheck : CircleX} size={16} className={styles.verdictIcon} />
        <h4 className={styles.headline}>
          {result.ok ? 'Connected and logged in' : 'Could not connect'}
        </h4>
        {/* No time where the device was not tried. */}
        {cause?.stage !== null && (
          <span className={styles.elapsed}>{formatDuration(result.elapsed_ms)}</span>
        )}
      </div>

      <ol className={styles.stages}>
        {STAGES.map((stage, index) => (
          <Fragment key={stage.id}>
            {index > 0 && (
              <li className={styles.arrow} aria-hidden="true">
                →
              </li>
            )}
            <li className={styles.stage} data-state={stageState(stage.id, result, failedAt)}>
              {stage.label}
            </li>
          </Fragment>
        ))}
      </ol>

      {!result.ok && result.error && (
        <>
          <p className={styles.message}>
            <Quoted text={result.error.message} />
          </p>
          {hint && <p className={styles.hint}>{hint}</p>}
          {cause?.way && (
            <Button size="sm" className={styles.way} onClick={cause.way.go}>
              {cause.way.label}
            </Button>
          )}
        </>
      )}

      {result.warnings.length > 0 && (
        <ul className={styles.warnings}>
          {result.warnings.map((warning) => (
            <li key={warning} className={styles.warning}>
              <Icon icon={TriangleAlert} size={14} className={styles.warningIcon} />
              <span>
                <Quoted text={warning} />
              </span>
            </li>
          ))}
        </ul>
      )}

      {facts.length > 0 && <KeyValue className={styles.facts} items={facts} />}

      {result.detection && (
        <p className={styles.hint}>
          Recognised from the {result.detection.method === 'snmp' ? 'SNMP description' : result.detection.method === 'banner' ? 'login banner' : 'answer to a probe command'}:{' '}
          <code className="mono">{result.detection.evidence.trim().slice(0, 160)}</code>
        </p>
      )}

      {hasCrypto && (
        <details className={styles.detail}>
          <summary className={styles.summary}>What was negotiated</summary>
          <div className={styles.detailBody}>
            <KeyValue items={crypto} />
          </div>
        </details>
      )}
    </div>
  );
}

/**
 * Whether the device itself refused the login, which only version 3 does. A
 * locked vault has the same code and names no setting: nothing was asked.
 */
function refusedByDevice({ error }: SnmpAnswer): boolean {
  const { field } = (error?.details ?? {}) as { field?: unknown };
  return error?.code === 'unauthorized' && field !== undefined;
}

/** The line above an answer over SNMP, or above what stood in its place. */
function snmpHeadline(snmp: SnmpAnswer) {
  if (snmp.ok) {
    return snmp.sys_name ? (
      <>
        SNMP answers: it calls itself <span className="mono">{snmp.sys_name}</span>
      </>
    ) : (
      'SNMP answers. The device has no name of its own'
    );
  }
  switch (snmp.error?.code) {
    case 'timeout':
      return 'SNMP does not answer';
    case 'unauthorized':
      return refusedByDevice(snmp) ? 'SNMP refuses this login' : 'SNMP cannot be asked';
    case 'invalid':
      return 'SNMP cannot be asked';
    default:
      return 'SNMP did not work';
  }
}

interface SnmpResultProps extends Omit<TestResultProps, 'result' | 'login'> {
  snmp: SnmpAnswer;
  /** What the command line says it is, when there was a login. */
  loggedInTo: string | null;
  /** Whether the way to unlock the vault belongs here, when that is what it waits for. */
  offerUnlock: boolean;
}

/** What came of asking it over SNMP with the login it is monitored with. */
function SnmpResult({
  snmp,
  loggedInTo,
  offerUnlock,
  profile,
  profileName,
  onUseProfile,
  onUseName,
  onPing,
}: SnmpResultProps) {
  const silent = snmp.error?.code === 'timeout';
  const named = (id: string) => profileName?.(id) ?? id;
  const described = snmp.detection?.profile_id ?? null;
  const type = loggedInTo ? null : described;
  const tone = snmp.ok ? (snmp.warnings.length > 0 ? 'warn' : 'ok') : 'crit';

  return (
    <div className={styles.result} data-tone={tone}>
      <div className={styles.head}>
        <Icon
          icon={tone === 'ok' ? CircleCheck : tone === 'warn' ? TriangleAlert : CircleX}
          size={16}
          className={styles.verdictIcon}
        />
        <h4 className={styles.headline}>{snmpHeadline(snmp)}</h4>
        {/* No time where nothing was asked. A switch next door answers in less
            than a whole one. */}
        {(snmp.ok || snmp.elapsed_ms > 0) && (
          <span className={styles.elapsed}>
            {snmp.elapsed_ms > 0 ? formatDuration(snmp.elapsed_ms) : 'under 1\u00a0ms'}
          </span>
        )}
      </div>

      {snmp.error && (
        <p className={styles.message}>
          <Quoted text={snmp.error.message} />
        </p>
      )}
      {offerUnlock && snmp.error && isBehindTheVault(snmp.error) && (
        <Button size="sm" className={styles.way} onClick={openVaultGate}>
          Unlock the vault…
        </Button>
      )}
      {silent && (
        <p className={styles.hint}>
          Look at the SNMP page of the device itself: is SNMP switched on, and which community or
          user may read?
        </p>
      )}

      {snmp.warnings.length > 0 && (
        <ul className={styles.warnings}>
          {snmp.warnings.map((warning) => (
            <li key={warning} className={styles.warning}>
              <Icon icon={TriangleAlert} size={14} className={styles.warningIcon} />
              <span>
                <Quoted text={warning} />
              </span>
            </li>
          ))}
        </ul>
      )}

      {snmp.sys_descr && (
        <div>
          <p className={styles.hint}>Describes itself as</p>
          <p className={styles.description}>{snmp.sys_descr.trim()}</p>
        </div>
      )}

      {loggedInTo && described && described !== loggedInTo && (
        <p className={styles.hint}>
          That is the description of {named(described)}, and the login was to {named(loggedInTo)}. Two
          devices may share this address, or the device type is not the right one.
        </p>
      )}

      {type && (
        <div className={styles.offer}>
          <p className={styles.hint}>
            {profile === type
              ? `That is ${named(type)}, the device type chosen for it.`
              : `Nocturne knows this description: it is that of ${named(type)}${profile ? `, and not of ${named(profile)}, which is chosen for it` : ''}.`}
          </p>
          {profile !== type && onUseProfile && (
            <Button size="sm" onClick={() => onUseProfile(type)}>
              Use this device type
            </Button>
          )}
        </div>
      )}

      {snmp.sys_name && onUseName && (
        <div className={styles.offer}>
          <p className={styles.hint}>It is listed under its address here.</p>
          <NamedButton size="sm" onClick={() => onUseName(snmp.sys_name ?? '')}>
            Call it “{snmp.sys_name}”
          </NamedButton>
        </div>
      )}

      {silent && onPing && (
        <div className={styles.offer}>
          <Button size="sm" onClick={onPing}>
            Ping it
          </Button>
          <p className={styles.hint}>That says whether the device is there at all.</p>
        </div>
      )}
    </div>
  );
}

/** The same box while the test is still running, so the layout does not jump. */
export function TestResultPending() {
  return (
    <div className={styles.result} aria-busy="true">
      <div className={styles.head}>
        <Skeleton width={16} height={16} shape="circle" />
        <Skeleton width={180} height={14} />
      </div>
      <Skeleton width="80%" height={12} />
      <Skeleton width="55%" height={12} />
    </div>
  );
}
