/**
 * What a person says about a link: its name, what it must carry, and where it
 * must not go. All of it narrows what is recommended, and none of it is a
 * permission.
 */

import { useState } from 'react';
import { useHasMethod, useRpcMutation } from '@/api/hooks';
import type { LinkSaveParams, RadioLink } from '@/api/types/radio';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Switch } from '@/design/Switch';
import { TagInput } from '@/design/TagInput';
import shared from '../Monitoring.module.css';
import type { Names } from './can';
import { parseRate, parseSpectrum, policyForm, policyOf } from './linkForm';

function problemOf(text: string): string | undefined {
  const parsed = parseRate(text);
  return 'error' in parsed ? parsed.error : undefined;
}

export function LinkSettings({ link, names, onClose }: { link: RadioLink; names: Names; onClose: () => void }) {
  const canEvaluate = useHasMethod('radio.evaluate') !== false;
  const [name, setName] = useState(link.name);
  const [group, setGroup] = useState(link.sync_group ?? '');
  const [form, setForm] = useState(() => policyForm(link.policy));
  const save = useRpcMutation<RadioLink, LinkSaveParams>('radio.link.save', {
    invalidates: ['radio.'],
    errorToast: false,
  });
  const policy = policyOf(form);
  const set = (patch: Partial<typeof form>) => setForm({ ...form, ...patch });

  return (
    <Drawer
      open
      onClose={onClose}
      title="Link settings"
      description="These narrow what Nocturne recommends for this link. None of them lets it do anything."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={save.isPending}
            disabled={policy === null}
            onClick={() =>
              policy &&
              save.mutate(
                {
                  id: link.id,
                  // A name nobody gave is made of its two ends and follows them; sent back, it would stop doing so.
                  ...(name.trim() === link.name ? {} : { name: name.trim() }),
                  sync_group: group.trim() || null,
                  policy,
                },
                { onSuccess: onClose },
              )
            }
          >
            Save
          </Button>
        </>
      }
    >
      <div className={shared.form}>
        <Field label="Name" hint="Left empty, the link is called by the names of its two ends.">
          <Input value={name} onChange={(event) => setName(event.target.value)} maxLength={120} />
        </Field>
        <div className={shared.row}>
          <Field label={`${names[0]} to ${names[1]}`} hint="What was committed." error={problemOf(form.down)}>
            <Input
              inputMode="decimal"
              trailing="Mb/s"
              value={form.down}
              onChange={(event) => set({ down: event.target.value })}
            />
          </Field>
          <Field label={`${names[1]} to ${names[0]}`} hint="What was committed." error={problemOf(form.up)}>
            <Input
              inputMode="decimal"
              trailing="Mb/s"
              value={form.up}
              onChange={(event) => set({ up: event.target.value })}
            />
          </Field>
        </div>
        {!canEvaluate && (
          <p className={shared.hint}>
            This copy of Nocturne works out no recommendation. What is set below is kept for a version that does.
          </p>
        )}
        <p className={shared.hint}>
          Left empty, what the link must carry is taken from its own traffic.
        </p>
        <Field
          label="Never recommend"
          hint="Frequencies or ranges in MHz, both ends included. A channel that touches one of them is left out."
        >
          <TagInput
            mono
            value={form.exclude}
            onChange={(exclude) => set({ exclude })}
            placeholder="5600-5650"
            validate={(tag) => (parseSpectrum(tag) ? null : `${tag} is not a frequency or a range such as 5600-5650.`)}
          />
        </Field>
        <Field
          label="Synchronised group"
          hint="Give radios on one mast the same group only if they transmit in the same synchronised phase: they are then not counted as each other’s interference."
        >
          <Input value={group} onChange={(event) => setGroup(event.target.value)} maxLength={60} />
        </Field>
        <Switch checked={form.evaluate} onChange={(event) => set({ evaluate: event.target.checked })}>
          Evaluate this link
        </Switch>
        {save.error && (
          <p className={shared.error} role="alert">
            Not saved: {save.error.message}
          </p>
        )}
      </div>
    </Drawer>
  );
}
