/** How things are, in one of four words, each with a sign of its own shape. */

import { CircleQuestionMark, Hand } from 'lucide-react';
import type { Tone } from '@/api/types/places/door';
import type { State, StateWord } from '@/api/types/places/tree';
import { Icon } from '@/design/Icon';
import { StatusDot } from '@/design/StatusDot';
import { Tooltip } from '@/design/Tooltip';
import { lately, momentOf } from './days';
import styles from './state.module.css';

export const STATE_ORDER: readonly StateWord[] = ['silent', 'unknown', 'answers', 'not_asked'];

export const STATE_WORDS: Record<StateWord, { one: string; many: string; tone: Tone }> = {
  answers: { one: 'answers', many: 'answer', tone: 'ok' },
  silent: { one: 'silent', many: 'silent', tone: 'bad' },
  unknown: { one: 'not known', many: 'not known', tone: 'unknown' },
  not_asked: { one: 'not asked', many: 'not asked', tone: 'quiet' },
};

const TONE_WORDS: Record<Tone, string> = {
  ok: 'All answer',
  warn: 'Something wants a look',
  bad: 'Something is silent',
  quiet: 'Nothing here is asked',
  unknown: 'The state of something is not known',
};

/** The sign alone; `label` where no word stands beside it. */
export function ToneSign({ tone, label, size = 10 }: { tone: Tone; label?: string; size?: number }) {
  if (tone === 'unknown') {
    return (
      <span className={styles.unknown}>
        <Icon icon={CircleQuestionMark} size={size + 2} {...(label ? { label } : {})} />
      </span>
    );
  }
  const dot = tone === 'bad' ? 'crit' : tone === 'quiet' ? 'idle' : tone;
  return <StatusDot tone={dot} size={size} {...(label ? { label } : {})} />;
}

export const toneWords = (tone: Tone) => TONE_WORDS[tone];

/** "silent since 14:02", with the reason and the exact time behind it. */
export function StateText({ state }: { state: State }) {
  const { one, tone } = STATE_WORDS[state.word];
  // Since when something answers is no news; since when it is silent is.
  const since = state.since !== undefined && state.word === 'silent' ? ` since ${lately(state.since)}` : '';
  const why = [state.why, state.since === undefined ? undefined : momentOf(state.since)].filter((text) => text).join(', ');
  const text = (
    <span className={styles.state} data-tone={tone}>
      <ToneSign tone={tone} />
      {one}
      {since}
    </span>
  );
  return why ? <Tooltip content={why}>{text}</Tooltip> : text;
}

/** Behind a name in a list: somebody wrote "do not touch" on it. Why stands on its own page. */
export function KeepOffMark() {
  return (
    <span className={styles.off} title="Do not touch">
      <Icon icon={Hand} size={14} label="Do not touch" />
    </span>
  );
}

/** One line of the same for a copy or a file. */
export function stateLine(state: State): string {
  const since = state.since === undefined ? '' : ` since ${momentOf(state.since)}`;
  return `${STATE_WORDS[state.word].one}${state.word === 'silent' ? since : ''}`;
}
