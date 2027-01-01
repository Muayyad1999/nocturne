/**
 * Letting old versions go.
 *
 * Deleting cannot be undone, so what would go is named before anything
 * happens, by the engine and not by arithmetic here: the same call that
 * deletes is asked first what it would take. What stays is said with it, and
 * why — a pinned version, and the newest one, which the next backup is
 * compared with.
 */

import { useState } from 'react';
import type { ConfigDeleteParams, ConfigKind, ConfigVersion } from '@/api/types/config';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Dialog } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { RadioGroup } from '@/design/RadioGroup';
import { Skeleton } from '@/design/Skeleton';
import { toast } from '@/design/Toast';
import { formatCount, plural } from '@/lib/format';
import { formatDate } from '@/lib/time';
import { useDeleteVersions, useDeletionPlan } from './data';
import { dayStart, goneSpan, goneWords } from './wording';
import styles from './History.module.css';
import { KIND_LABEL } from './vocab';

/** Offered first: whoever tidies up seldom means last month. */
const DEFAULT_DAYS = 90;
const DAY = 86_400_000;

export interface DeleteVersionsProps {
  deviceId: string;
  deviceName: string;
  kind: ConfigKind;
  /** Only this one version; otherwise the reader says which. */
  only?: ConfigVersion;
  /** The device has one configuration and so one history. */
  alone?: boolean;
  onClose: () => void;
  /** Called with the ids that went. */
  onDeleted: (ids: number[]) => void;
}

type Which = 'before' | 'all';

export function DeleteVersions({
  deviceId,
  deviceName,
  kind,
  only,
  alone = false,
  onClose,
  onDeleted,
}: DeleteVersionsProps) {
  const [which, setWhich] = useState<Which>('before');
  const [day, setDay] = useState(() => formatDate(Date.now() - DEFAULT_DAYS * DAY));
  const [both, setBoth] = useState(false);
  const remove = useDeleteVersions();

  const start = dayStart(day);
  const history = both ? { device_id: deviceId } : { device_id: deviceId, kind };
  const params: ConfigDeleteParams | null = only
    ? { version_ids: [only.id] }
    : which === 'all'
      ? history
      : start === null
        ? null
        : { ...history, replaced_before: start };
  const plan = useDeletionPlan(params);
  const goes = plan.data?.deleted ?? 0;

  const onDelete = () => {
    if (!params || !plan.data) return;
    // Exactly the versions that were named: one that came or was pinned since
    // the dialog opened is not taken along.
    const named = plan.data.versions.map((version) => version.id);
    const whole = which === 'all' && !only;
    remove.mutate(whole ? params : { version_ids: named }, {
      onSuccess: (result) => {
        toast.success(`${plural(result.deleted, 'version')} deleted`, {
          description:
            result.kept_pinned.length > 0
              ? `${plural(result.kept_pinned.length, 'pinned version')} of ${deviceName} stayed.`
              : undefined,
        });
        onDeleted(result.versions.map((version) => version.id));
      },
      // One of them may have gone in the meantime: name anew what there is to delete.
      onError: () => void plan.refetch(),
    });
  };

  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!remove.isPending}
      title={only ? `Delete version ${only.number}?` : `Delete old versions of ${deviceName}`}
      description="Only what Nocturne has stored is deleted; nothing on the device changes. It cannot be undone."
      footer={
        <>
          <Button onClick={onClose} disabled={remove.isPending}>
            Cancel
          </Button>
          <Button
            variant="danger"
            loading={remove.isPending}
            disabled={goes === 0 || plan.isFetching}
            onClick={onDelete}
          >
            {goes === 0 ? 'Delete' : `Delete ${plural(goes, 'version')}`}
          </Button>
        </>
      }
    >
      <div className={styles.deletion}>
        {!only && (
          <>
            <RadioGroup
              aria-label="Which versions"
              value={which}
              onChange={(value) => setWhich(value as Which)}
              options={[
                {
                  value: 'before',
                  label: 'What was out of date before a day',
                  description: 'What was in force on that day, and all that came later, stays.',
                },
                {
                  value: 'all',
                  label: 'Every version, the newest included',
                  description:
                    'For a device whose past is of no interest. The next backup starts its history over. Where a pinned version stays, the newest stays with it.',
                },
              ]}
            />
            {which === 'before' && (
              <Field
                label="Day"
                error={start === null ? 'Not a day: write it as year, month and day.' : undefined}
              >
                <Input type="date" size="sm" value={day} onChange={(event) => setDay(event.target.value)} />
              </Field>
            )}
            {!alone && (
              <Checkbox checked={both} onChange={(event) => setBoth(event.target.checked)}>
                {kind === 'running' ? 'The startup configuration’s too' : 'The running configuration’s too'}
              </Checkbox>
            )}
          </>
        )}
        {params === null ? null : plan.isError ? (
          <ErrorState
            title="What would go could not be worked out"
            error={plan.error}
            onRetry={() => void plan.refetch()}
            size="compact"
          />
        ) : !plan.data ? (
          <Skeleton shape="block" height={56} />
        ) : (
          <div className={styles.plan} role="status" data-testid="deletion-plan">
            {goes === 0 ? (
              <p>Nothing would be deleted.</p>
            ) : (
              <p>
                <strong>{plural(goes, 'version')}</strong> {goes === 1 ? 'goes' : 'go'}:{' '}
                {goneWords(plan.data.versions)}, {goneSpan(plan.data.versions)}.
              </p>
            )}
            <Stays
              pinned={plan.data.kept_pinned.length}
              newest={plan.data.kept_newest.length}
              kind={only || !both ? kind : null}
            />
          </div>
        )}
      </div>
    </Dialog>
  );
}

/** What was meant and stays all the same. `kind` is null where both histories were meant. */
function Stays({ pinned, newest, kind }: { pinned: number; newest: number; kind: ConfigKind | null }) {
  if (pinned === 0 && newest === 0) return null;
  const parts = [
    pinned > 0 && `${formatCount(pinned)} pinned`,
    newest > 1
      ? 'the newest running and startup configuration'
      : newest === 1 && (kind ? `the newest ${KIND_LABEL[kind].toLowerCase()}` : 'the newest of one of the two'),
  ].filter(Boolean);
  return <p>Stays: {parts.join(' and ')}.</p>;
}
