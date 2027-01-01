/**
 * The passwords, keys and communities in what devices answered.
 *
 * `show running-config` is a command like any other, so a run can hold whole
 * configurations. They are treated the way a stored configuration is
 * (`pages/config`): hidden unless asked for, the same question once per
 * session, the same entry in the audit trail, the same markers in the text.
 */

import { RedactedLine, RedactedNote } from '@/pages/config/Redacted';
import { hasRedaction } from '@/pages/config/redaction';
import { askToReveal } from '@/pages/config/reveal';
import { confirm } from '@/design/Dialog';
import { formatCount } from '@/lib/format';

/** For a `CodeBlock`: the text, its placeholders drawn as markers. */
export function marked(text: string) {
  return <RedactedLine line={text} />;
}

/** The question before a run is shown with its secrets. */
export function askToShowAnswers(): Promise<boolean> {
  return askToReveal({
    title: 'Show the secrets in what the devices answered?',
    record: 'the devices and the run it was',
  });
}

/** The question before a file is made with them. Asked every time: a file goes further than a screen. */
export function askToExportSecrets(): Promise<boolean> {
  return confirm({
    title: 'Put the secrets into this export?',
    description:
      'The passwords, keys and community strings will stand in the text as the devices printed them, for whoever gets to read the file. Nocturne records it in the audit trail. This is asked for every export.',
    confirmLabel: 'Export with secrets',
    tone: 'danger',
  });
}

/** What is said of a run, or of an export of one. */
export function secretsSentence(redacted: boolean, hidden: number): string {
  const values = hidden === 1 ? '1 password, key or community' : `${formatCount(hidden)} passwords, keys or communities`;
  return redacted
    ? `${values} in what the devices answered, each shown as a marker. The same marker is the same value. A value Nocturne does not recognise stays visible.`
    : `${values} in place, as the devices printed ${hidden === 1 ? 'it' : 'them'}. This was recorded in the audit trail.`;
}

/** Nothing at all where there is nothing to hide: most commands print no secret. */
export function SecretsNote({
  redacted,
  hidden,
  onToggle,
  busy,
}: {
  redacted: boolean;
  hidden: number;
  /** Left out while there is nothing final to show. */
  onToggle?: () => void;
  busy?: boolean;
}) {
  if (hidden === 0) return null;
  return (
    <RedactedNote
      redacted={redacted}
      text=""
      sentence={secretsSentence(redacted, hidden)}
      onToggle={onToggle}
      busy={busy}
    />
  );
}

/** A command out of a hidden answer is not one that can be sent. */
export function canBeSent(commands: readonly string[]): boolean {
  return !commands.some((command) => hasRedaction(command) || command.includes('<hidden>'));
}
