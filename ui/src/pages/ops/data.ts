/**
 * Everything the Operations screen reads and writes.
 *
 * All of it is `nocturne-ops` (`docs/dev/features/ops.md`), except the job
 * history, which is the core's own `jobs.*`, the list of terminal sessions
 * evidence can be captured from (`terminal.list`), and three reads that only
 * exist to turn an id into a name: `devices.list`, `alerts.list`,
 * `changes.list`.
 * Those three belong to other features, so every hook that uses one is
 * written to work without it — the backend already reports a missing source
 * inside its own answers, and `useHasMethod` decides whether a *control* that
 * needs one is offered at all.
 *
 * One read polls on a timer, the sheet of a shift that goes on
 * (`useHandover` says why). Every other one names the events that can change
 * it, which is enough: an incident's own record moves on `incidents.changed`,
 * and the sources its timeline gathers from announce themselves too, so a
 * note typed in another window appears here without a refresh.
 */

import { useEffect, useEffectEvent, useRef, useState } from 'react';
import {
  hashKey,
  useMutation,
  useQueryClient,
  type UseMutationResult,
  type UseQueryResult,
} from '@tanstack/react-query';
import { rpc, subscribe } from '@/api/client';
import { isRpcError, type RpcError } from '@/api/errors';
import { invalidateMethods, rpcQueryKey, useRpc, useRpcMutation, type UseRpcOptions } from '@/api/hooks';
import type { AiEventEnvelope, AiStatus, Chat } from '@/api/types/ai';
import type { Alert } from '@/api/types/monitor';
import type { ChangeSummary } from '@/api/types/changes';
import type { Device, Job, JobFilter } from '@/api/types/core';
import type { SessionInfo } from '@/api/types/terminal';
import type {
  AuditActionsResult,
  AuditSearchParams,
  AuditSearchResult,
  Evidence,
  EvidenceAddTextParams,
  EvidenceAttachParams,
  EvidenceCaptureTerminalParams,
  EvidenceDeleteParams,
  EvidenceDeleteResult,
  EvidenceListParams,
  EvidenceListResult,
  EvidenceRenameParams,
  EvidenceWithBody,
  GeneratedReport,
  Handover,
  HandoverConflictDetails,
  HandoverListResult,
  HandoverSaveParams,
  HandoverTakeOverParams,
  Incident,
  IncidentsCreateParams,
  IncidentsListParams,
  IncidentsLinkResult,
  IncidentsListResult,
  IncidentsNoteParams,
  IncidentsSuggestResult,
  LogAddParams,
  LogLine,
  LogListParams,
  LogListResult,
  Note,
  NoteHead,
  Rendered,
  ReportHead,
  ReportsGenerateParams,
  ReportsKindsResult,
  ReportsSaveParams,
  SavedHandover,
  SavedReport,
} from '@/api/types/ops';
import { toast } from '@/design/Toast';
import { utcOffsetMinutes } from './moments';

/**
 * {@link useRpc} for a record that somebody else can change or delete.
 *
 * That is announced, and heard only while something shows the record. What
 * the cache still has from an earlier look may be a note that was deleted
 * since, or a sheet that says nobody has the alert which was taken a moment
 * ago on another page. So it stops being fresh when the look ends: the next
 * one shows it and reads it again.
 */
function useRecord<T>(
  method: string,
  params: unknown,
  options: UseRpcOptions,
): UseQueryResult<T, RpcError> {
  const queryClient = useQueryClient();
  const hash = hashKey(rpcQueryKey(method, params));
  useEffect(
    () => () => {
      void queryClient.invalidateQueries({
        predicate: ({ queryHash }) => queryHash === hash,
        refetchType: 'none',
      });
    },
    [queryClient, hash],
  );
  return useRpc<T>(method, params, options);
}

/** The topics that can change an incident, including the ones it gathers from. */
const INCIDENT_TOPICS = ['incidents.changed', 'alerts.changed', 'changes.changed', 'audit.appended'];

// ------------------------------------------------------------------ incidents

export function useIncidents(params: IncidentsListParams) {
  return useRpc<IncidentsListResult>('incidents.list', params, { invalidateOn: INCIDENT_TOPICS });
}

export function useIncident(id: string | null) {
  return useRpc<Incident>('incidents.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: INCIDENT_TOPICS,
  });
}

/**
 * What is inside the incident's window that nobody has linked yet.
 *
 * This is the one read on the screen that can be slow — it asks the alerting
 * and change features and reads the snapshot table — so it is a read of its
 * own rather than part of the incident, and the timeline draws without
 * waiting for it.
 */
export function useSuggestedLinks(id: string | null, enabled: boolean) {
  return useRpc<IncidentsSuggestResult>('incidents.suggest_links', id ? { id } : undefined, {
    enabled: id !== null && enabled,
    invalidateOn: ['incidents.changed', 'config.changed'],
  });
}

const INCIDENT_WRITES = ['incidents.', 'overview.', 'handover.', 'audit.'];

function useIncidentMutation<P>(method: string, errorToast: string) {
  return useRpcMutation<Incident, P>(method, { invalidates: INCIDENT_WRITES, errorToast });
}

export function useCreateIncident() {
  return useIncidentMutation<IncidentsCreateParams>('incidents.create', 'The incident could not be opened');
}

export function useUpdateIncident() {
  return useIncidentMutation<Record<string, unknown>>('incidents.update', 'That change could not be saved');
}

export function useAddNote() {
  return useIncidentMutation<IncidentsNoteParams>('incidents.note', 'The note could not be added');
}

/** `incidents.link` and `.sync` answer with the incident *and* what the call did. */
export function useLinkToIncident() {
  return useRpcMutation<IncidentsLinkResult, Record<string, unknown>>('incidents.link', {
    invalidates: INCIDENT_WRITES,
    errorToast: 'That could not be linked',
  });
}

export function useSyncIncident() {
  return useRpcMutation<IncidentsLinkResult, { id: string }>('incidents.sync', {
    invalidates: INCIDENT_WRITES,
    errorToast: 'The timeline could not be read again',
  });
}

export function useAcknowledgeIncident() {
  return useIncidentMutation<{ id: string; author?: string }>(
    'incidents.acknowledge',
    'The incident could not be acknowledged',
  );
}

export function useResolveIncident() {
  return useIncidentMutation<{ id: string; root_cause: string; author?: string }>(
    'incidents.resolve',
    'The incident could not be resolved',
  );
}

export function useReopenIncident() {
  return useIncidentMutation<{ id: string; why: string; author?: string }>(
    'incidents.reopen',
    'The incident could not be reopened',
  );
}

export function useDeleteIncident() {
  return useRpcMutation<{ deleted: boolean }, { id: string }>('incidents.delete', {
    invalidates: INCIDENT_WRITES,
    errorToast: 'The incident could not be deleted',
  });
}

// ------------------------------------------------------------------- handover

/** What can put a line on a shift's sheet, or move one. */
const SHEET_TOPICS = [
  'ops.log.changed',
  'incidents.changed',
  'alerts.changed',
  'changes.changed',
  'config.changed',
  'evidence.changed',
  'jobs.changed',
  'handover.changed',
  // A maintenance window was made, moved or deleted.
  'monitor.status_changed',
];

/** Forty switches that come back are one read of the shift, not forty. */
const SHEET_GAP_MS = 5_000;

/** What went down is read from samples, and no event announces a sample. */
const SHEET_REFETCH_MS = 60_000;

/**
 * A shift as it is being handed over. Without `until` it goes on: it is read
 * again as things happen, at most every few seconds, because it reads the
 * whole shift each time and is open longest on the worst nights.
 */
export function useHandover(since: number | null, until: number | null) {
  const params = since === null ? undefined : until === null ? { since } : { since, until };
  const query = useRecord<Handover>('handover.generate', params, {
    enabled: since !== null,
    refetchInterval: until === null ? SHEET_REFETCH_MS : undefined,
  });

  const lastRead = useRef(0);
  const refetch = useEffectEvent(() => {
    lastRead.current = Date.now();
    void query.refetch();
  });
  const going = since !== null;
  useEffect(() => {
    if (!going) return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const nudge = () => {
      if (timer) return;
      timer = setTimeout(
        () => {
          timer = null;
          refetch();
        },
        Math.max(300, lastRead.current + SHEET_GAP_MS - Date.now()),
      );
    };
    const stops = SHEET_TOPICS.map((topic) => subscribe(topic, nudge));
    return () => {
      for (const stop of stops) stop();
      if (timer) clearTimeout(timer);
    };
  }, [going]);

  return query;
}

/** How many saved handovers the list reads at first, and more each time it is asked. */
export const SAVED_PAGE = 20;

export function useSavedHandovers(params: { query?: string; limit: number }) {
  return useRecord<HandoverListResult>('handover.list', params, { invalidateOn: ['handover.changed'] });
}

/** The newest one there is: where the next begins, and what may still wait for somebody. */
export function useLastHandover() {
  return useRecord<HandoverListResult>('handover.list', { limit: 1 }, { invalidateOn: ['handover.changed'] });
}

export function useSavedHandover(id: string | null) {
  return useRecord<SavedHandover>('handover.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: ['handover.changed'],
  });
}

const HANDOVER_WRITES = ['handover.', 'overview.', 'audit.'];

/**
 * A write whose answer can take away what it was pressed on: the row of a line
 * that is removed, the form that is filled in. What follows it — the Undo, the
 * way back to the list — is `arrived` and no callback of `mutate`: those go
 * with the button and are then never called.
 */
function useWrite<T, P>(
  method: string,
  {
    invalidates,
    errorToast,
    arrived,
  }: {
    invalidates: string[];
    errorToast: string | false;
    arrived?: (answer: T, params: P) => void;
  },
): UseMutationResult<T, RpcError, P> {
  const queryClient = useQueryClient();
  return useMutation<T, RpcError, P>({
    mutationFn: (params) => rpc<T>(method, params),
    onSuccess: async (answer, params) => {
      arrived?.(answer, params);
      await invalidateMethods(queryClient, invalidates);
    },
    onError: (error) => {
      if (errorToast !== false) toast.error(errorToast, { description: error.message });
    },
  });
}

/** Is whoever asked still looking? What arrives later is told in a toast. */
export function useStillHere(): () => boolean {
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  return () => here.current;
}

/**
 * Saves a handover. `arrived` is called when the engine has answered, also
 * when the person has gone to another page meanwhile: what this browser keeps
 * of the text may go then, and not before.
 *
 * A failure is `error`, shown beside the text that did not arrive. Somebody
 * who has gone on is told in a toast.
 */
export function useSaveHandover(arrived: (stored: SavedHandover) => void) {
  const queryClient = useQueryClient();
  const stillHere = useStillHere();
  return useMutation<SavedHandover, RpcError, HandoverSaveParams>({
    mutationFn: (params) =>
      rpc<SavedHandover>('handover.save', { ...params, utc_offset_minutes: utcOffsetMinutes() }),
    onSuccess: async (stored) => {
      arrived(stored);
      await invalidateMethods(queryClient, HANDOVER_WRITES);
    },
    onError: (error) => {
      if (stillHere()) return;
      toast.error('The handover is not saved', {
        description: `${error.message} What you wrote is still on the Handover page.`,
      });
    },
  });
}

/** The conflict's `details`: the record as it is now. */
export function handoverInConflict(error: unknown): SavedHandover | null {
  if (!isRpcError(error) || error.code !== 'conflict') return null;
  const details = error.details as Partial<HandoverConflictDetails> | undefined;
  return details?.handover ?? null;
}

export function useTakeOver(arrived?: (stored: SavedHandover) => void) {
  return useWrite<SavedHandover, HandoverTakeOverParams>('handover.take_over', {
    invalidates: HANDOVER_WRITES,
    errorToast: false,
    arrived,
  });
}

export function useGiveBack(arrived?: () => void) {
  return useWrite<SavedHandover, { id: string }>('handover.give_back', {
    invalidates: HANDOVER_WRITES,
    errorToast: 'That could not be taken back',
    arrived,
  });
}

export function useDeleteHandover(arrived: () => void) {
  return useWrite<{ deleted: boolean }, { id: string }>('handover.delete', {
    invalidates: HANDOVER_WRITES,
    errorToast: 'That saved handover could not be deleted',
    arrived,
  });
}

// ------------------------------------------------------------------ shift log

/** The lines of a span of time, newest first. */
export function useShiftLog(params: LogListParams | null) {
  return useRecord<LogListResult>('ops.log.list', params ?? undefined, {
    enabled: params !== null,
    invalidateOn: ['ops.log.changed'],
  });
}

/** A line can be on an incident's timeline as well, and is on the handover. */
const LOG_WRITES = ['ops.log.', 'incidents.', 'handover.', 'audit.'];

/** Like {@link useSaveHandover}: `arrived` when the engine has the line. */
export function useAddLogLine(arrived: (line: LogLine) => void) {
  const queryClient = useQueryClient();
  const stillHere = useStillHere();
  return useMutation<LogLine, RpcError, LogAddParams>({
    mutationFn: (params) => rpc<LogLine>('ops.log.add', params),
    onSuccess: (line) => {
      arrived(line);
      // Not waited for: the next line can be typed while the whole handover
      // is read again.
      void invalidateMethods(queryClient, LOG_WRITES);
    },
    onError: (error) => {
      if (stillHere()) return;
      toast.error('The line is not in the shift log', {
        description: `${error.message} It is still in the field.`,
      });
    },
  });
}

export function useDeleteLogLine(arrived: () => void) {
  return useWrite<{ deleted: boolean }, { id: string }>('ops.log.delete', {
    invalidates: LOG_WRITES,
    errorToast: 'That line could not be removed',
    arrived,
  });
}

// -------------------------------------------------------------------- reports

export function useReportKinds() {
  return useRpc<ReportsKindsResult>('reports.kinds');
}

export function useReport(params: ReportsGenerateParams | null) {
  return useRpc<GeneratedReport>(
    'reports.generate',
    params === null
      ? undefined
      : { ...params, utc_offset_minutes: utcOffsetMinutes(params.until ?? undefined) },
    { enabled: params !== null },
  );
}

export function useSavedReports() {
  return useRecord<{ reports: ReportHead[]; next_cursor: string | null }>(
    'reports.list',
    { limit: 50 },
    { invalidateOn: ['reports.changed'] },
  );
}

export function useSavedReport(id: string | null) {
  return useRecord<SavedReport>('reports.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: ['reports.changed'],
  });
}

export function useSaveReport() {
  return useRpcMutation<SavedReport, ReportsSaveParams>('reports.save', {
    invalidates: ['reports.', 'audit.'],
    successToast: 'The report is kept',
    errorToast: 'The report could not be kept',
  });
}

export function useDeleteReport() {
  return useRpcMutation<{ deleted: boolean }, { id: string }>('reports.delete', {
    invalidates: ['reports.', 'audit.'],
    errorToast: 'That report could not be deleted',
  });
}

// ---------------------------------------------------------------------- notes

export function useNotes(params: { query?: string; tag?: string; device_id?: string }) {
  return useRecord<{ notes: NoteHead[]; next_cursor: string | null }>(
    'notes.list',
    { ...params, limit: 100 },
    { invalidateOn: ['notes.changed'] },
  );
}

export function useNote(id: string | null) {
  return useRecord<Note>('notes.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: ['notes.changed', 'devices.changed'],
  });
}

export function useSaveNote() {
  return useRpcMutation<Note, Record<string, unknown>>('notes.save', {
    invalidates: ['notes.', 'audit.'],
    errorToast: 'The note could not be saved',
  });
}

export function useDeleteNote(arrived: () => void) {
  return useWrite<{ deleted: boolean }, { id: string }>('notes.delete', {
    invalidates: ['notes.', 'audit.'],
    errorToast: 'The note could not be deleted',
    arrived,
  });
}

// ------------------------------------------------------------------- evidence

/**
 * A page of the evidence list, newest first. Heads only: a body is read when
 * one item is opened, never for a list.
 *
 * The list moves on `evidence.changed`, which the engine publishes for every
 * capture, rename, attachment and deletion, whichever screen asked for it —
 * so a capture made from the terminal or the map shows up here by itself.
 */
export function useEvidenceList(params: EvidenceListParams, enabled = true) {
  return useRpc<EvidenceListResult>('evidence.list', params, {
    enabled,
    invalidateOn: ['evidence.changed'],
  });
}

/** One item with its body. */
export function useEvidenceItem(id: string | null) {
  return useRpc<EvidenceWithBody>('evidence.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: ['evidence.changed'],
  });
}

/** An evidence write moves the item, the incidents it is on, the audit trail and the handover. */
const EVIDENCE_WRITES = ['evidence.', 'incidents.', 'audit.', 'handover.'];

export function useRenameEvidence() {
  return useRpcMutation<Evidence, EvidenceRenameParams>('evidence.rename', {
    invalidates: EVIDENCE_WRITES,
    errorToast: 'The title could not be changed',
  });
}

export function useAttachEvidence() {
  return useRpcMutation<Evidence, EvidenceAttachParams>('evidence.attach', {
    invalidates: EVIDENCE_WRITES,
    errorToast: 'It could not be attached',
  });
}

export function useDetachEvidence() {
  return useRpcMutation<Evidence, EvidenceAttachParams>('evidence.detach', {
    invalidates: EVIDENCE_WRITES,
    errorToast: 'It could not be detached',
  });
}

export function useDeleteEvidence() {
  return useRpcMutation<EvidenceDeleteResult, EvidenceDeleteParams>('evidence.delete', {
    invalidates: EVIDENCE_WRITES,
    errorToast: 'The evidence could not be deleted',
  });
}

/**
 * The two captures this screen can ask for itself. Neither toasts a failure:
 * the dialog that asked shows the engine's own reason where the person is
 * looking, and an `unavailable` there is an answer, not a breakage.
 */
export function useCaptureTerminal() {
  return useRpcMutation<EvidenceWithBody, EvidenceCaptureTerminalParams>('evidence.capture_terminal', {
    invalidates: EVIDENCE_WRITES,
    errorToast: false,
  });
}

export function useAddEvidenceText() {
  return useRpcMutation<EvidenceWithBody, EvidenceAddTextParams>('evidence.add_text', {
    invalidates: EVIDENCE_WRITES,
    errorToast: false,
  });
}

/** The terminal sessions the engine holds, to capture from one. Only called where the method exists. */
export function useTerminalSessions(enabled: boolean) {
  return useRpc<SessionInfo[]>('terminal.list', undefined, {
    enabled,
    invalidateOn: ['terminal.opened', 'terminal.closed', 'terminal.removed'],
  });
}

// ---------------------------------------------------------------------- audit

export function useAuditTrail(params: AuditSearchParams) {
  return useRpc<AuditSearchResult>('audit.search', params, { invalidateOn: ['audit.appended'] });
}

export function useAuditActions() {
  return useRpc<AuditActionsResult>('audit.actions', {}, { invalidateOn: ['audit.appended'] });
}

// ----------------------------------------------------------------------- jobs

export function useJobs(filter: JobFilter) {
  return useRpc<Job[]>('jobs.list', filter, { invalidateOn: ['jobs.changed'] });
}

export function useJob(id: string | null) {
  return useRpc<Job>('jobs.get', id ? { id } : undefined, {
    enabled: id !== null,
    invalidateOn: ['jobs.changed', 'jobs.log'],
  });
}

export function useCancelJob() {
  return useRpcMutation<{ cancelled: boolean }, { id: string }>('jobs.cancel', {
    invalidates: ['jobs.'],
    errorToast: 'That job could not be cancelled',
  });
}

// ------------------------------------------------------------- other features

/**
 * The inventory, for names and for the device picker. A failure is not an
 * error on this screen: the records carry their own device references, and
 * the picker simply says it cannot offer a list.
 */
export function useDevices() {
  return useRpc<Device[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed', 'devices.state'],
  });
}

/** Open alerts, for opening an incident from one. Only called where it exists. */
export function useOpenAlerts(enabled: boolean) {
  return useRpc<Alert[]>('alerts.list', { state: 'open', limit: 200 }, {
    enabled,
    invalidateOn: ['alerts.changed', 'alerts.raised'],
  });
}

/** Recent changes, for linking one to an incident by hand. */
export function useRecentChanges(enabled: boolean) {
  return useRpc<ChangeSummary[]>('changes.list', { limit: 100 }, {
    enabled,
    invalidateOn: ['changes.changed'],
  });
}

// ------------------------------------------------------------- the exports

export type ExportMethod = 'incidents.export' | 'handover.export';

/**
 * A rendered document, asked for only when a dialog is open and made anew
 * each time it is. One that was made a moment ago lacks the line that was
 * written since, and nobody could see that it does: so it goes when the
 * dialog closes, instead of being shown until the next one is there.
 */
export function useRendered(
  method: ExportMethod,
  params: Record<string, unknown> | null,
): UseQueryResult<Rendered, RpcError> {
  const queryClient = useQueryClient();
  const hash = hashKey(rpcQueryKey(method, params ?? undefined));
  useEffect(
    () => () => queryClient.removeQueries({ predicate: ({ queryHash }) => queryHash === hash }),
    [queryClient, hash],
  );
  return useRpc<Rendered>(method, params ?? undefined, { enabled: params !== null });
}

// ------------------------------------------------------------------ assistant

export function useAiStatus(enabled: boolean) {
  return useRpc<AiStatus>('ai.status', undefined, {
    enabled,
    invalidateOn: ['ai.providers.changed'],
  });
}

export interface TidyRequest {
  /** The prose to tidy. Nothing else of the handover is sent. */
  notes: string;
  /** What the period was, so the model can write about the right shift. */
  period: { since: number; until: number };
}

export interface TidyState {
  /** What the model has written so far. Empty until it starts. */
  text: string;
  running: boolean;
  error: RpcError | string | null;
  /** The chat it is happening in, so the dock can be opened on it. */
  chatId: string | null;
  ask: (request: TidyRequest) => void;
  discard: () => void;
}

/**
 * *Ask the assistant to tidy my notes.*
 *
 * The model is given **only the prose** — never the generated sections — and
 * what comes back is a *proposal*: it is shown tinted `--ai` beside the
 * original, and nothing replaces the notes until a person presses Use. That
 * is not politeness: `handover.save` regenerates every data section on the
 * server, so a model could not write a number into a handover even if it
 * tried, and this keeps the same rule over the one field it can write.
 *
 * `ai.send` answers at once and the turn arrives on `ai.event`, so this
 * follows that stream to the `done` event and then stops.
 */
export function useTidyNotes(): TidyState {
  const [text, setText] = useState('');
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<RpcError | string | null>(null);
  const [chatId, setChatId] = useState<string | null>(null);
  const turn = useRef<string | null>(null);

  useEffect(() => {
    if (!running || chatId === null) return;
    return subscribe<AiEventEnvelope>('ai.event', ({ payload }) => {
      if (payload.chat_id !== chatId) return;
      if (turn.current !== null && payload.turn_id !== turn.current) return;
      const event = payload.event;
      if (event.type === 'text') setText((before) => before + event.delta);
      else if (event.type === 'error') setError(event.message);
      else if (event.type === 'done') {
        setRunning(false);
        if (event.stop === 'refused') setError('The model declined to answer.');
      }
    });
  }, [running, chatId]);

  const ask = (request: TidyRequest) => {
    setText('');
    setError(null);
    setRunning(true);
    void (async () => {
      try {
        const chat = await rpc<Chat>('ai.chats.create', {});
        setChatId(chat.id);
        const started = await rpc<{ turn_id: string }>('ai.send', {
          chat_id: chat.id,
          text:
            'Tidy the wording of these shift-handover notes. Keep every fact, every ' +
            'device name and every number exactly as written; do not add anything, do ' +
            'not look anything up, and answer with the tidied notes only.\n\n' +
            `The shift ran from ${new Date(request.period.since).toISOString()} to ` +
            `${new Date(request.period.until).toISOString()}.\n\n` +
            request.notes,
          context: { page: '/ops/handover' },
        });
        turn.current = started.turn_id;
      } catch (failure) {
        setRunning(false);
        setError(failure as RpcError);
      }
    })();
  };

  return {
    text,
    running,
    error,
    chatId,
    ask,
    discard: () => {
      setText('');
      setError(null);
      setRunning(false);
    },
  };
}

export type { UseMutationResult };
