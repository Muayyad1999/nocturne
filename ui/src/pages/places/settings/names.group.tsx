/** Names and labels: the fields of one's own, and the letter keys. */

import { PencilLine, Plus, Trash } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { useHasMethod } from '@/api/hooks';
import { Button, IconButton } from '@/design/Button';
import { confirm, Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { Switch } from '@/design/Switch';
import { Textarea } from '@/design/Textarea';
import { Group, Setting } from '@/pages/settings/parts';
import { linesOf } from '../shared/changes';
import { useMine } from '../shared/usePlaces';
import type { OwnField, OwnFieldKind } from '../shared/useSettings';
import { Name } from '../shared/Way';
import { fieldProblem, keyFor } from './fields';
import styles from './settings.module.css';
import type { GroupProps, SettingsGroup } from './PlacesSettings';

const KINDS: Record<OwnFieldKind, string> = {
  text: 'Text',
  number: 'Number',
  date: 'Day',
  choice: 'One of several',
  address: 'Address in the network',
  person: 'Person',
};

const LETTERS = 'Letters as keys';

function Names({ value, section, errorFor }: GroupProps) {
  const [editing, setEditing] = useState<OwnField | 'new' | null>(null);
  const hasMine = useHasMethod('places.mine') === true;
  const { fields } = value;

  const remove = async (field: OwnField) => {
    const yes = await confirm({
      title: `Remove the field “${field.name}”?`,
      description: `It goes from every form and page. What was written in it stays in the records, and is there again if you add a field “${field.key}”.`,
      confirmLabel: 'Remove',
      tone: 'danger',
    });
    if (yes) section.set({ fields: fields.filter((one) => one.key !== field.key) });
  };

  return (
    <Group
      title="Names and fields"
      description="What you note about places and things and Nocturne has no field for: a cost centre, a number of another system."
      actions={
        <Button size="sm" icon={Plus} onClick={() => setEditing('new')}>
          Add a field
        </Button>
      }
    >
      {errorFor('fields') && <p role="alert">{errorFor('fields')}</p>}
      {fields.length === 0 ? (
        <p className={styles.none}>No fields of your own yet.</p>
      ) : (
        <ul className={styles.fields} aria-label="Fields of your own">
          {fields.map((field) => (
            <li key={field.key}>
              <span className={styles.name}>
                <Name>{field.name}</Name>
              </span>
              <span className={styles.none}>
                {KINDS[field.kind]}
                {field.choices?.length ? `: ${field.choices.join(', ')}` : ''}
              </span>
              <IconButton size="sm" icon={PencilLine} aria-label={`Change ${field.name}`} onClick={() => setEditing(field)} />
              <IconButton size="sm" icon={Trash} aria-label={`Remove ${field.name}`} onClick={() => void remove(field)} />
            </li>
          ))}
        </ul>
      )}
      {hasMine && <LetterKeys />}
      {editing && (
        <FieldDialog
          was={editing === 'new' ? undefined : editing}
          fields={fields}
          onClose={() => setEditing(null)}
          onSave={(field) => {
            section.set({
              fields: editing === 'new' ? [...fields, field] : fields.map((one) => (one.key === field.key ? field : one)),
            });
            setEditing(null);
          }}
        />
      )}
    </Group>
  );
}

/** Kept with the person, not with the settings: another one may want them. */
function LetterKeys() {
  const { mine, set } = useMine();
  return (
    <Setting
      narrow
      label={LETTERS}
      help="On the pages of Places P puts, N makes, E edits; ? shows them all. Switch them off if you speak to the computer instead of typing. Only for you."
    >
      <Switch
        aria-label={LETTERS}
        disabled={!mine}
        checked={mine?.shows.letters !== false}
        onChange={(event) => void set({ shows: { letters: event.target.checked } })}
      />
    </Setting>
  );
}

interface FieldDialogProps {
  was: OwnField | undefined;
  fields: readonly OwnField[];
  onClose: () => void;
  onSave: (field: OwnField) => void;
}

function FieldDialog({ was, fields, onClose, onSave }: FieldDialogProps) {
  const [name, setName] = useState(was?.name ?? '');
  const [kind, setKind] = useState<OwnFieldKind>(was?.kind ?? 'text');
  const [choices, setChoices] = useState((was?.choices ?? []).join('\n'));
  const [tried, setTried] = useState(false);
  const field: OwnField = {
    key: was?.key ?? keyFor(name, fields),
    name: name.trim(),
    kind,
    ...(kind === 'choice' ? { choices: [...new Set(linesOf(choices))] } : {}),
  };
  const problem = fieldProblem(field, fields.filter((one) => one !== was));
  const isOfChoices = problem !== null && kind === 'choice' && linesOf(choices).length === 0 && name.trim() !== '';

  const save = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (!problem) onSave(field);
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      title={was ? `Change “${was.name}”` : 'A field of your own'}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="own-field">
            Save
          </Button>
        </>
      }
    >
      <form id="own-field" className={styles.form} noValidate onSubmit={save}>
        <Field label="Name" error={tried && problem && !isOfChoices ? problem : undefined}>
          <Input dir="auto" value={name} onChange={(event) => setName(event.target.value)} />
        </Field>
        <Field label="What goes in">
          <Select
            value={kind}
            options={(Object.entries(KINDS) as [OwnFieldKind, string][]).map(([each, label]) => ({ value: each, label }))}
            onChange={(event) => setKind(event.target.value as OwnFieldKind)}
          />
        </Field>
        {kind === 'choice' && (
          <Field label="What there is to choose" hint="One a line." error={tried && isOfChoices ? problem : undefined}>
            <Textarea dir="auto" rows={4} value={choices} onChange={(event) => setChoices(event.target.value)} />
          </Field>
        )}
      </form>
    </Dialog>
  );
}

export const group: SettingsGroup = { order: 10, Body: Names };
