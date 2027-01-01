/**
 * *Set buildings*: every switch with its building, one line each.
 *
 * It is made for the first evening: forty switches in a minute. The cursor
 * stands in the first row that has none; a few letters and Enter give it a
 * building and go down; the next row is offered the same one, so eight
 * switches of one building are eight times Enter. With the mouse: select the
 * first, the last with Shift, press the building. A switch nobody can read is
 * written down in the line below, name, ports, building, what it hangs on.
 *
 * Nothing is written before *Save*, and all of it is one step then: one Undo
 * takes it back, and what was chosen is on the sheet again.
 */

import { ListChecks, Plus, Router as RouterIcon } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import type { Candidate, Op } from '@/api/types/places/door';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm } from '@/design/Dialog';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { SearchInput } from '@/design/SearchInput';
import { Skeleton } from '@/design/Skeleton';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { formatCount, plural } from '@/lib/format';
import { matchesShortcut } from '@/lib/keyboard';
import { useSteps } from '../door/steps';
import { useDoor } from '../door/useDoor';
import type { Outcome } from '../door/write';
import { useVerbs } from '../keys/verbs';
import { type Choice, choiceText, plannedOf } from '../pick/choice';
import { certain, choiceOfPlace } from '../pick/match';
import { PlacePicker, type PlacePickerHandle } from '../pick/PlacePicker';
import { fold } from '../shared/fold';
import { GET_DEVICES } from '../shared/doors';
import { buildingOf, type Placed, type Places, wayTo, withPlanned } from '../shared/places';
import { apart } from '../shared/text';
import { useHeld } from '../shared/useHeld';
import { useMine, usePlaces } from '../shared/usePlaces';
import { useSteady } from '../shared/useSteady';
import { Name } from '../shared/Way';
import { type BoxDraft, BoxLine, type BoxLineHandle, NO_BOX } from './BoxLine';
import { takeOffDraft } from './draft';
import { holdersOf } from './hangsOn';
import { SaveBar } from './SaveBar';
import {
  addBox,
  afterSaving,
  choose,
  countOf,
  dropBox,
  EMPTY_SHEET,
  fromSites,
  isBoxKey,
  isOvertaken,
  meanBox,
  namesakes,
  opsOf,
  placeOf,
  rowProblems,
  savedWords,
  settleSheet,
  type RowKey,
  type Sheet,
  sitesToUse,
  stoppedRows,
  type Thing,
  wayOutOfBox,
  without,
  writtenRows,
} from './sheet';
import styles from './SetBuildings.module.css';
import { SheetList } from './SheetList';
import { SheetRow } from './SheetRow';
import { usePreview } from './usePreview';
import { useSheet } from './useSheet';
import { isNetwork, useThings } from './useThings';

/** Buildings that stand ready for the mouse. */
const CHIPS = 8;

function matches(thing: Thing, place: string, words: readonly string[]): boolean {
  if (words.length === 0) return true;
  const text = fold([thing.name, thing.hint, thing.site, place].join(' ')).key;
  return words.every((word) => text.includes(word));
}

export function SetBuildings() {
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const isAll = params.get('show') === 'all';
  const isOnlyFree = params.get('only') !== 'no';
  const q = params.get('q') ?? '';
  const say = (name: string, value: string | null) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (value === null || value === '') next.delete(name);
        else next.set(name, value);
        return next;
      },
      { replace: true },
    );

  const { places: written, query } = usePlaces();
  const { things, loading, error, refetch } = useThings(written);
  const { mine } = useMine();
  const door = useDoor();
  const { sheet: kept, change, undo, redo, reset, leftAt, canUndo, canRedo } = useSheet();

  usePageHeader({ title: 'Set buildings', breadcrumbs: [{ label: 'Places', to: '/places' }] });

  // ------------------------------------------------------------------- rows

  const byRef = useMemo(() => new Map(things.map((thing) => [thing.ref, thing])), [things]);
  // A thing that was taken out of the inventory while it waited here has no
  // row to be seen in, and its one stopped line would be a riddle: it is left
  // out. It stays in what is kept, should the thing come back.
  const isRead = !loading && !error;
  const gone = useMemo(
    () => new Set(isRead ? [...kept.chosen.keys()].filter((key) => !isBoxKey(key) && !byRef.has(key)) : []),
    [isRead, kept, byRef],
  );
  // What is kept stays as it was chosen: a building that was made with another
  // row and is taken back by Undo has to be made again with this one.
  const sheet = useMemo(() => settleSheet(gone.size > 0 ? without(kept, gone) : kept, written), [kept, gone, written]);

  const places = useMemo(() => withPlanned(written, plannedOf(sheet.chosen.values())), [written, sheet.chosen]);
  const boxes = useMemo(() => new Map(sheet.boxes.map((box) => [box.key, box])), [sheet.boxes]);

  const listed = useMemo(() => {
    const words = q.split(/\s+/).map((word) => fold(word).key).filter((word) => word !== '');
    return things.filter((thing) => {
      // What waits to be saved is seen, whichever things are asked for.
      const isWaiting = sheet.chosen.has(thing.ref);
      if (!isAll && !isNetwork(thing) && !isWaiting) return false;
      if (isOnlyFree && thing.was !== null && !isWaiting) return false;
      const choice = placeOf(sheet, { key: thing.ref, was: thing.was });
      return matches(thing, choice ? choiceText(choice, places) : '', words);
    });
  }, [things, isAll, isOnlyFree, q, sheet, places]);
  const held = useHeld(listed, (thing) => thing.ref, `${isAll} ${isOnlyFree} ${q}`);
  const keys = useMemo(() => [...sheet.boxes.map((box) => box.key), ...held.rows.map((thing) => thing.ref)], [sheet.boxes, held.rows]);
  const rowOf = (key: string): RowKey => ({ key, was: byRef.get(key)?.was ?? null });

  const inScope = things.filter((thing) => isAll || isNetwork(thing));
  const free = inScope.filter((thing) => thing.was === null && !sheet.chosen.get(thing.ref)).length;

  // "Use the 3 names in Site" on the first page leads here with every row
  // filled in already; nothing is saved by it.
  const usesSites = params.get('from') === 'site';
  useEffect(() => {
    if (!usesSites || loading || query.isPending) return;
    change((now) => fromSites(now, inScope, places));
    say('from', null);
    // Once, when the rows are there: what is chosen after that is the person's.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [usesSites, loading, query.isPending]);

  // ----------------------------------------------------- where the cursor is

  const [active, setActive] = useState<string | null>(null);
  const pickerRef = useRef<PlacePickerHandle>(null);
  const boxRef = useRef<BoxLineHandle>(null);
  const saveRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  /** What to do with the field once its row is drawn. */
  const wanted = useRef<'focus' | 'open' | 'save' | null>(null);
  useLayoutEffect(() => {
    if (wanted.current === 'save') {
      wanted.current = null;
      saveRef.current?.focus();
      return;
    }
    if (wanted.current === null || !pickerRef.current) return;
    if (wanted.current === 'open') pickerRef.current.open();
    else pickerRef.current.focus();
    wanted.current = null;
  });

  const activate = (key: string, how: 'focus' | 'open' = 'focus') => {
    wanted.current = how;
    setActive(key);
  };

  // The page is opened to type into it: the cursor stands ready in the first
  // row that has no place, and where there is no switch at all in the line for
  // one nobody can read. Whoever types in that line or in the search already is
  // not called away by the first row that appears.
  const hasBegun = useRef(false);
  useEffect(() => {
    if (hasBegun.current || loading) return;
    const on = document.activeElement;
    const isTyping = on instanceof HTMLInputElement && on.type !== 'checkbox' && !on.closest('[role="table"]');
    if (!isTyping && keys.length === 0 && (error || inScope.length > 0)) return;
    hasBegun.current = true;
    if (isTyping) return;
    if (keys.length === 0) {
      boxRef.current?.focus();
      return;
    }
    const first = keys.find((key) => placeOf(sheet, rowOf(key)) === null) ?? keys[0];
    if (first !== undefined) activate(first);
  });

  // -------------------------------------------------------------- selection

  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const marked = keys.filter((key) => selected.has(key));

  const select = (key: string, isRange: boolean) => {
    const next = new Set(selected);
    const from = isRange && anchor.current !== null ? keys.indexOf(anchor.current) : -1;
    const to = keys.indexOf(key);
    if (from >= 0 && to >= 0) {
      for (const each of keys.slice(Math.min(from, to), Math.max(from, to) + 1)) next.add(each);
    } else if (!next.delete(key)) next.add(key);
    anchor.current = key;
    setSelected(next);
  };

  /** The rows a choice made in this one is for: all that are selected with it. */
  const together = (key: string) => (selected.has(key) && marked.length > 1 ? marked : [key]);

  const go = (from: string, delta: 1 | -1) => {
    const next = keys[keys.indexOf(from) + delta];
    if (next !== undefined) activate(next);
    else if (delta === 1) {
      // The last one is done: what is left is saving, or one nobody can read.
      if (saveRef.current && !saveRef.current.disabled) saveRef.current.focus();
      else boxRef.current?.focus();
    }
  };

  // -------------------------------------------------------- the line below

  const [box, setBox] = useState<BoxDraft>(NO_BOX);
  const holders = useMemo(() => holdersOf(things, sheet.boxes), [things, sheet.boxes]);

  // ---------------------------------------------------- checking and saving

  const [fillSite, setFillSite] = useState<boolean | undefined>(undefined);
  const made = useMemo(() => opsOf(sheet), [sheet]);
  const { preview, error: previewError, check } = usePreview(made, fillSite, written);
  const page = useMemo(
    () => ({ isThere: (ref: string) => byRef.has(ref), textOf: (choice: Choice) => choiceText(choice, places) }),
    [byRef, places],
  );
  const problems = useMemo(
    () =>
      preview && preview.of.ops.length > 0 ? rowProblems(preview.applied, preview.of, sheet, page) : new Map<string, never[]>(),
    [preview, sheet, page],
  );
  const stopped = useMemo(() => stoppedRows(problems), [problems]);
  /** The boxes with a name that is there already: that is seen, and stops nothing. */
  const beside = useMemo(
    () => new Map([...namesakes(sheet.boxes, things)].map(([key, twice]) => [key, [...(problems.get(key) ?? []), twice]])),
    [sheet.boxes, things, problems],
  );
  const count = countOf(sheet);
  const heldBack = [...stopped].filter((key) => sheet.chosen.has(key) || boxes.has(key)).length;
  const overtaken = [...sheet.chosen.keys()].filter((key) => isOvertaken(sheet, rowOf(key))).length;
  const [saving, setSaving] = useState(false);
  const [said, setSaid] = useState('');

  /** What was saved last here, to be put back on the sheet by Undo. */
  const saved = useRef<{ step: number; sheet: Sheet; back?: number } | null>(null);
  const { made: stepsMade, takenBack } = useSteps();
  useEffect(() => {
    const last = saved.current;
    if (!last) return;
    const back = last.back === undefined ? takenBack.find((step) => step.tookBack === last.step) : undefined;
    if (back) {
      last.back = back.step;
      change((now) => ({
        ...now,
        chosen: new Map([...last.sheet.chosen, ...now.chosen]),
        seen: new Map([...last.sheet.seen, ...now.seen]),
        boxes: [...last.sheet.boxes, ...now.boxes],
        counted: Math.max(last.sheet.counted, now.counted),
      }));
    } else if (last.back !== undefined && stepsMade.some((step) => step.tookBack === last.back)) {
      // Done again after all: nothing of it waits any more.
      saved.current = null;
      change((now) => without(now, new Set([...last.sheet.chosen.keys(), ...last.sheet.boxes.map((one) => one.key)])));
    }
  }, [takenBack, stepsMade, change]);

  const isHere = useRef(false);
  useEffect(() => {
    isHere.current = true;
    return () => {
      isHere.current = false;
    };
  }, []);
  /** Takes off the sheet what is written, at once or by *Try again* later. */
  const finish = (outcome: Extract<Outcome, { is: 'done' }>, ops: readonly Op[]) => {
    const rows = writtenRows(outcome.sent ?? ops);
    if (!isHere.current) {
      // Whoever left the page while it was saved finds only the rest here.
      takeOffDraft(kept, rows);
      return;
    }
    if (outcome.applied.step !== undefined) {
      const notSaved = without(kept, rows);
      saved.current = {
        step: outcome.applied.step,
        sheet: without(kept, new Set([...notSaved.chosen.keys(), ...notSaved.boxes.map((one) => one.key)])),
      };
    }
    reset((now) => afterSaving(now, kept, rows));
    setSelected(new Set());
    setFillSite(undefined);
    setSaid(`Saved: ${plural(rows.size, 'thing')}.`);
    hasBegun.current = false;
  };

  const save = async () => {
    if (saving || count === 0) return;
    setSaving(true);
    // A row that was corrected a moment ago is not to stay behind because of
    // what was wrong with it before, nor one just typed to be written in part.
    const known = await check();
    const leave = known ? stoppedRows(rowProblems(known.applied, known.of, sheet, page)) : stopped;
    const going = without(sheet, leave);
    const n = countOf(going);
    if (n === 0) {
      setSaving(false);
      setSaid('Nothing was saved: the rows say why.');
      return;
    }
    const { ops } = opsOf(sheet, leave);
    const title = `Set buildings: ${plural(n, 'thing')}`;
    const outcome = await door.apply(
      { ops, title, ...(fillSite === undefined ? {} : { fill_site: fillSite }) },
      {
        title,
        late: (after) => finish(after, ops),
        done: savedWords(
          going,
          (key) => apart(byRef.get(key)?.name ?? boxes.get(key)?.name ?? ''),
          (choice) => choiceText(choice, places),
        ),
      },
    );
    setSaving(false);
    if (outcome.is === 'done') finish(outcome, ops);
  };
  // Saving from a row takes along what was typed in it, which is on the sheet
  // only after the next render.
  const [wantsSave, setWantsSave] = useState(0);
  /** Saving was asked for in the line below: what is typed there is meant too. */
  const isFromLine = useRef(false);
  useEffect(() => {
    if (wantsSave === 0) return;
    if (isFromLine.current) {
      isFromLine.current = false;
      // It is on the sheet only after the next render, as above.
      if (boxRef.current?.add() === true) setWantsSave((times) => times + 1);
      return;
    }
    void save();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wantsSave]);

  const discard = async () => {
    // Thrown away, it is gone: this one thing cannot be taken back by Undo.
    if (count < 5) {
      // Too few to ask: the keys bring them back.
      change((now) => ({ ...EMPTY_SHEET, last: now.last, counted: now.counted }));
      setSaid('Thrown away. Ctrl+Z brings it back.');
      return;
    }
    const yes = await confirm({
      title: `Throw away ${plural(count, 'change')}?`,
      description: 'What was chosen on this page and not saved will be gone. Nothing that is saved changes.',
      confirmLabel: 'Throw away',
      tone: 'danger',
    });
    if (yes) reset((now) => ({ ...EMPTY_SHEET, last: now.last }));
  };

  // -------------------------------------------------------------- the rows

  const on = useSteady({
    open: (key: string) => activate(key, 'open'),
    take: (key: string, choice: Choice | null) => {
      const rows = together(key);
      change((now) => choose(now, rows.map(rowOf), choice));
      const name = rows.length > 1 ? plural(rows.length, 'thing') : apart(byRef.get(key)?.name ?? boxes.get(key)?.name ?? '');
      setSaid(`${name}: ${choice ? choiceText(choice, places) : 'no place'}`);
    },
    enter: (key: string) => {
      const rows = together(key);
      setSelected(new Set());
      go(rows.at(-1) ?? key, 1);
    },
    move: (key: string, delta: 1 | -1, extend: boolean) => {
      const next = keys[keys.indexOf(key) + delta];
      if (!extend) {
        setSelected(new Set());
        go(key, delta);
      } else if (next !== undefined) {
        setSelected((before) => new Set([...before, key, next]));
        anchor.current = next;
        activate(next);
      }
    },
    select,
    restore: (key: string) =>
      change((now) =>
        isBoxKey(key)
          ? dropBox(now, key)
          : { ...now, chosen: new Map([...now.chosen].filter(([each]) => each !== key)) },
      ),
    edit: (key: string) => {
      const one = boxes.get(key);
      if (!one) return;
      setBox({ name: one.name, ports: one.ports, on: one.on, place: sheet.chosen.get(key) ?? null });
      change((now) => dropBox(now, key));
      boxRef.current?.focus();
    },
    meant: (key: string, said: string, candidate: Candidate) => {
      const { ref } = candidate;
      // A box is offered by its `tmp`, so every other thing is written down; a
      // port `port:<id>|f|5` is where `gear:<id>` is.
      const isKnown = !ref.startsWith('port:') || byRef.has(ref.replace(/^port:([^|]*).*$/, 'gear:$1'));
      change((now) => meanBox(now, key, said, candidate, isKnown));
    },
    wayOut: (key: string, op: Op) => change((now) => wayOutOfBox(now, key, op)),
  });

  const lastPlaced = sheet.last ? placedOf(sheet.last, places) : undefined;
  const recent = useMemo(() => recentRefs(sheet, places, mine?.recent ?? []), [sheet, places, mine]);
  const offerFor = (thing: Thing | undefined): Choice | null => {
    if (sheet.last) return sheet.last;
    // Before anything was taken, what the inventory says of it is the best guess.
    return thing && thing.site !== '' ? certain({ places, text: thing.site }) : null;
  };

  const drawRow = (key: string, index: number) => {
    const one = boxes.get(key);
    const thing = byRef.get(key);
    if (!one && !thing) return null;
    const was = thing?.was ?? null;
    const choice = placeOf(sheet, { key, was });
    const isChanged = sheet.chosen.has(key);
    const boxHint = one && [one.ports && `${one.ports.trim()} ports`, one.on && `on ${one.on.trim()}`].filter(Boolean).join(' · ');
    return (
      <SheetRow
        key={key}
        row={key}
        index={index + 1}
        name={one?.name ?? thing?.name ?? ''}
        kind={one ? 'unmanaged_switch' : (thing?.kind ?? 'unknown')}
        hint={boxHint ?? thing?.hint ?? ''}
        site={thing?.site ?? ''}
        place={choice ? choiceText(choice, places) : ''}
        {...(isChanged && was ? { before: choiceText(was, places, 'last') } : {})}
        isChanged={isChanged}
        isOvertaken={isOvertaken(sheet, { key, was })}
        {...(was && thing?.wrote ? { wroteBy: thing.wrote.by, wroteAt: thing.wrote.at } : {})}
        isBox={one !== undefined}
        isSelected={selected.has(key)}
        keepOff={thing?.keepOff === true}
        problems={beside.get(key) ?? problems.get(key)}
        {...(key === active
          ? {
              picker: {
                places,
                value: choice,
                forSeveral: together(key).length > 1,
                offer: choice === null && !isChanged ? offerFor(thing) : null,
                recent,
                favourites: mine?.favourites,
                beside: lastPlaced,
                placeholder: 'Building',
                pickerRef,
              },
            }
          : {})}
        on={on}
      />
    );
  };

  // ------------------------------------------------------------------- keys

  useVerbs([
    { key: '/', label: 'Search', run: () => searchRef.current?.focus() },
    { key: 'n', label: 'A switch nobody can read', run: () => boxRef.current?.focus() },
  ]);

  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented) return;
    if (matchesShortcut(event, 'mod+enter')) {
      event.preventDefault();
      if (event.repeat) return;
      isFromLine.current = box.name.trim() !== '' && event.target instanceof Element && event.target.closest('form') !== null;
      setWantsSave((times) => times + 1);
    } else if (matchesShortcut(event, 'mod+z') && canUndo && isOwnField(event.target)) {
      event.preventDefault();
      undo();
    } else if (
      (matchesShortcut(event, 'mod+shift+z') || matchesShortcut(event, 'mod+y')) &&
      canRedo &&
      isOwnField(event.target)
    ) {
      event.preventDefault();
      redo();
    }
  };
  // After a press on an empty spot nothing has the focus: the keys of the
  // sheet are meant all the same, before the steps that are saved already.
  const keysOf = useSteady({ onKey });
  useEffect(() => {
    const onBody = (event: KeyboardEvent) => {
      if (event.target === document.body && !document.getElementById('root')?.inert) keysOf.onKey(event);
    };
    document.addEventListener('keydown', onBody);
    return () => document.removeEventListener('keydown', onBody);
  }, [keysOf]);

  // ------------------------------------------------------------------- page

  const failure = query.error ?? error;
  const readAgain = () => {
    void query.refetch();
    refetch();
  };
  if (failure && things.length === 0 && !loading) {
    return (
      <Page>
        <ErrorState
          title="The list of switches could not be read"
          error={failure}
          onRetry={readAgain}
        />
      </Page>
    );
  }

  const sites = sitesToUse(inScope.filter((thing) => !sheet.chosen.has(thing.ref)));
  const chips = buildingsAtHand(places, recent);
  const put = (choice: Choice | null) => {
    change((now) => choose(now, marked.map(rowOf), choice));
    setSelected(new Set());
    // What was pressed is gone with the selection, and the focus with it: it
    // goes on to the next row that has no place, else to saving.
    const after = keys.slice(keys.indexOf(marked.at(-1) ?? '') + 1).find((key) => placeOf(sheet, rowOf(key)) === null);
    if (after !== undefined) activate(after);
    else wanted.current = 'save';
    if (choice) setSaid(`${plural(marked.length, 'thing')}: ${choiceText(choice, places)}`);
  };

  return (
    <Page className={styles.page} onKeyDown={(event) => onKey(event.nativeEvent)}>
      <Toolbar>
        <SearchInput
          ref={searchRef}
          className={styles.search}
          aria-label="Search switches"
          placeholder="Search name, model, address, Site…"
          value={q}
          onChange={(text) => say('q', text)}
          onKeyDown={(event) => {
            if (event.key !== 'ArrowDown' && event.key !== 'Enter') return;
            const [first] = keys;
            if (first === undefined) return;
            event.preventDefault();
            activate(first);
          }}
        />
        <div className={styles.segmented} role="group" aria-label="Which things">
          <button type="button" aria-pressed={!isAll} onClick={() => say('show', null)}>
            Switches
          </button>
          <button type="button" aria-pressed={isAll} onClick={() => say('show', 'all')}>
            Everything
          </button>
        </div>
        <Checkbox checked={isOnlyFree} onChange={(event) => say('only', event.target.checked ? null : 'no')}>
          Only those without a place
        </Checkbox>
        <ToolbarSpacer />
        {sites.things > 0 && (
          <Button
            size="sm"
            title={sites.sites.join(', ')}
            onClick={() => change((now) => fromSites(now, inScope, places))}
          >
            Use {sites.sites.length === 1 ? 'the name' : `the ${sites.sites.length} names`} in Site for {sites.things}
          </Button>
        )}
        <span className={styles.count} aria-live="polite">
          {loading
            ? 'Loading…'
            : inScope.length === 0
              ? ''
              : free === 0
              ? inScope.length === 1
                ? 'It has a place'
                : `All ${formatCount(inScope.length)} have a place`
              : `${formatCount(free)} of ${formatCount(inScope.length)} have no place yet`}
        </span>
      </Toolbar>

      {failure && !loading && (
        <p className={styles.partly} role="alert">
          <span>Not everything could be read, so a row can be missing or say less than is known: {failure.message}</span>
          <Button size="sm" onClick={readAgain}>
            Try again
          </Button>
        </p>
      )}

      <div className={styles.bulk} role="region" aria-label="Several at once" data-on={marked.length > 0 || undefined}>
        {marked.length === 0 ? (
          <span className={styles.hintText}>
            Type a building and press Enter; the next row is offered the same one. Several at once: select the first,
            then the last with Shift.
          </span>
        ) : (
          <>
            <strong className={styles.bulkCount}>{plural(marked.length, 'row')} to</strong>
            {chips.map((placed) => (
              <Button key={placed.row.ref} size="sm" title={apart(wayTo(placed))} onClick={() => put(choiceOfPlace(placed))}>
                <Name>{placed.row.name}</Name>
              </Button>
            ))}
            <PlacePicker
              className={styles.bulkPicker}
              size="sm"
              aria-label={`Place for ${plural(marked.length, 'row')}`}
              placeholder={chips.length > 0 ? 'Another place' : 'Building'}
              places={places}
              value={null}
              onChange={put}
              recent={recent}
              favourites={mine?.favourites}
              beside={lastPlaced}
            />
            <ToolbarSpacer />
            <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
              Clear selection
            </Button>
          </>
        )}
      </div>

      <div className={styles.list} {...held.busy}>
        {held.waiting > 0 && (
          <Button size="sm" className={styles.waiting} onClick={held.show}>
            {plural(held.waiting, 'new switch', 'new switches')}
          </Button>
        )}
        <SheetList
          keys={loading ? [] : keys}
          active={active}
          row={drawRow}
          head={
            <div role="row" className={styles.head}>
              <span role="columnheader" className={styles.check}>
                <Checkbox
                  aria-label="Select all rows"
                  checked={keys.length > 0 && marked.length === keys.length}
                  indeterminate={marked.length > 0 && marked.length < keys.length}
                  disabled={keys.length === 0}
                  onChange={() => setSelected(marked.length === keys.length ? new Set() : new Set(keys))}
                />
              </span>
              <span role="columnheader">Name</span>
              <span role="columnheader" className={styles.hint}>
                What it is
              </span>
              <span role="columnheader" className={styles.site}>
                Site
              </span>
              <span role="columnheader">Place</span>
              <span role="columnheader" className={styles.end}>
                <span className="visually-hidden">Actions</span>
              </span>
            </div>
          }
          empty={
            loading ? (
              <LoadingRows />
            ) : keys.length === 0 ? (
              inScope.length === 0 ? (
                <EmptyState
                  icon={RouterIcon}
                  title={isAll ? 'Nothing is known yet' : 'No switches yet'}
                  description="Nocturne shows here what it found or what was added. A switch nobody can read can be written down in the line below, right now."
                  action={
                    <>
                      <Button variant="primary" onClick={() => void navigate(GET_DEVICES.to)}>
                        {GET_DEVICES.label}
                      </Button>
                      <Button icon={Plus} onClick={() => boxRef.current?.focus()}>
                        Write one down
                      </Button>
                    </>
                  }
                />
              ) : q !== '' ? (
                <EmptyState
                  size="compact"
                  icon={RouterIcon}
                  title={`Nothing here is called “${q}”`}
                  action={<Button onClick={() => say('q', null)}>Clear the search</Button>}
                />
              ) : (
                <EmptyState
                  icon={ListChecks}
                  title={isAll ? 'Everything has a place' : 'Every switch has a place'}
                  description="What Nocturne sees on them follows: a camera on a switch in Building B is in Building B."
                  action={
                    <>
                      <Button variant="primary" onClick={() => void navigate('/places')}>
                        See the places
                      </Button>
                      <Button onClick={() => say('only', 'no')}>Show them all</Button>
                    </>
                  }
                />
              )
            ) : undefined
          }
        />
      </div>

      <BoxLine
        ref={boxRef}
        draft={box}
        onDraft={setBox}
        holders={holders}
        picker={{
          places,
          recent,
          offer: box.place ? null : sheet.last,
          ...(mine ? { favourites: mine.favourites } : {}),
          ...(lastPlaced ? { beside: lastPlaced } : {}),
        }}
        onAdd={(added, place) => {
          change((now) => addBox(now, added, place));
          setSaid(`${apart(added.name.trim())} is on the list. It is not saved yet.`);
        }}
      />

      <SaveBar
        count={count}
        held={heldBack}
        overtaken={overtaken}
        gone={gone.size}
        leftAt={leftAt}
        applied={count > 0 ? preview?.applied : undefined}
        fillSite={fillSite}
        onFillSite={setFillSite}
        onSave={() => void save()}
        onDiscard={() => void discard()}
        saving={saving}
        saveRef={saveRef}
        {...(previewError ? { error: previewError.message } : {})}
      />
      <span className="visually-hidden" aria-live="polite">
        {said}
      </span>
    </Page>
  );
}

/** A field with a text of its own takes back its own text. */
function isOwnField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLInputElement)) return true;
  return target.closest('[data-row]') !== null || target.type === 'checkbox';
}

function placedOf(choice: Choice, places: Places): Placed | undefined {
  if (choice.is === 'nowhere') return undefined;
  if (choice.is === 'place') return places.byRef.get(choice.ref);
  const way = choiceText(choice, places);
  return places.all.find((placed) => placed.planned && wayTo(placed) === way);
}

/** What was used last: first on this sheet, then what one's account remembers. */
function recentRefs(sheet: Sheet, places: Places, kept: readonly string[]): string[] {
  const used = [...sheet.chosen.values()]
    .reverse()
    .map((choice) => (choice ? placedOf(choice, places)?.row.ref : undefined))
    .filter((ref) => ref !== undefined);
  return [...new Set([...(sheet.last ? [placedOf(sheet.last, places)?.row.ref] : []), ...used, ...kept])]
    .filter((ref) => ref !== undefined)
    .slice(0, 5);
}

/** The buildings one is most likely to want next, those used last first. */
function buildingsAtHand(places: Places, recent: readonly string[]): Placed[] {
  const all = places.all.filter((placed) => buildingOf(placed) === placed && !placed.closed && placed.row.lab_id === undefined);
  const used = recent
    .map((ref) => places.byRef.get(ref))
    .map((placed) => (placed ? buildingOf(placed) : undefined))
    .filter((placed) => placed !== undefined && all.includes(placed)) as Placed[];
  if (all.length <= CHIPS) return all;
  return [...new Set([...used, ...all])].slice(0, CHIPS);
}

function LoadingRows() {
  return (
    <div aria-busy="true">
      {Array.from({ length: 8 }, (_, at) => (
        <div key={at} className={styles.row} aria-hidden="true">
          <span />
          <Skeleton width={`${45 + ((at * 13) % 40)}%`} />
          <span className={styles.hint}>
            <Skeleton width={`${40 + ((at * 17) % 45)}%`} />
          </span>
          <span className={styles.site} />
          <Skeleton height={28} shape="block" />
          <span />
        </div>
      ))}
    </div>
  );
}
