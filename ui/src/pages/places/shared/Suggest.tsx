/**
 * A text field that knows what could be meant, and takes anything all the
 * same: what is right is decided where it is saved. Suggestions are taken
 * with the arrows and Enter, with Tab, or with the pointer.
 */

import { useEffect, useId, useImperativeHandle, useRef, useState, type KeyboardEvent, type Ref } from 'react';
import { useFieldControl, useFieldInvalid } from '@/design/Field';
import { useLayer } from '@/design/overlay/layers';
import { Portal } from '@/design/overlay/Portal';
import { useFloating } from '@/design/overlay/useFloating';
import { cx } from '@/lib/cx';
import styles from './Suggest.module.css';

export interface Suggestion {
  /** What the field says when it is taken. */
  text: string;
  /** What one recognises it by. */
  hint?: string;
  /** Something is there already, or it is not there any more. */
  note?: string;
  /** Goes on: taking it leaves the list open for the next part. */
  more?: boolean;
}

export interface SuggestHandle {
  focus: () => void;
}

export interface SuggestProps {
  value: string;
  onChange: (text: string) => void;
  suggestions: readonly Suggestion[];
  /** Enter with nothing chosen in the list. */
  onEnter?: () => void;
  placeholder?: string;
  mono?: boolean;
  invalid?: boolean;
  disabled?: boolean;
  id?: string;
  'aria-label'?: string;
  'aria-describedby'?: string;
  className?: string;
  ref?: Ref<SuggestHandle>;
}

export function Suggest({
  value,
  onChange,
  suggestions,
  onEnter,
  placeholder,
  mono = false,
  invalid,
  disabled = false,
  className,
  ref,
  ...rest
}: SuggestProps) {
  const [wanted, setWanted] = useState(false);
  const [active, setActive] = useState(-1);
  const boxRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  const control = useFieldControl(rest);
  const fieldInvalid = useFieldInvalid();
  const isInvalid = invalid ?? fieldInvalid;

  const open = wanted && suggestions.length > 0;
  const current = active >= 0 ? suggestions[Math.min(active, suggestions.length - 1)] : undefined;
  const close = () => {
    setWanted(false);
    setActive(-1);
  };
  const { style } = useFloating(open, boxRef, listRef, { matchWidth: true, offset: 4 });
  useLayer(open, listRef, { onEscape: close, onPressOutside: close, trigger: boxRef });
  useImperativeHandle(ref, () => ({ focus: () => inputRef.current?.focus() }));
  useEffect(() => {
    if (open) listRef.current?.querySelector('[data-active]')?.scrollIntoView({ block: 'nearest' });
  }, [open, current]);

  const take = (suggestion: Suggestion) => {
    onChange(suggestion.text);
    setActive(-1);
    setWanted(suggestion.more === true);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || event.ctrlKey || event.metaKey || event.altKey) return;
    const arrow = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (arrow !== 0) {
      if (!open) {
        setWanted(true);
        setActive(0);
      } else {
        const from = current ? suggestions.indexOf(current) : arrow === 1 ? -1 : 0;
        setActive((from + arrow + suggestions.length) % suggestions.length);
      }
    } else if (event.key === 'Tab' && !event.shiftKey && open && current) take(current);
    else if (event.key === 'Enter' && !event.repeat) {
      if (open && current) take(current);
      else if (onEnter) {
        close();
        onEnter();
      } else return;
    } else return;
    event.preventDefault();
  };

  return (
    <>
      <div
        ref={boxRef}
        className={cx(styles.box, className)}
        data-control=""
        data-invalid={isInvalid || undefined}
        data-disabled={disabled || undefined}
        data-mono={mono || undefined}
      >
        <input
          {...control}
          ref={inputRef}
          data-control-native=""
          className={styles.input}
          role="combobox"
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          aria-activedescendant={open && current ? `${listId}-${suggestions.indexOf(current)}` : undefined}
          aria-autocomplete="list"
          aria-invalid={isInvalid || undefined}
          autoComplete="off"
          spellCheck={false}
          dir="auto"
          disabled={disabled}
          placeholder={placeholder}
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
            setActive(-1);
            setWanted(true);
          }}
          onPointerDown={() => setWanted(true)}
          onKeyDown={onKeyDown}
          onBlur={close}
        />
      </div>
      {open && (
        <Portal>
          <div
            ref={listRef}
            id={listId}
            role="listbox"
            aria-label={rest['aria-label'] ?? 'Suggestions'}
            className={styles.list}
            style={style}
            onPointerDown={(event) => event.preventDefault()}
          >
            {suggestions.map((suggestion, at) => (
              <div
                key={suggestion.text}
                id={`${listId}-${at}`}
                role="option"
                aria-selected={suggestion === current}
                data-active={suggestion === current || undefined}
                className={styles.option}
                onPointerMove={() => {
                  if (at !== active) setActive(at);
                }}
                onClick={() => {
                  take(suggestion);
                  inputRef.current?.focus();
                }}
              >
                <bdi className={cx(styles.text, mono && 'mono')}>{suggestion.text}</bdi>
                {suggestion.hint && <bdi className={styles.hint}>{suggestion.hint}</bdi>}
                {suggestion.note && <span className={styles.note}>{suggestion.note}</span>}
              </div>
            ))}
          </div>
        </Portal>
      )}
    </>
  );
}
