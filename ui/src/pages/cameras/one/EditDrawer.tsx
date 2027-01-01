/** Writing down what is known of one camera. Nothing of it reaches the camera. */

import { useMemo, useState } from 'react';
import type { CameraShows } from '@/api/types/cameras/list';
import type { CameraOne } from '@/api/types/cameras/one';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm } from '@/design/Dialog';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { TagInput } from '@/design/TagInput';
import { Textarea } from '@/design/Textarea';
import { useSaving } from '../frame/data';
import { KIND, STATE } from '../words/list';
import { EDIT, FACT, SHOWS } from '../words/one';
import { draftOf, editOf, fieldOf, type Draft, type Wrong } from './edit';
import styles from './One.module.css';

const options = (words: Record<string, string>) =>
  Object.entries(words).map(([value, label]) => ({ value, label }));

/** Fields of one line of text. */
type Line = {
  [Key in keyof Draft]: Draft[Key] extends string ? Key : never;
}[keyof Draft];

export function EditDrawer({ one, onClose }: { one: CameraOne; onClose: () => void }) {
  // As it was when it was opened: what somebody else writes meanwhile is found
  // by the engine, by the `rev` of that moment.
  const [start] = useState(one);
  const before = useMemo(() => draftOf(start), [start]);
  const [draft, setDraft] = useState(before);
  const [wrong, setWrong] = useState<Wrong>({});
  const [failed, setFailed] = useState<string>();
  const { save, saving } = useSaving();
  const { edit } = editOf(start, before, draft);
  const dirty = Object.keys(edit.set).length > 0;

  const set = <Key extends keyof Draft>(key: Key, value: Draft[Key]) => {
    setDraft((now) => ({ ...now, [key]: value }));
    setWrong((now) => ({ ...now, [key]: undefined }));
  };

  const close = async () => {
    if (saving) return;
    if (dirty && !(await confirm({ title: EDIT.leave, description: EDIT.leaveWhy, confirmLabel: EDIT.leaveRun }))) return;
    onClose();
  };

  const run = async () => {
    const made = editOf(start, before, draft);
    setWrong(made.wrong);
    setFailed(undefined);
    if (Object.keys(made.wrong).length > 0) return;
    const saved = await save([made.edit], {
      title: EDIT.step(start.row.name),
      names: new Map([[start.row.device_id, start.row.name]]),
      onRefused: (error) => {
        const { field } = (error.details ?? {}) as { field?: string };
        const at = field && fieldOf(field);
        if (at) setWrong({ [at]: error.message });
        else setFailed(error.message);
      },
    });
    if (saved) onClose();
  };

  const line = (key: Line, label: string, rest: { hint?: string; mono?: boolean; numeric?: boolean } = {}) => (
    <Field label={label} hint={rest.hint} error={wrong[key]}>
      <Input
        mono={rest.mono}
        data-autofocus={key === 'name' || undefined}
        inputMode={rest.numeric ? 'decimal' : undefined}
        value={draft[key] as string}
        onChange={(event) => set(key, event.target.value as Draft[Line])}
      />
    </Field>
  );

  return (
    <Drawer
      open
      size="lg"
      onClose={() => void close()}
      title={EDIT.title(start.row.name)}
      description={EDIT.help}
      footer={
        <>
          <Button onClick={() => void close()} disabled={saving}>
            {EDIT.cancel}
          </Button>
          <Button variant="primary" loading={saving} disabled={!dirty} onClick={() => void run()}>
            {EDIT.run}
          </Button>
        </>
      }
    >
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (dirty) void run();
        }}
      >
        {failed && (
          <p role="alert" className={styles.failed}>
            {failed}
          </p>
        )}
        <fieldset className={styles.group}>
          <legend>{EDIT.groups.name}</legend>
          <div className={styles.pair}>
            {line('number', EDIT.number, { hint: EDIT.numberHint })}
            {line('name', EDIT.name)}
          </div>
          {line('looks_at', EDIT.looksAt, { hint: EDIT.looksAtHint })}
          <Field label={EDIT.also} hint={EDIT.alsoHint} error={wrong.also}>
            <TagInput value={draft.also} onChange={(value) => set('also', value)} />
          </Field>
          <div className={styles.pair}>
            <Field label={EDIT.kind} error={wrong.kind}>
              <Select
                value={draft.kind}
                options={options(KIND)}
                onChange={(event) => set('kind', event.target.value as Draft['kind'])}
              />
            </Field>
            <Field label={EDIT.state} hint={EDIT.stateHint} error={wrong.state}>
              <Select
                value={draft.state}
                options={options(STATE)}
                onChange={(event) => set('state', event.target.value as Draft['state'])}
              />
            </Field>
          </div>
          {line('address', EDIT.address, { hint: EDIT.addressHint, mono: true })}
        </fieldset>

        <fieldset className={styles.group}>
          <legend>{EDIT.label}</legend>
          <p className={styles.quiet}>{EDIT.labelHint}</p>
          <div className={styles.pair}>
            {line('mac', FACT.mac, { mono: true })}
            {line('serial', FACT.serial, { mono: true })}
            {line('maker', FACT.maker)}
            {line('model', FACT.model)}
          </div>
        </fieldset>

        <fieldset className={styles.group}>
          <legend>{EDIT.groups.more}</legend>
          {line('why', EDIT.why)}
          <div className={styles.pair}>
            {line('keep_days', EDIT.keepDays, { numeric: true })}
            {line('height', EDIT.height, { numeric: true })}
            {line('lens', EDIT.lens, { numeric: true })}
          </div>
          {line('mount', EDIT.mountNote, { hint: EDIT.mountHint })}
          <div className={styles.checks} role="group" aria-label={EDIT.shows}>
            <span>{EDIT.shows}</span>
            {(Object.entries(SHOWS) as [CameraShows, string][]).map(([value, label]) => (
              <Checkbox
                key={value}
                checked={draft.shows.includes(value)}
                onChange={(event) =>
                  set(
                    'shows',
                    event.target.checked ? [...draft.shows, value] : draft.shows.filter((one) => one !== value),
                  )
                }
              >
                {label}
              </Checkbox>
            ))}
          </div>
          <Field label={EDIT.tags} error={wrong.tags}>
            <TagInput value={draft.tags} onChange={(value) => set('tags', value)} />
          </Field>
          <Field label={EDIT.notes} error={wrong.notes}>
            <Textarea rows={4} value={draft.notes} onChange={(event) => set('notes', event.target.value)} />
          </Field>
        </fieldset>
        <button type="submit" hidden />
      </form>
    </Drawer>
  );
}
