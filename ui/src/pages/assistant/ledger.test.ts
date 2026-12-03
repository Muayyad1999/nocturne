import { describe, expect, it } from 'vitest';
import type { AiStatus, AiToolInfo } from '@/api/types/ai';
import {
  LEDGER_WORDS,
  ledgerSwitchAvailable,
  ledgerTools,
  modelWords,
  offeredNow,
  offerLine,
  savedWords,
} from './ledger';

// `settings.set {section: "assistant", value: {isp_access: true}}`, as a
// running ISP edition answered it: the whole section, as stored.
const STORED_ON = {
  max_concurrent_turns: 3,
  confirm_reads: false,
  max_steps: 40,
  turn_timeout_s: 900,
  result_rows: 50,
  result_chars: 8000,
  autonomy: 'draft',
  system_prompt_extra: '',
  approval_timeout_s: 300,
  isp_access: true,
};

// `ai.status` from the engine's own test run: a local model nobody gave a window.
const STATUS = {
  configured: true,
  default: {
    id: 'x3l3twxn2lzbknkq',
    name: 'Scripted',
    kind: 'openai',
    base_url: 'http://127.0.0.1:33431/v1',
    model: 'scripted',
    effort: null,
    tool_mode: 'auto',
    context_window: null,
    max_output_tokens: null,
    is_default: true,
    enabled: true,
    created_at: 1795426983268,
    updated_at: 1795426983268,
    has_key: true,
  },
  autonomy: 'draft',
  redaction: true,
  tools: 10,
} as unknown as AiStatus;

// The three ledger entries exactly as `ai.tools` answered in the ISP edition
// with `isp_access` on, and two of the tools beside them.
const LEDGER: AiToolInfo[] = [
  { name: 'isp_overview', title: 'ISP figures', touches_device: false, methods: ['isp.summary'] },
  {
    name: 'isp_customers',
    title: 'ISP customers',
    touches_device: false,
    methods: ['isp.customers', 'isp.subscriptions', 'isp.arrears'],
  },
  { name: 'isp_invoices', title: 'ISP invoices', touches_device: false, methods: ['isp.invoices'] },
];
const OTHERS: AiToolInfo[] = [
  { name: 'list_devices', title: 'List devices', touches_device: false, methods: ['devices.list'] },
  { name: 'qos_status', title: 'QoS classes', touches_device: false, methods: ['monitor.qos', 'devices.get'] },
];

// `ai.tools` from a running free edition whose default model is a local
// OpenAI-compatible endpoint nobody gave a window: the engine assumes 16 000
// tokens and offers these ten, in this order.
const CORE: AiToolInfo[] = [
  { name: 'list_devices', title: 'List devices', touches_device: false, methods: ['devices.list'] },
  { name: 'get_device', title: 'Device details', touches_device: false, methods: ['devices.get', 'monitor.device'] },
  { name: 'run_commands', title: 'Run commands', touches_device: true, methods: ['devices.exec', 'devices.get'] },
  { name: 'get_config', title: 'Read configuration', touches_device: false, methods: ['config.latest'] },
  { name: 'search_configs', title: 'Search configurations', touches_device: false, methods: ['config.search'] },
  { name: 'list_alerts', title: 'Alerts', touches_device: false, methods: ['alerts.list', 'devices.get'] },
  { name: 'subnet_calc', title: 'Subnet calculator', touches_device: false, methods: ['tools.subnet'] },
  { name: 'ping', title: 'Ping', touches_device: false, methods: ['probe.ping', 'jobs.get'] },
  {
    name: 'propose_change',
    title: 'Propose a change',
    touches_device: true,
    methods: ['changes.create', 'changes.plan', 'changes.get', 'jobs.get'],
  },
  { name: 'get_change', title: 'Read a change', touches_device: false, methods: ['changes.get'] },
];

describe('the customer ledger switch', () => {
  it('is offered only by a build with the ledger and the settings to change it with', () => {
    expect(ledgerSwitchAvailable(undefined)).toBeUndefined();
    expect(ledgerSwitchAvailable(['settings.get', 'settings.set', 'ai.tools'])).toBe(false);
    expect(ledgerSwitchAvailable(['isp.summary', 'settings.get'])).toBe(false);
    expect(ledgerSwitchAvailable(['isp.summary', 'settings.get', 'settings.set'])).toBe(true);
  });

  it('counts as the ledger’s only the tools that reach an isp method', () => {
    expect(ledgerTools([...OTHERS, ...LEDGER]).map((tool) => tool.name)).toEqual([
      'isp_overview',
      'isp_customers',
      'isp_invoices',
    ]);
    expect(ledgerTools(OTHERS)).toEqual([]);
  });

  it('says what the engine offers, not what the switch was set to', () => {
    expect(offeredNow([...OTHERS, ...LEDGER], true, true)).toBe(
      'Offered to the default model now: ISP figures, ISP customers, ISP invoices.',
    );
    expect(offeredNow(OTHERS, false, true)).toBe('None of the ledger’s tools is offered to the model now.');
    // On, and the default model is given the core set and nothing more:
    // that is what a small window gets, and the line says so.
    expect(offeredNow(CORE, true, true)).toMatch(/^None of the ledger’s tools is offered to the default model now/);
    expect(offeredNow(CORE, true, true)).toContain('16 000 tokens or fewer');
  });

  it('gives a reason only when the list shows it', () => {
    // On, a list with more than the core set and none of the ledger's: the
    // window is not why, so no window is blamed.
    expect(offeredNow(OTHERS, true, true)).toBe(
      'None of the ledger’s tools is offered to the default model now, although the setting is on.',
    );
    expect(offeredNow([], true, true)).not.toContain('16 000');
    // With no model at all there is no default model to speak of.
    expect(offeredNow(CORE, true, false)).toBe(
      'No model is set up yet, and none of the ledger’s tools would be offered to one now, although the setting is on.',
    );
  });

  it('does not speak of a model before it is known whether there is one', () => {
    // `ai.status` has not answered, or could not be read.
    expect(offeredNow([...OTHERS, ...LEDGER], true, undefined)).toBe(
      'Offered now: ISP figures, ISP customers, ISP invoices.',
    );
    expect(offeredNow(OTHERS, true, undefined)).toBe(
      'None of the ledger’s tools is offered now, although the setting is on.',
    );
    // A list that is the core set and nothing more is a small model's: with
    // none at all the engine lists every tool, so that one says there is one.
    expect(offeredNow(CORE, true, undefined)).toContain('16 000 tokens or fewer');
    expect(offerLine({ tools: OTHERS, reading: false, on: true, configured: undefined })).not.toContain(
      'default model',
    );
  });

  it('does not speak of a default model when there is none', () => {
    expect(offeredNow([...OTHERS, ...LEDGER], true, false)).toBe(
      'No model is set up yet; one would be offered: ISP figures, ISP customers, ISP invoices.',
    );
    expect(offeredNow([...OTHERS, ...LEDGER], true, false)).not.toContain('default model');
  });

  it('says nothing about the offer while it or the setting is being read again', () => {
    const offer = { tools: CORE, on: true, configured: true };
    // Just switched on: the setting is back, the list is still from before.
    expect(offerLine({ ...offer, reading: true })).toBe('Reading which tools are offered…');
    expect(offerLine({ ...offer, reading: false })).toContain('16 000 tokens or fewer');
    expect(offerLine({ ...offer, tools: undefined, reading: false })).toBe(
      'Reading which tools are offered…',
    );
  });

  it('says a failed reading failed, even with an older list still held', () => {
    expect(
      offerLine({ tools: [...OTHERS, ...LEDGER], reading: false, error: 'The engine cannot be reached.', on: true, configured: true }),
    ).toBe('Which tools are offered could not be read: The engine cannot be reached.');
  });

  it('says it was saved only when the engine says it holds what was asked', () => {
    expect(savedWords(true, STORED_ON)).toEqual({
      saved: true,
      text: 'The assistant may read the customer ledger',
    });
    expect(savedWords(false, { ...STORED_ON, isp_access: false })).toEqual({
      saved: true,
      text: 'The assistant no longer reads the customer ledger',
    });
    // An answer that holds something else, or no such key, is not a yes.
    for (const answer of [{ ...STORED_ON, isp_access: false }, { ...STORED_ON, isp_access: 'true' }, {}, null, undefined]) {
      expect(savedWords(true, answer).saved).toBe(false);
    }
  });

  it('names the default model in the question, and does not say there is none before it is known', () => {
    expect(modelWords(STATUS)).toBe(
      'The default model now is Scripted (scripted, at http://127.0.0.1:33431/v1).',
    );
    expect(modelWords({ ...STATUS, configured: false, default: undefined })).toBe('No model is set up yet.');
    // Not answered yet, and a reading that failed, are two different things.
    expect(modelWords(undefined)).toBe('Which model that is has not been read yet.');
    expect(modelWords(undefined, true)).toBe('Which model that is could not be read.');
  });

  it('says that off sends nothing at all, and names what is never sent', () => {
    expect(LEDGER_WORDS.off).toContain('reads nothing from it');
    expect(LEDGER_WORDS.off).toContain('no total');
    for (const field of ['id', 'name', 'state', 'plan', 'balance']) {
      expect(LEDGER_WORDS.on).toContain(field);
    }
    for (const detail of [
      'phone numbers',
      'e-mail',
      'postal addresses',
      'account codes',
      'notes',
      'reasons typed',
      'audit trail',
    ]) {
      expect(LEDGER_WORDS.never).toContain(detail);
    }
  });
});
