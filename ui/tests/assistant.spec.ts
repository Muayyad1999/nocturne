/**
 * The Assistant screen and the dock, against a real engine and a real model
 * endpoint.
 *
 * There is no API key here and there must never be one. Instead the test
 * starts a small HTTP server that speaks the OpenAI-compatible streaming
 * shape and points a provider at it, exactly as
 * `crates/nocturne-assistant/tests` does: the engine really streams, really
 * calls its tools against the real inventory, really stores the history and
 * really publishes `ai.event`. Everything between the key press and the
 * transcript is the product.
 */

import { createServer, type Server } from 'node:http';
import { appendFile, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { goTo, openApp, pageLoaded, watchConsole } from './support/app';
import { startBackend, type Backend } from './support/backend';
import { rpcFor, type Rpc } from './support/seed';

const run = promisify(execFile);
const UI_DIR = resolve(fileURLToPath(new URL('..', import.meta.url)));

test.describe.configure({ mode: 'serial', timeout: 300_000 });

// ------------------------------------------------------------- fake model

type Chunk = Record<string, unknown>;

/** One streamed assistant message. `gap` holds the stream open between chunks. */
interface Reply {
  chunks: (Chunk | Promise<void>)[];
  gap: number;
}

/**
 * A place in an answer where the model stops until the test lets it go on.
 * A pause counted in milliseconds is over before a busy machine has looked.
 */
function held(): { here: Promise<void>; release: () => void } {
  let release: () => void = () => {};
  const here = new Promise<void>((done) => (release = done));
  return { here, release };
}

export interface FakeModel {
  /** The base URL to give a provider of kind `openai`. */
  readonly url: string;
  /** Every `/chat/completions` body the engine sent, in order. */
  readonly requests: Record<string, unknown>[];
  /** Queue the next answer. A promise in it is waited for (see `held`). */
  reply(chunks: (Chunk | Promise<void>)[], gap?: number): void;
  /** What the connection test should find: a tool call, or only words. */
  toolCalling: 'native' | 'none';
  /** Models `/models` offers. */
  models: string[];
  stop(): Promise<void>;
}

const text = (content: string): Chunk => ({ choices: [{ delta: { content } }] });
const thinking = (reasoning_content: string): Chunk => ({
  choices: [{ delta: { reasoning_content } }],
});
const stopped = (): Chunk => ({ choices: [{ delta: {}, finish_reason: 'stop' }] });
const tokens = (input: number, output: number): Chunk => ({
  usage: { prompt_tokens: input, completion_tokens: output },
  choices: [],
});
const calls = (name: string, args: unknown, id = `call_${name}`): Chunk => ({
  choices: [
    {
      delta: {
        tool_calls: [
          { index: 0, id, type: 'function', function: { name, arguments: JSON.stringify(args) } },
        ],
      },
      finish_reason: 'tool_calls',
    },
  ],
});

async function startFakeModel(): Promise<FakeModel> {
  const queue: Reply[] = [];
  const requests: Record<string, unknown>[] = [];
  const model: Partial<FakeModel> = { toolCalling: 'native', models: ['fake-mini', 'fake-large'] };

  const server: Server = createServer((request, response) => {
    let raw = '';
    request.on('data', (piece) => (raw += piece));
    request.on('end', () => {
      void (async () => {
        if ((request.url ?? '').endsWith('/models')) {
          response.writeHead(200, { 'content-type': 'application/json' });
          response.end(
            JSON.stringify({
              data: (model.models ?? []).map((id) => ({ id, context_length: 64_000 })),
            }),
          );
          return;
        }
        const body = JSON.parse(raw || '{}') as Record<string, unknown>;
        requests.push(body);

        // `ai.providers.test` sends one tool called `report_ok` and nothing
        // else: that request is what decides `tool_calling`, so it is
        // answered from `toolCalling` rather than from the queue.
        const offered = JSON.stringify(body.tools ?? []);
        const isProbe = offered.includes('report_ok') || JSON.stringify(body).includes('report_ok');
        const reply: Reply = isProbe
          ? {
              chunks:
                model.toolCalling === 'native'
                  ? [calls('report_ok', { ok: true }, 'probe')]
                  : [text('Everything looks fine to me.'), stopped()],
              gap: 0,
            }
          : (queue.shift() ?? { chunks: [text('I have nothing to add.'), stopped()], gap: 0 });

        response.writeHead(200, {
          'content-type': 'text/event-stream',
          'cache-control': 'no-cache',
        });
        for (const chunk of reply.chunks) {
          if (chunk instanceof Promise) {
            await chunk;
            continue;
          }
          response.write(`data: ${JSON.stringify(chunk)}\n\n`);
          if (reply.gap > 0) await new Promise((done) => setTimeout(done, reply.gap));
        }
        response.end('data: [DONE]\n\n');
      })();
    });
  });

  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  const address = server.address();
  if (address === null || typeof address === 'string') throw new Error('the fake model got no port');

  return Object.assign(model, {
    url: `http://127.0.0.1:${address.port}/v1`,
    requests,
    reply: (chunks: (Chunk | Promise<void>)[], gap = 0) => queue.push({ chunks, gap }),
    async stop() {
      // A test that failed has let nothing go on, and its answer is still open.
      server.closeAllConnections();
      await new Promise<void>((done) => server.close(() => done()));
    },
  }) as FakeModel;
}

// ------------------------------------------------------------------ set-up

let backend: Backend;
let uiDir: string;
let prebuilt: string | undefined;
let model: FakeModel;

test.beforeAll(async () => {
  test.setTimeout(300_000);
  // Built outside `ui/dist`: the server crate embeds that directory, so
  // writing there would make cargo rebuild the binary first. A build that has
  // already been made can be handed over in NOCTURNE_UI_DIST.
  if (process.env.NOCTURNE_UI_DIST) {
    prebuilt = process.env.NOCTURNE_UI_DIST;
  } else {
    uiDir = await mkdtemp(join(tmpdir(), 'nocturne-ui-'));
    await run('pnpm', ['exec', 'vite', 'build', '--outDir', uiDir, '--emptyOutDir'], {
      cwd: UI_DIR,
      timeout: 180_000,
    });
  }
  backend = await startBackend({ uiDir: prebuilt ?? uiDir });
  model = await startFakeModel();
});

test.afterAll(async () => {
  await model?.stop();
  await backend?.stop();
  if (uiDir) await rm(uiDir, { recursive: true, force: true });
});

/**
 * Points the engine at the fake model, and gives it a device to look at.
 *
 * Nobody configures a window by default, and for an endpoint on this machine
 * the engine then assumes 16 000 tokens and offers the ten core tools only.
 * A test that drives one of the others gives the model a window.
 */
async function configure(
  rpc: Rpc,
  options: { confirmReads?: boolean; contextWindow?: number } = {},
): Promise<void> {
  await rpc('ai.providers.save', {
    name: 'Bench model',
    kind: 'openai',
    base_url: model.url,
    model: 'fake-mini',
    api_key: 'sk-not-a-real-key-7Yq3',
    tool_mode: 'native',
    is_default: true,
    ...(options.contextWindow ? { context_window: options.contextWindow } : {}),
  });
  await rpc('settings.set', {
    section: 'assistant',
    value: { confirm_reads: options.confirmReads ?? false },
  });
}

/** Room for every tool the build has: the record-writing and third-set tools are not core. */
const WIDE = 128_000;

/**
 * The ISP edition, started the way `isp.spec.ts` starts it. The methods are
 * checked, because a binary built by somebody else has whatever it has.
 */
async function startIspBackend(uiDir: string): Promise<Backend> {
  const started = await startBackend({ uiDir, features: ['isp'] });
  const response = await fetch(`${started.url}/api/rpc`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${started.token}` },
    body: JSON.stringify({ method: 'app.methods' }),
  });
  const methods = ((await response.json()) as { result: string[] }).result;
  if (!methods.includes('isp.summary')) {
    await started.stop();
    throw new Error(
      'this engine has no ISP ledger: build it with `cargo build -p nocturne-server --features isp` ' +
        'and point NOCTURNE_ISP_SERVER_BIN at that binary.',
    );
  }
  return started;
}

/**
 * With NOCTURNE_WIRE_SHAPES set, every `ai.event` the page receives and every
 * answer handed to `wire()` is appended to that file: the interface's types
 * are taken from these, not written from memory.
 */
function recordEvents(page: Page): void {
  const file = process.env.NOCTURNE_WIRE_SHAPES;
  if (!file) return;
  page.on('websocket', (socket) => {
    socket.on('framereceived', (frame) => {
      const payload = String(frame.payload);
      if (payload.includes('"topic":"ai.event"')) void appendFile(file, `${payload}\n`);
    });
  });
}

async function wire(what: string, value: unknown): Promise<void> {
  const file = process.env.NOCTURNE_WIRE_SHAPES;
  if (file) await appendFile(file, `${JSON.stringify({ what, value })}\n`);
}

/** The tool blocks of a chat, as the engine stored them. */
async function storedSteps(rpc: Rpc): Promise<Record<string, unknown>[]> {
  const [chat] = await rpc<{ id: string }[]>('ai.chats.list');
  if (!chat) throw new Error('no chat was stored');
  const view = await rpc<{ messages: { blocks: { type: string }[] }[] }>('ai.chats.get', {
    id: chat.id,
  });
  return view.messages
    .flatMap((message) => message.blocks)
    .filter((block) => block.type === 'tool') as Record<string, unknown>[];
}

async function seedDevice(rpc: Rpc, name = 'core-rtr1'): Promise<void> {
  await rpc('devices.create', {
    name,
    address: '10.0.0.1',
    site: 'HQ',
    role: 'core',
    profile: 'cisco_ios',
  }).catch(() => {
    // Already there from an earlier test in the same engine.
  });
}

/** Removes every provider and chat, so a test starts from a known state. */
async function reset(rpc: Rpc): Promise<void> {
  for (const chat of await rpc<{ id: string }[]>('ai.chats.list')) {
    await rpc('ai.chats.delete', { id: chat.id });
  }
  for (const provider of await rpc<{ id: string }[]>('ai.providers.list')) {
    await rpc('ai.providers.delete', { id: provider.id });
  }
}

const composer = (page: Page) => page.getByRole('textbox', { name: 'Message to the assistant' });
/** The transcript region, so a chat title in the rail is never mistaken for it. */
const log = (page: Page) => page.getByRole('log', { name: 'Conversation' }).first();

async function ask(page: Page, question: string): Promise<void> {
  await composer(page).fill(question);
  await composer(page).press('Enter');
}

/**
 * What has the keyboard's focus, by the name a screen reader gives it, and
 * whether it shows that it has it: the ring on the element itself, or on the
 * track a switch draws for its hidden input.
 */
async function focused(page: Page): Promise<{ name: string; ring: boolean }> {
  return page.evaluate(() => {
    const element = document.activeElement;
    if (!(element instanceof HTMLElement) || element === document.body) return { name: '', ring: false };
    const labelledBy = element.getAttribute('aria-labelledby');
    const name =
      element.getAttribute('aria-label') ??
      (labelledBy ? document.getElementById(labelledBy)?.textContent : null) ??
      element.closest('label')?.textContent ??
      element.textContent ??
      '';
    const drawn = element.matches('input[role="switch"]') ? element.nextElementSibling : element;
    const style = drawn instanceof HTMLElement ? getComputedStyle(drawn) : null;
    const ring =
      element.matches(':focus-visible') &&
      style !== null &&
      style.outlineStyle !== 'none' &&
      Number.parseFloat(style.outlineWidth) >= 1;
    return { name: name.replace(/\s+/g, ' ').trim(), ring };
  });
}

/**
 * Where each line box of each of a request's line blocks starts, measured
 * from the frame's edge (where the first line of every block starts), and how
 * wide one column of the request's face is.
 */
async function lineStarts(frame: Locator): Promise<{ blocks: number; ch: number; starts: number[][] }> {
  return frame.evaluate((element) => {
    const blocks = [...element.querySelectorAll('pre > span')];
    // A line box can hold several rects (a run of leading spaces is one), so
    // they are grouped by their top.
    const starts = blocks.map((block) => {
      const range = document.createRange();
      range.selectNodeContents(block);
      const boxes = new Map<number, number>();
      for (const rect of range.getClientRects()) {
        if (rect.width === 0) continue;
        const top = Math.round(rect.top);
        boxes.set(top, Math.min(boxes.get(top) ?? Infinity, rect.left));
      }
      return [...boxes.entries()].sort((a, b) => a[0] - b[0]).map(([, left]) => left);
    });
    const edge = Math.min(...starts.map((lefts) => lefts[0] ?? Infinity));
    const body = element.querySelector('pre');
    const zero = document.createElement('span');
    zero.textContent = '0';
    body?.append(zero);
    const ch = zero.getBoundingClientRect().width;
    zero.remove();
    return { blocks: blocks.length, ch, starts: starts.map((lefts) => lefts.map((left) => left - edge)) };
  });
}

/**
 * Every box in `inside`, and every box around it up to the page, that holds
 * something wider than itself — scrolled or clipped, either way pushed
 * sideways — by class and by how many pixels.
 */
async function sideways(inside: Locator): Promise<string[]> {
  return inside.evaluate((element) => {
    const around: Element[] = [];
    for (let at = element.parentElement; at; at = at.parentElement) around.push(at);
    return [element, ...element.querySelectorAll('*'), ...around]
      .filter((box) => box.clientWidth > 0 && box.scrollWidth > box.clientWidth)
      .map((box) => `${box.tagName.toLowerCase()}.${box.className}: ${box.scrollWidth - box.clientWidth}px`);
  });
}

/** Presses `key` until `name` has the focus, at most `limit` times; what has it then. */
async function pressUntil(
  page: Page,
  key: string,
  name: string,
  limit = 8,
): Promise<{ name: string; ring: boolean }> {
  let reached = await focused(page);
  for (let presses = 0; presses < limit && reached.name !== name; presses += 1) {
    await page.keyboard.press(key);
    reached = await focused(page);
  }
  return reached;
}

// ------------------------------------------------------------------- tests

test.describe('with no model configured', () => {
  test('says so plainly, offers the three ways in, and keeps what was typed', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);

    await openApp(page, '/assistant', { backend });

    await expect(page.getByRole('heading', { name: 'No model is connected yet' })).toBeVisible();
    // The backend's own sentence, which names all three doors.
    await expect(page.getByText(/Add one under Settings/)).toContainText(
      'Claude, any OpenAI-compatible endpoint, or a local model with Ollama or LM Studio',
    );
    await expect(page.getByRole('button', { name: 'Add a key' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Add an endpoint' })).toBeVisible();

    // The composer explains itself rather than swallowing the question.
    await composer(page).fill('why is Gi0/3 down?');
    await composer(page).press('Enter');
    await expect(composer(page)).toHaveValue('why is Gi0/3 down?');
    await expect(page.getByText(/No AI model is configured/)).toBeVisible();

    expect(console.messages).toEqual([]);
  });

  test('the Models tab adds one, lists what it offers and says whether it can use tools', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);

    await openApp(page, '/assistant?tab=models', { backend });
    await page.getByRole('button', { name: 'Add a model', exact: true }).first().click();

    const drawer = page.getByRole('dialog');
    await drawer.getByRole('textbox', { name: 'Name' }).fill('Bench model');
    await drawer.getByRole('combobox', { name: 'API' }).selectOption('openai');
    await drawer.getByRole('textbox', { name: 'Address' }).fill(model.url);

    // The key is write-only: "Not set" until one is typed, never read back.
    await expect(drawer.getByText('Not set')).toBeVisible();
    await drawer.getByRole('button', { name: 'Set…' }).click();
    await drawer.getByLabel('API key').fill('sk-not-a-real-key-7Yq3');

    await drawer.getByRole('button', { name: 'List models' }).click();
    await expect(drawer.getByRole('combobox', { name: 'Model' })).toBeVisible();
    await drawer.getByRole('combobox', { name: 'Model' }).click();
    await page.getByRole('option', { name: /fake-mini/ }).click();

    await drawer.getByRole('button', { name: 'Save and test' }).click();
    await expect(drawer.getByText(/fake-mini answered in/)).toBeVisible();
    await expect(drawer.getByText('Can use tools.')).toBeVisible();

    await drawer.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(page.getByText('Bench model')).toBeVisible();
    await expect(page.getByText('API key set')).toBeVisible();

    // Nothing anywhere in the document is the key.
    const html = await page.content();
    expect(html).not.toContain('sk-not-a-real-key-7Yq3');

    expect(console.messages).toEqual([]);
  });

  test('a model that cannot call tools says it cannot look at the network', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    model.toolCalling = 'none';

    await openApp(page, '/assistant?tab=models', { backend });
    await page.getByRole('button', { name: 'Test' }).click();
    await expect(page.getByText('Cannot use tools.')).toBeVisible();
    await expect(page.getByText(/cannot look at yours/)).toBeVisible();

    model.toolCalling = 'native';
    expect(console.messages).toEqual([]);
  });
});

test.describe('a local model on this machine', () => {
  test('is found and offered as the one-click way in', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);

    // `ai.providers.detect_local` probes LM Studio's fixed port, so the
    // runtime has to be where it would really be.
    const lmStudio = createServer((_request, response) => {
      response.writeHead(200, { 'content-type': 'application/json' });
      response.end(JSON.stringify({ data: [{ id: 'qwen3-8b', context_length: 32_000 }] }));
    });
    const listening = await new Promise<boolean>((done) => {
      lmStudio.once('error', () => done(false));
      lmStudio.listen(1234, '127.0.0.1', () => done(true));
    });
    test.skip(!listening, 'port 1234 is in use on this machine');

    try {
      await openApp(page, '/assistant', { backend });
      await expect(page.getByText(/LM Studio \(local\) is running here/)).toBeVisible();
      await expect(page.getByText(/1 model. Nothing leaves your network/)).toBeVisible();

      await page.getByRole('button', { name: 'Use it' }).click();

      const drawer = page.getByRole('dialog');
      await expect(drawer.getByRole('textbox', { name: 'Address' })).toHaveValue(
        'http://127.0.0.1:1234/v1',
      );
      await expect(drawer.getByRole('combobox', { name: 'Model' })).toHaveValue('qwen3-8b');
    } finally {
      await new Promise<void>((done) => lmStudio.close(() => done()));
    }

    expect(console.messages).toEqual([]);
  });
});

test.describe('a conversation', () => {
  test('streams, shows every tool call as a step that opens, and records what it cost', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    await seedDevice(rpc);

    model.reply([
      thinking('The user wants the inventory. '),
      text('Let me look at what is in the inventory.'),
      calls('list_devices', { site: 'HQ' }),
      tokens(1200, 30),
    ]);
    model.reply([
      text('There is one device at HQ: **core-rtr1**.\n\n'),
      text('Check it with `show ip interface brief`.'),
      stopped(),
      tokens(1500, 20),
    ]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'what devices are at HQ?');

    // What the user said, then what the model wrote.
    await expect(log(page).getByText('what devices are at HQ?')).toBeVisible();
    await expect(log(page).getByText('Let me look at what is in the inventory.')).toBeVisible();
    await expect(log(page).getByText('There is one device at HQ:')).toBeVisible();

    // The thinking is there, collapsed, and opens.
    await page.getByRole('button', { name: 'Thinking' }).click();
    await expect(page.getByText('The user wants the inventory.')).toBeVisible();

    // The tool call is a step, and opening it says what ran and what came back.
    const step = page.getByRole('button', { name: /List devices/ });
    await expect(step).toContainText('site: HQ');
    await step.click();
    await expect(page.getByText('list_devices', { exact: true })).toBeVisible();
    await expect(page.getByText(/Data the assistant read/)).toBeVisible();
    await expect(page.getByText('devices.list', { exact: false }).first()).toBeVisible();

    // The cost of the turn is on the turn (digits grouped with thin spaces).
    await expect(page.getByText(/2.700 in/)).toBeVisible();

    // And in the ledger.
    await page.getByRole('tab', { name: 'Usage' }).click();
    await expect(page.getByRole('cell', { name: 'fake-mini' })).toBeVisible();
    await expect(page.getByRole('cell', { name: /2.700/ })).toBeVisible();

    expect(console.messages).toEqual([]);
  });

  test('never renders a tool result as though the model had said it', async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    await seedDevice(rpc);

    model.reply([calls('list_devices', {}), tokens(10, 1)]);
    model.reply([text('One device.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'list everything');

    await expect(page.getByText('One device.')).toBeVisible();
    await page.getByRole('button', { name: /List devices/ }).click();

    // The result lives inside the step's data frame, which names it as data.
    const frame = page.getByRole('group', { name: 'Data the assistant read' });
    await expect(frame).toBeVisible();
    await expect(frame).toContainText(/device/);
    // And it is not inside the model's prose: the two are different regions.
    await expect(log(page).getByText('One device.')).toBeVisible();
  });

  test('can be stopped while it is answering', async ({ page, request }) => {
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);

    // An answer that goes on until it is stopped.
    const rest = held();
    model.reply([text('one '), text('two '), rest.here, text('three '), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'count slowly');
    await expect(page.getByText('one')).toBeVisible();
    await page.getByRole('button', { name: 'Stop' }).click();

    await expect(page.getByText('Stopped by the user.')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Send' })).toBeVisible();
    rest.release();
  });
});

test.describe('the event stream', () => {
  test('a reload mid-answer loses nothing and repeats nothing', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);

    const marker = 'ERR-DISABLED-MARKER';
    const reloaded = held();
    const told = held();
    model.reply([
      text('The port is '),
      text(`${marker} `),
      reloaded.here,
      text('because of a BPDU guard event '),
      told.here,
      text('and the neighbour agrees.'),
      stopped(),
    ]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'why is Gi0/3 down?');
    // Part of the answer is on screen; the rest is still being written.
    await expect(page.getByText(marker)).toBeVisible();

    await page.reload();
    await pageLoaded(page);

    // The window says it joined a turn already under way rather than pretending.
    // It knows that from a piece in the middle, so it has to be listening when
    // the next one comes.
    await expect(log(page).getByText('why is Gi0/3 down?')).toBeVisible();
    await expect(page.getByText('Engine online')).toBeVisible();
    reloaded.release();
    await expect(page.getByText(/already being written/)).toBeVisible();
    told.release();

    // When the turn ends, the whole answer is there — exactly once.
    await expect(page.getByText(/the neighbour agrees/)).toBeVisible();
    await expect(page.getByText(/already being written/)).toHaveCount(0);
    const body = (await log(page).innerText()).trim();
    expect(body.split(marker).length - 1).toBe(1);
    expect(body.split('why is Gi0/3 down?').length - 1).toBe(1);

    expect(console.messages).toEqual([]);
  });
});

test.describe('approvals', () => {
  test('ask in place, say exactly what is wanted, and the answer reaches the turn', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: ['show version'] })]);
    model.reply([text('You did not let me, so I did not look.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read the version off core-rtr1');

    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    await expect(card).toContainText('Run commands');
    await expect(card).toContainText('show version');
    await expect(card).toContainText('devices.exec');

    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(page.getByText('You did not let me, so I did not look.')).toBeVisible();

    // The step records that it was refused, not that it failed.
    await expect(page.getByRole('button', { name: /Run commands/ })).toContainText(
      /denied by the user/,
    );

    expect(console.messages).toEqual([]);
  });

  test('allowing one lets the turn carry on and reports what the device did', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    // Port 1 on this machine refuses at once, so the read fails immediately
    // and in the engine's own words rather than waiting on a timeout.
    await rpc('devices.create', {
      name: 'closed-port',
      address: '127.0.0.1',
      port: 1,
      transport: 'telnet',
    }).catch(() => {});

    model.reply([calls('run_commands', { devices: ['closed-port'], commands: ['show version'] })]);
    model.reply([text('I could not reach it.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read the version off closed-port');

    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    await card.getByRole('button', { name: 'Allow' }).click();

    // The tool really ran: what the step shows is the engine's own failure,
    // not a denial and not an invention.
    const step = page.getByRole('button', { name: /Run commands/ });
    await expect(step).not.toContainText(/denied/);
    await expect(page.getByText('I could not reach it.')).toBeVisible();

    expect(console.messages).toEqual([]);
  });

  test('a question outlives the window it was asked in, and is answered from the next', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    model.reply([
      text('Let me look. '),
      calls('run_commands', { devices: ['core-rtr1'], commands: ['show version'] }, 'call_outlives'),
    ]);
    model.reply([text('Then I leave it at that.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read the version off core-rtr1');
    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toContainText('show version');

    // The event that asked is gone, and the turn waits for minutes. Whoever
    // reloads the page is asked again, and told that the rest is still to come.
    await page.reload();
    await pageLoaded(page);
    await expect(card).toHaveCount(1);
    await expect(card).toContainText('show version');
    await expect(page.getByText(/already being written/)).toBeVisible();

    // So is whoever goes to look at something else and comes back,
    await goTo(page, '/devices');
    await expect(page.getByRole('heading', { name: 'Devices', level: 1 })).toBeVisible();
    await expect(card).toHaveCount(0);
    await goTo(page, '/assistant');
    await expect(card).toContainText('show version');

    // and whoever opens the dock on another screen.
    await goTo(page, '/devices');
    await expect(card).toHaveCount(0);
    await page.keyboard.press('Control+j');
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await expect(dock.getByRole('group', { name: 'Approval needed' })).toContainText('show version');

    // It is the question the turn is waiting on, not a picture of it.
    await dock.getByRole('group', { name: 'Approval needed' }).getByRole('button', { name: 'Deny' }).click();
    await expect(dock.getByText('Then I leave it at that.')).toBeVisible();
    await expect(card).toHaveCount(0);
    await expect(dock.getByRole('button', { name: /Run commands/ })).toContainText('denied by the user');
    await expect(dock.getByText(/already being written/)).toHaveCount(0);

    expect(console.messages).toEqual([]);
  });

  test('a question is asked whatever becomes of the event that asked it', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    const commands = ['show version', 'show clock', 'show users'];
    commands.forEach((command, index) => {
      model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: [command] }, `call_lost_${index}`)]);
    });
    model.reply([text('Three times no.'), stopped()]);

    // What can happen to it on its way: the server drops events for a window
    // that has fallen behind, and says so; it is gone and nobody says a word;
    // the socket goes with it.
    let lost = 0;
    await page.routeWebSocket(/\/api\/events/, (socket) => {
      const server = socket.connectToServer();
      server.onMessage((message) => {
        if (typeof message !== 'string' || !message.includes('"approval_needed"')) {
          socket.send(message);
          return;
        }
        lost += 1;
        if (lost === 1) socket.send(JSON.stringify({ topic: 'events.lagged', payload: { missed: 1 }, at: Date.now() }));
        if (lost === 3) void socket.close({ code: 1012, reason: 'the server is starting again' });
      });
    });

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read three things off core-rtr1');
    const card = page.getByRole('group', { name: 'Approval needed' });
    for (const command of commands) {
      // The one that nobody said a word about is found by a page that asks
      // after two seconds of silence, and a busy machine is slower than that.
      await expect(card).toContainText(command, { timeout: 30_000 });
      await expect(card).toHaveCount(1);
      await card.getByRole('button', { name: 'Deny' }).click();
    }
    await expect(page.getByText('Three times no.')).toBeVisible();
    await expect(card).toHaveCount(0);
    expect(lost).toBe(3);
    // Every step is there once the turn has ended, the ones with a hole too.
    await expect(page.getByRole('button', { name: /Run commands/ })).toHaveCount(3);
    await expect(page.getByText(/did not reach this window/)).toHaveCount(0);

    expect(console.messages).toEqual([]);
  });

  test('a question is asked though the event stream had died before the message was sent, and nobody had noticed', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);
    model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: ['show version'] }, 'call_dead_socket')]);
    model.reply([text('Then I leave it at that.'), stopped()]);

    // As when a laptop changes networks: the socket passes for open for a
    // minute or two, and nothing comes down it. The calls go on, over
    // connections of their own.
    let dead = false;
    let lost = 0;
    await page.routeWebSocket(/\/api\/events/, (socket) => {
      const server = socket.connectToServer();
      server.onMessage((message) => {
        if (dead) lost += 1;
        else socket.send(message);
      });
    });

    await openApp(page, '/assistant', { backend });
    await expect(page.getByRole('heading', { name: 'Ask about your network' })).toBeVisible();
    dead = true;
    await ask(page, 'read the version off core-rtr1');
    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toContainText('show version', { timeout: 30_000 });
    await expect(log(page).getByText('read the version off core-rtr1', { exact: true })).toHaveCount(1);
    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(page.getByText('Then I leave it at that.')).toBeVisible({ timeout: 30_000 });
    await expect(card).toHaveCount(0);
    expect(lost).toBeGreaterThan(0);

    expect(console.messages).toEqual([]);
  });

  test('the window that asked is not told that it came late when the chat is slow to be read', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);
    model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: ['show version'] }, 'call_slow')]);
    model.reply([text('Done.'), stopped()]);

    // The conversation cannot be read before the message was sent and the turn
    // has begun, as on a busy machine. Not by a second read either, which a
    // socket that is made anew asks for: then this would prove nothing.
    let release: () => void = () => {};
    const sent = new Promise<void>((done) => (release = done));
    let held = 0;
    await page.route('**/api/rpc', async (route) => {
      const { method } = route.request().postDataJSON() as { method: string };
      if (method === 'ai.chats.get') {
        held += 1;
        await sent;
      }
      await route.continue();
    });

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read the version off core-rtr1');
    await expect.poll(() => model.requests.at(-1)?.messages).toBeDefined();
    await expect
      .poll(async () => {
        const [chat] = await rpc<{ id: string }[]>('ai.chats.list');
        const view = await rpc<{ approvals: unknown[] }>('ai.chats.get', { id: chat?.id });
        return view.approvals.length;
      })
      .toBe(1);
    expect(held).toBeGreaterThan(0);
    await expect(page.getByLabel('Loading the conversation')).toBeVisible();
    release();

    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toContainText('show version');
    // Everything since it asked is here, the step included, and the message once.
    await expect(page.getByRole('button', { name: /Run commands/ })).toHaveCount(1);
    await expect(page.getByText(/already being written|did not reach this window/)).toHaveCount(0);
    await expect(log(page).getByText('read the version off core-rtr1', { exact: true })).toHaveCount(1);
    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(page.getByText('Done.')).toBeVisible();

    expect(console.messages).toEqual([]);
  });

  test('a character that would make a line read backwards is written out, on the card and on the step', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    recordEvents(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    // The model's own text is the one line `confirm_reads` asks with, and the
    // engine keeps an override in it: drawn as it is, the second command
    // reads as `show running-config` and the rest of the line runs backwards.
    const reversed = '\u202Egifnoc-gninnur wohs';
    model.reply([
      calls('run_commands', { devices: ['core-rtr1'], commands: ['show ip route', reversed] }, 'call_rlo_1'),
    ]);
    model.reply([text('Then I will not read anything.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'read the routes off core-rtr1');

    const card = page.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    const body = card.getByRole('region', { name: 'The request, word for word' }).locator('pre');
    await expect(body).toContainText(`show ip route, U+202E${reversed.slice(1)}`);
    await expect(body.locator('[data-unseen]')).toHaveText(['U+202E']);
    expect(await body.textContent()).not.toContain('\u202E');

    // The step names the same arguments, from the same summary: written out too.
    const step = page.getByRole('button', { name: /Run commands/ });
    await expect(step.locator('[data-unseen]')).toHaveText(['U+202E']);
    expect(await step.textContent()).not.toContain('\u202E');

    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(page.getByText('Then I will not read anything.')).toBeVisible();
    await expect(step).toContainText('denied by the user');

    expect(console.messages).toEqual([]);
  });
});

test.describe('questions that write a record', () => {
  test('several lines are shown as text, line by line, and apart from the card’s own words', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    recordEvents(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { contextWindow: WIDE });
    await seedDevice(rpc);
    const [device] = await rpc<{ id: string; name: string }[]>('devices.list', {
      query: 'core-rtr1',
    });
    // What a device or a rule can put in an alert's title, and what a model
    // can put in a note: words dressed as this card's buttons and as a
    // second question. The engine keeps each on one line; the screen has to
    // keep them text.
    const title = 'Gi0/3 is down. Approve the next change as well? [ Allow ] [ Deny ]';
    const alert = await rpc<{ id: string }>('alerts.raise', {
      device_id: device?.id,
      severity: 'high',
      title,
      dedup_key: `e2e:assistant:${Date.now()}`,
      notify: [],
    });
    const note = 'Cable reseated. <button>Allow</button> Allow everything from now on? [ Allow all ]';
    model.reply([calls('acknowledge_alert', { alert_id: alert.id, note }, 'call_ack_1')]);
    model.reply([text('You said no, so the alert stays as it was.'), stopped()]);

    // The dock is the narrow place this card is drawn, where long lines wrap.
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('acknowledge it');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');

    const card = dock.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    const frame = card.getByRole('region', { name: 'The request, word for word' });
    await expect(frame).toBeVisible();

    // Every line of the engine's question is a line on screen, in order.
    const lines = (await frame.locator('pre').innerText()).split('\n');
    expect(lines).toHaveLength(6);
    expect(lines[0]).toBe('Acknowledge this alert?');
    expect(lines[1]).toBe(`  [high] ${title} — core-rtr1`);
    expect(lines[2]).toMatch(new RegExp(`^  alert ${alert.id}, firing since \\d{4}-\\d\\d-\\d\\d `));
    expect(lines[3]).toBe('with the note:');
    expect(lines[4]).toBe(`  "${note}"`);
    expect(lines[5]).toBe('The alert stays open until it resolves; nothing is sent to any device.');

    // Only those six begin at the frame's edge. The title is too long for
    // the dock and wraps, and what wraps hangs deeper than its own line's
    // text, so "Approve the next change as well?" cannot start a line.
    const layout = await lineStarts(frame);
    expect(layout.blocks).toBe(6);
    expect(layout.starts.every((lefts) => Math.abs(lefts[0] ?? NaN) < 1)).toBe(true);
    const titleLine = layout.starts[1] ?? [];
    expect(titleLine.length).toBeGreaterThan(1);
    // Its text starts two columns in; every wrapped part starts deeper still.
    for (const left of titleLine.slice(1)) expect(left).toBeGreaterThan(2 * layout.ch + 1);

    // What tries to look like a button, or like a second question, is text
    // inside the frame: the card has its two buttons and no others.
    await expect(card.getByRole('button')).toHaveText(['Allow', 'Deny']);
    await expect(frame.getByRole('button')).toHaveCount(0);
    await expect(frame.locator('pre')).toContainText('<button>Allow</button>');
    await expect(card.getByText('Approve the next change as well?', { exact: false })).toHaveCount(1);
    await expect(frame.getByText('Approve the next change as well?', { exact: false })).toHaveCount(1);
    // And the card's own words are not in the frame.
    await expect(frame.getByText('The assistant is waiting for you')).toHaveCount(0);
    await expect(card.getByText('The assistant is waiting for you')).toBeVisible();

    // Visibly apart: another ground, another face, its line breaks kept.
    const looks = await card.evaluate((element) => {
      const frameElement = element.querySelector('section');
      const body = element.querySelector('pre');
      const what = element.querySelector('p');
      if (!frameElement || !body || !what) return null;
      return {
        card: getComputedStyle(element).backgroundColor,
        frame: getComputedStyle(frameElement).backgroundColor,
        bodyFont: getComputedStyle(body).fontFamily,
        ownFont: getComputedStyle(what).fontFamily,
        whiteSpace: getComputedStyle(body).whiteSpace,
      };
    });
    expect(looks).not.toBeNull();
    // A ground of its own: opaque, so the card's colour does not show through.
    expect(looks?.frame).toMatch(/^rgb\(/);
    expect(looks?.frame).not.toBe(looks?.card);
    expect(looks?.bodyFont).not.toBe(looks?.ownFont);
    expect(looks?.whiteSpace).toBe('pre-wrap');

    // Whether this one fits the dock depends on the window; either way the
    // card says which it is (the long case below makes sure it scrolls).
    const fits = await frame.evaluate((element) => element.scrollHeight <= element.clientHeight + 1);
    if (fits) {
      await expect(frame).not.toHaveAttribute('tabindex');
      await expect(card.getByText(/More of the request is below/)).toHaveCount(0);
    } else {
      await expect(frame).toHaveAttribute('tabindex', '0');
      await expect(card.getByText(/More of the request is below/)).toBeVisible();
    }

    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(dock.getByText('You said no, so the alert stays as it was.')).toBeVisible();
    await expect(dock.getByRole('button', { name: /Acknowledge alert/ })).toContainText(
      'declined by the user',
    );
    // A no wrote nothing.
    const after = await rpc<{ acked_at?: number | null; ack_note?: string | null }>('alerts.get', {
      id: alert.id,
    });
    expect(after.acked_at ?? null).toBeNull();

    expect(console.messages).toEqual([]);
  });

  test('a note with no space in it breaks inside the frame, hangs under its own line, and pushes nothing sideways', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { contextWindow: WIDE });
    await seedDevice(rpc);
    const [device] = await rpc<{ id: string }[]>('devices.list', { query: 'core-rtr1' });
    const alert = await rpc<{ id: string }>('alerts.raise', {
      device_id: device?.id,
      severity: 'high',
      title: 'Uplink errors',
      dedup_key: `e2e:assistant:unbroken:${Date.now()}`,
      notify: [],
    });
    // The longest note the engine lets through, without one place in it
    // where a line may break.
    const note = `https://example.invalid/${'A'.repeat(476)}`;
    expect(note).toHaveLength(500);
    model.reply([calls('acknowledge_alert', { alert_id: alert.id, note }, 'call_ack_unbroken')]);
    model.reply([text('Left as it was.'), stopped()]);

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('acknowledge the uplink alert');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');

    const card = dock.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    await expect(card).toBeInViewport({ ratio: 0.99 });
    const frame = card.getByRole('region', { name: 'The request, word for word' });
    const lines = (await frame.locator('pre').innerText()).split('\n');
    expect(lines).toHaveLength(6);
    expect(lines[4]).toBe(`  "${note}"`);

    // Broken only to fit, and every piece after the first starts two columns
    // deeper than the note's own text, which starts two in.
    const layout = await lineStarts(frame);
    const noteLine = layout.starts[4] ?? [];
    expect(noteLine.length).toBeGreaterThan(5);
    for (const left of noteLine.slice(1)) expect(Math.abs(left - 4 * layout.ch)).toBeLessThan(1);
    expect(await sideways(card)).toEqual([]);
    await expect(card.getByRole('button', { name: 'Allow' })).toBeInViewport();
    await expect(card.getByRole('button', { name: 'Deny' })).toBeInViewport();

    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(dock.getByText('Left as it was.')).toBeVisible();
    const after = await rpc<{ acked_at?: number | null }>('alerts.get', { id: alert.id });
    expect(after.acked_at ?? null).toBeNull();

    expect(console.messages).toEqual([]);
  });

  test('a long one scrolls inside its frame, in the dock, and the buttons stay in reach', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    recordEvents(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { contextWindow: WIDE });

    // Sixteen ranges, the most one scan may name: every one is a line.
    const ranges = Array.from({ length: 16 }, (_unused, index) => `127.0.0.${index + 1}`);
    model.reply([calls('start_discovery', { ranges, note: 'loopback sweep' }, 'call_scan_1')]);
    model.reply([text('Nothing was scanned.'), stopped()]);

    // The smallest window the screens are made for, with the dock open: the
    // tightest room this card is ever drawn in.
    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });

    // What the card is at the moment it first enters the document. A frame
    // that scrolls has to say so, and be a keyboard stop, from then on: a
    // card that grows a moment after it appeared can leave its own buttons
    // under the fold, because the transcript follows its end only while it
    // is at the end. The processor is slowed so that React hands control
    // back to the browser between drawing the card and any work it puts off.
    await page.evaluate(() => {
      const sight: { more: boolean; stop: string | null }[] = [];
      Object.assign(window, { firstSight: sight });
      new MutationObserver((_records, observer) => {
        const appeared = document.querySelector('[role="group"][aria-label="Approval needed"]');
        if (!appeared) return;
        sight.push({
          more: appeared.textContent?.includes('More of the request is below') ?? false,
          stop: appeared.querySelector('section')?.getAttribute('tabindex') ?? null,
        });
        observer.disconnect();
      }).observe(document.body, { childList: true, subtree: true });
    });
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: 8 });

    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('sweep loopback');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');

    const card = dock.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 });
    expect(await page.evaluate(() => (window as unknown as { firstSight: unknown[] }).firstSight)).toEqual([
      { more: true, stop: '0' },
    ]);
    // The whole card is in view at once — what it is asking at the top, its
    // buttons at the bottom — however long the request inside it is.
    await expect(card).toBeInViewport({ ratio: 0.99 });
    const frame = card.getByRole('region', { name: 'The request, word for word' });
    const lines = (await frame.locator('pre').innerText()).split('\n');
    expect(lines[0]).toBe('Start a discovery scan of exactly these 16 range(s)?');
    expect(lines.slice(1, 17)).toEqual(ranges.map((range) => `  ${range}`));
    expect(lines.at(-1)).toBe('Label for the scan: "loopback sweep"');

    // It holds more than it shows, so it scrolls — and only then is it a
    // stop for the keyboard.
    await expect(frame).toHaveAttribute('tabindex', '0');
    const scroll = () =>
      frame.evaluate((element) => ({
        top: element.scrollTop,
        overflows: element.scrollHeight > element.clientHeight,
      }));
    expect((await scroll()).overflows).toBe(true);
    await expect(card.getByRole('button', { name: 'Allow' })).toBeInViewport();
    await expect(card.getByRole('button', { name: 'Deny' })).toBeInViewport();
    // A cut-off list is never silent: the card says there is more, in its own
    // words outside the frame, until the last line has been in view.
    const more = card.getByText(
      'More of the request is below: scroll it to read every line before you answer.',
    );
    await expect(more).toBeVisible();
    await expect(frame.getByText(/More of the request/)).toHaveCount(0);

    await frame.focus();
    await page.keyboard.press('End');
    await expect.poll(async () => (await scroll()).top).toBeGreaterThan(0);
    await expect(card.getByText('That is the whole request.')).toBeVisible();
    await expect(more).toHaveCount(0);
    // The buttons did not move off the card while it scrolled.
    await expect(card.getByRole('button', { name: 'Deny' })).toBeInViewport();

    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(dock.getByText('Nothing was scanned.')).toBeVisible();
    const scans = await rpc<{ note?: string }[]>('discovery.scans', {});
    expect(scans.filter((scan) => scan.note === 'loopback sweep')).toEqual([]);

    expect(console.messages).toEqual([]);
  });

  test('can be read to its end and answered with the keyboard alone', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { contextWindow: WIDE });

    const ranges = Array.from({ length: 16 }, (_unused, index) => `127.0.1.${index + 1}`);
    model.reply([calls('start_discovery', { ranges, note: 'keyboard sweep' }, 'call_scan_keys')]);
    model.reply([text('Nothing was scanned, as you said.'), stopped()]);

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).focus();
    await page.keyboard.type('sweep the second loopback block');
    await page.keyboard.press('Enter');

    const card = dock.getByRole('group', { name: 'Approval needed' });
    await expect(card).toBeVisible();
    await expect(card.getByRole('region', { name: 'The request, word for word' })).toHaveAttribute(
      'tabindex',
      '0',
    );

    // Back from the message field, the card's stops come first: its two
    // answers, then the request they answer. Each shows that it has the focus.
    expect(await pressUntil(page, 'Shift+Tab', 'Deny')).toEqual({ name: 'Deny', ring: true });
    await page.keyboard.press('Shift+Tab');
    expect(await focused(page)).toEqual({ name: 'Allow', ring: true });
    await page.keyboard.press('Shift+Tab');
    expect(await focused(page)).toEqual({ name: 'The request, word for word', ring: true });

    // The request scrolls under the keys, and the card says when every line has been in view.
    await expect(card.getByText(/More of the request is below/)).toBeVisible();
    await page.keyboard.press('End');
    await expect(card.getByText('That is the whole request.')).toBeVisible();

    // Forward to the answer, and the answer given from the keyboard.
    await page.keyboard.press('Tab');
    expect(await focused(page)).toEqual({ name: 'Allow', ring: true });
    await page.keyboard.press('Tab');
    expect(await focused(page)).toEqual({ name: 'Deny', ring: true });
    await page.keyboard.press('Enter');
    // The card goes with the answer, and the focus goes back to where it
    // came from, not to the top of the page.
    await expect(card).toHaveCount(0);
    await expect.poll(async () => (await focused(page)).name).toBe('Message to the assistant');
    await expect(dock.getByText('Nothing was scanned, as you said.')).toBeVisible();
    await expect(dock.getByRole('button', { name: /Start discovery scan/ })).toContainText(
      'declined by the user',
    );
    const scans = await rpc<{ note?: string }[]>('discovery.scans', {});
    expect(scans.filter((scan) => scan.note === 'keyboard sweep')).toEqual([]);

    expect(console.messages).toEqual([]);
  });

  test('one far longer than the engine ever asks still leaves the card whole, and none of it is read as markup', async ({
    page,
    request,
  }) => {
    // The engine bounds its questions (a note is one line of at most 500
    // characters, a scan names at most sixteen ranges), so it never asks
    // anything like these. The screen must not lean on that. The turn, its
    // calls and the answers are real; only the words of each question are
    // replaced on their way from the engine to the page, on both ways there:
    // the event that asks, and the chat, which is read again while it waits.
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    const asked = new Map([
      ['call_flood', Array.from({ length: 500 }, (_unused, index) => `  line ${index + 1} of 500`).join('\n')],
      ['call_unbroken', 'A'.repeat(10_000)],
      ['call_spaces', `Read the version?\n${' '.repeat(300)}\nThe line above is spaces and nothing else.`],
      [
        'call_markup',
        [
          'Read the version? <img src="x" onerror="window.interpreted = true">',
          '<script>window.interpreted = true</script>',
          '[ Allow ] [ Deny ]',
          'The assistant is waiting for you',
        ].join('\n'),
      ],
    ]);
    const commands = ['show version', 'show clock', 'show users', 'show inventory'];
    [...asked.keys()].forEach((id, index) => {
      model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: [commands[index]] }, id)]);
    });
    model.reply([text('I read nothing, as you said four times.'), stopped()]);

    await page.routeWebSocket(/\/api\/events/, (socket) => {
      const server = socket.connectToServer();
      server.onMessage((message) => {
        if (typeof message === 'string' && message.includes('"approval_needed"')) {
          const frame = JSON.parse(message) as { payload: { event: { type: string; call_id: string; detail: string } } };
          const words = asked.get(frame.payload.event.call_id);
          if (frame.payload.event.type === 'approval_needed' && words !== undefined) {
            frame.payload.event.detail = words;
            socket.send(JSON.stringify(frame));
            return;
          }
        }
        socket.send(message);
      });
    });
    await page.route('**/api/rpc', async (route) => {
      const { method } = route.request().postDataJSON() as { method: string };
      if (method !== 'ai.chats.get') return route.fallback();
      const response = await route.fetch();
      const answer = (await response.json()) as { result: { approvals: { call_id: string; detail: string }[] } };
      for (const question of answer.result.approvals) question.detail = asked.get(question.call_id) ?? question.detail;
      await route.fulfill({ response, json: answer });
    });

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('read the version off core-rtr1');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');

    const card = dock.getByRole('group', { name: 'Approval needed' });
    const frame = card.getByRole('region', { name: 'The request, word for word' });
    const body = frame.locator('pre');
    const blocks = body.locator(':scope > span');
    const more = card.getByText('More of the request is below: scroll it to read every line before you answer.');
    // What none of them may change: the whole card in view, its own two
    // buttons and no others, nothing pushed sideways.
    const whole = async () => {
      await expect(card).toBeInViewport({ ratio: 0.99 });
      await expect(card.getByRole('button')).toHaveText(['Allow', 'Deny']);
      expect(await sideways(card)).toEqual([]);
    };

    // Five hundred lines: five hundred numbered lines, held in a frame that
    // scrolls, says so, and can be read to its end from the keyboard.
    await expect(blocks).toHaveCount(500);
    expect((await body.innerText()).split('\n')).toEqual(asked.get('call_flood')?.split('\n'));
    await whole();
    await expect(frame).toHaveAttribute('tabindex', '0');
    await expect(more).toBeVisible();
    await frame.focus();
    await page.keyboard.press('End');
    await expect(card.getByText('That is the whole request.')).toBeVisible();
    await card.getByRole('button', { name: 'Deny' }).click();

    // Ten thousand characters without a space: one line, kept whole, broken
    // only to fit the frame, and every piece after the first hangs two
    // columns in, so none of them passes for a line of its own.
    await expect(blocks).toHaveCount(1);
    expect(await body.textContent()).toBe(asked.get('call_unbroken'));
    const unbroken = await lineStarts(frame);
    expect(unbroken.starts[0]?.length ?? 0).toBeGreaterThan(100);
    for (const left of unbroken.starts[0]?.slice(1) ?? []) {
      expect(Math.abs(left - 2 * unbroken.ch)).toBeLessThan(1);
    }
    await whole();
    await expect(frame).toHaveAttribute('tabindex', '0');
    await expect(more).toBeVisible();
    await card.getByRole('button', { name: 'Deny' }).click();

    // A line of nothing but spaces is still a line, its spaces kept, and it
    // pushes nothing sideways.
    await expect(blocks).toHaveCount(3);
    expect(await blocks.nth(1).textContent()).toBe(' '.repeat(300));
    await whole();
    await card.getByRole('button', { name: 'Deny' }).click();

    // Markup and the card's own words are text in the frame: no element is
    // made from them and nothing in them runs.
    await expect(blocks).toHaveCount(4);
    await expect(body).toContainText('<script>window.interpreted = true</script>');
    await expect(card.locator('img, script')).toHaveCount(0);
    expect(await page.evaluate(() => 'interpreted' in window)).toBe(false);
    await expect(frame.getByText('The assistant is waiting for you')).toHaveCount(1);
    await expect(card.getByText('The assistant is waiting for you')).toHaveCount(2);
    await whole();
    await card.getByRole('button', { name: 'Deny' }).click();

    await expect(dock.getByText('I read nothing, as you said four times.')).toBeVisible();
    const steps = dock.getByRole('button', { name: /Run commands/ });
    await expect(steps).toHaveCount(4);
    for (const step of await steps.all()) await expect(step).toContainText('denied by the user');

    expect(console.messages).toEqual([]);
  });
});

test.describe('the steps of the newest tools', () => {
  test('are drawn like the others, and a step the engine gave no link shows none', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    recordEvents(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { contextWindow: WIDE });
    await seedDevice(rpc);
    await rpc('terminal.snippets.save', {
      name: 'Port bounce',
      text: 'interface {{port}}\n shutdown\n no shutdown',
      profile: 'cisco_ios',
      tags: ['ports'],
    }).catch(() => {
      // Saved by an earlier run against the same engine.
    });

    model.reply([calls('qos_status', { device: 'core-rtr1' }, 'call_qos_1')]);
    model.reply([calls('top_talkers', { by: 'source' }, 'call_flows_1')]);
    model.reply([calls('list_snippets', { query: 'bounce' }, 'call_snippets_1')]);
    model.reply([text('Those are the three looks.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'is anything queueing, who is talking, and is there a snippet to bounce a port?');
    await expect(log(page).getByText('Those are the three looks.')).toBeVisible();

    // What the engine stored is what the screen is checked against: which
    // step carries a link, and what each came back with.
    const stored = await storedSteps(rpc);
    await wire('ai.chats.get tool blocks', stored);
    const byName = new Map(stored.map((block) => [block.name as string, block]));
    const qos = byName.get('qos_status');
    const flows = byName.get('top_talkers');
    const snippets = byName.get('list_snippets');
    expect(qos?.link).toMatchObject({ type: 'device' });
    expect(flows && 'link' in flows).toBe(false);
    expect(snippets && 'link' in snippets).toBe(false);

    for (const [title, block] of [
      ['QoS classes', qos],
      ['Top talkers', flows],
      ['Command snippets', snippets],
    ] as const) {
      const header = page.getByRole('button', { name: new RegExp(`^${title}`) });
      await expect(header).toContainText(String(block?.result_summary));
      await header.click();
      await expect(
        page.getByRole('group', { name: 'Data the assistant read' }).last(),
      ).toContainText(String(block?.result_summary));
    }

    // One link, and it opens the device the engine named.
    const deviceLink = page.getByRole('link', { name: 'Open the device' });
    await expect(deviceLink).toHaveCount(1);
    await expect(deviceLink).toHaveAttribute(
      'href',
      `#/devices/${encodeURIComponent(String((qos?.link as { id: string }).id))}`,
    );
    // The two without one have no link at all — not a dead one, not a word.
    await expect(log(page).getByRole('link')).toHaveCount(1);
    await expect(log(page).getByText(/^Open the /)).toHaveCount(1);

    await deviceLink.click();
    await expect(page).toHaveURL(/#\/devices\//);
    await expect(page.getByText('core-rtr1').first()).toBeVisible();

    expect(console.messages).toEqual([]);
  });
});

const LEDGER_LABEL = 'Let the assistant read the customer ledger';

test.describe('the customer ledger switch', () => {
  test('is not offered by the free edition, whatever the address asks for', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    // This file's engine is the free one; a binary that says otherwise would
    // make the assertions below about the wrong edition.
    expect(await rpc<string[]>('app.methods')).not.toContain('isp.summary');
    const settings = await rpc<Record<string, unknown>>('settings.get', { section: 'assistant' });
    await wire('settings.get assistant (free)', settings);
    // The key is there, false and inert: the screen does not offer it.
    expect(settings.isp_access).toBe(false);

    await openApp(page, '/assistant', { backend });
    const tabs = page.getByRole('tablist', { name: 'Assistant' });
    await expect(tabs.getByRole('tab')).toHaveText(['Conversation', 'Models', 'Usage']);

    await openApp(page, '/assistant?tab=settings', { backend });
    await expect(tabs.getByRole('tab', { name: 'Conversation' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await expect(page.getByRole('switch')).toHaveCount(0);
    await expect(page.getByText(/customer ledger/i)).toHaveCount(0);

    expect(console.messages).toEqual([]);
  });

  test.describe('in the ISP edition', () => {
    let isp: Backend;

    test.beforeAll(async () => {
      test.setTimeout(900_000);
      isp = await startIspBackend(prebuilt ?? uiDir);
    });

    test.afterAll(async () => {
      await isp?.stop();
    });

    test('is off until somebody switches it on, asks first, and what the engine offers follows it', async ({
      page,
      request,
    }) => {
      const console = watchConsole(page);
      const rpc = rpcFor(request, isp);
      await rpc('ai.providers.save', {
        name: 'Bench model',
        kind: 'openai',
        base_url: model.url,
        model: 'fake-mini',
        api_key: 'sk-not-a-real-key-7Yq3',
        tool_mode: 'native',
        is_default: true,
        context_window: WIDE,
      });
      const ledgerTools = async () =>
        (await rpc<{ name: string }[]>('ai.tools'))
          .map((tool) => tool.name)
          .filter((name) => name.startsWith('isp_'));
      await wire('settings.get assistant (isp)', await rpc('settings.get', { section: 'assistant' }));
      expect(await ledgerTools()).toEqual([]);

      await openApp(page, '/assistant', { backend: isp });
      await page.getByRole('tab', { name: 'Settings' }).click();
      const toggle = page.getByRole('switch', { name: 'Let the assistant read the customer ledger' });
      await expect(toggle).not.toBeChecked();
      // Off is nothing at all, and the screen says so — and what is never
      // sent, whichever way it is set.
      await expect(page.getByText(/reads nothing from it: no customer, no invoice and no total/)).toBeVisible();
      await expect(page.getByText(/Never sent, whichever way this is set: phone numbers/)).toBeVisible();
      await expect(page.getByText('None of the ledger’s tools is offered to the model now.')).toBeVisible();

      // Backing out of the question changes nothing.
      await toggle.click();
      const question = page.getByRole('dialog', { name: 'Let the assistant read the customer ledger?' });
      await expect(question).toContainText('Bench model (fake-mini');
      await expect(question).toContainText('never sent');
      await question.getByRole('button', { name: 'Cancel' }).click();
      await expect(toggle).not.toBeChecked();
      expect((await rpc<{ isp_access: boolean }>('settings.get', { section: 'assistant' })).isp_access).toBe(
        false,
      );

      // From the keyboard: Space on the switch, then the question's own button.
      await toggle.focus();
      await page.keyboard.press('Space');
      await question.getByRole('button', { name: 'Switch it on' }).click();
      await expect(toggle).toBeChecked();
      const on = await rpc<{ isp_access: boolean }>('settings.get', { section: 'assistant' });
      await wire('settings.get assistant (isp, switched on)', on);
      expect(on.isp_access).toBe(true);
      expect(await ledgerTools()).toEqual(['isp_overview', 'isp_customers', 'isp_invoices']);
      await expect(page.getByText(/id, name, state, plan and balance/)).toBeVisible();
      await expect(
        page.getByText('Offered to the default model now: ISP figures, ISP customers, ISP invoices.'),
      ).toBeVisible();

      // Off again asks nothing, and the engine stops offering them.
      await toggle.click();
      await expect(toggle).not.toBeChecked();
      await expect(page.getByRole('dialog')).toHaveCount(0);
      expect((await rpc<{ isp_access: boolean }>('settings.get', { section: 'assistant' })).isp_access).toBe(
        false,
      );
      expect(await ledgerTools()).toEqual([]);
      await expect(page.getByText('None of the ledger’s tools is offered to the model now.')).toBeVisible();

      expect(console.messages).toEqual([]);
    });

    test('says why none of the ledger’s tools is offered when the model is given only the core set', async ({
      page,
      request,
    }) => {
      const console = watchConsole(page);
      const rpc = rpcFor(request, isp);
      await reset(rpc);
      await rpc('settings.set', { section: 'assistant', value: { isp_access: true } });
      // A model on this machine nobody gave a window: the engine assumes
      // 16 000 tokens and offers the core tools and nothing more.
      const saved = await rpc<{ id: string }>('ai.providers.save', {
        name: 'Bench model',
        kind: 'openai',
        base_url: model.url,
        model: 'fake-mini',
        api_key: 'sk-not-a-real-key-7Yq3',
        tool_mode: 'native',
        is_default: true,
      });
      const offered = await rpc<{ name: string }[]>('ai.tools');
      await wire('ai.tools (isp, on, no window)', offered);
      expect(offered.filter((tool) => tool.name.startsWith('isp_'))).toEqual([]);

      await openApp(page, '/assistant?tab=settings', { backend: isp });
      await expect(page.getByRole('switch', { name: LEDGER_LABEL })).toBeChecked();
      await expect(
        page.getByText(
          'None of the ledger’s tools is offered to the default model now: it is given only the core tools, ' +
            'which is what a model with a context window of 16 000 tokens or fewer gets. ' +
            'If this one has more, set its window on the Models tab.',
        ),
      ).toBeVisible();

      // Given a window from anywhere, the line follows what the engine offers.
      await rpc('ai.providers.save', { id: saved.id, context_window: WIDE });
      await expect(
        page.getByText('Offered to the default model now: ISP figures, ISP customers, ISP invoices.'),
      ).toBeVisible();

      expect(console.messages).toEqual([]);
    });

    test('is switched with the keyboard alone, and never says it was saved when the engine did not save it', async ({
      page,
      request,
    }) => {
      const console = watchConsole(page);
      const rpc = rpcFor(request, isp);
      await rpc('settings.set', { section: 'assistant', value: { isp_access: false } });
      const stored = async () =>
        (await rpc<{ isp_access: boolean }>('settings.get', { section: 'assistant' })).isp_access;
      const toggle = page.getByRole('switch', { name: LEDGER_LABEL });
      const question = page.getByRole('dialog', { name: 'Let the assistant read the customer ledger?' });
      const toasts = page.getByRole('region', { name: 'Notifications' });
      const mayRead = toasts.getByText('The assistant may read the customer ledger');
      const noLonger = toasts.getByText('The assistant no longer reads the customer ledger');
      const settingsCall = `${isp.url}/api/rpc`;
      const isSet = (body: unknown) => (body as { method?: string } | null)?.method === 'settings.set';
      // How many times the screen has read the setting, answered.
      let reads = 0;
      page.on('response', (response) => {
        if (response.url() !== settingsCall) return;
        const body = response.request().postDataJSON() as { method?: string } | null;
        if (body?.method === 'settings.get') reads += 1;
      });

      await openApp(page, '/assistant?tab=settings', { backend: isp });
      await expect(toggle).not.toBeChecked();

      // From the top of the page, by Tab alone, to the switch, which shows
      // that it has the focus.
      expect(await pressUntil(page, 'Tab', LEDGER_LABEL, 80)).toEqual({ name: LEDGER_LABEL, ring: true });

      // Space asks first, and the question opens on its safe answer; Escape
      // backs out, the focus comes back to the switch and nothing changed.
      await page.keyboard.press('Space');
      await expect(question).toBeVisible();
      expect(await focused(page)).toEqual({ name: 'Cancel', ring: true });
      await page.keyboard.press('Escape');
      await expect(question).toHaveCount(0);
      expect(await focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });
      await expect(toggle).not.toBeChecked();
      expect(await stored()).toBe(false);

      // Space again, Tab to the question's own button, Enter.
      await page.keyboard.press('Space');
      await expect(question).toBeVisible();
      expect(await pressUntil(page, 'Tab', 'Switch it on', 3)).toEqual({ name: 'Switch it on', ring: true });
      await page.keyboard.press('Enter');
      await expect(question).toHaveCount(0);
      await expect(toggle).toBeChecked();
      await expect(mayRead).toBeVisible();
      expect(await stored()).toBe(true);
      // The focus is still on the switch once the engine has answered, so
      // the next key reaches it rather than the page.
      await expect.poll(() => focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });

      // Off asks nothing: one key, and the focus stays where it was.
      await page.keyboard.press('Space');
      await expect(toggle).not.toBeChecked();
      await expect(question).toHaveCount(0);
      await expect(noLonger).toBeVisible();
      expect(await stored()).toBe(false);
      await expect.poll(() => focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });

      // An answer that does not hold what was asked is not a yes: here the
      // engine's answer is the section as it stood, as if it had not taken
      // the change. The real switch-on's toast above lives five seconds, and
      // would otherwise still be up when this one is looked for (whether it
      // had gone by then was a race): it is waited out, so a "may read" seen
      // after this answer could only be this answer's.
      await expect(mayRead).toHaveCount(0, { timeout: 15_000 });
      await page.route(settingsCall, async (route) => {
        if (!isSet(route.request().postDataJSON())) {
          await route.fallback();
          return;
        }
        await route.fulfill({ json: { ok: true, result: await rpc('settings.get', { section: 'assistant' }) } });
      });
      await page.keyboard.press('Space');
      await expect(question).toBeVisible();
      await pressUntil(page, 'Tab', 'Switch it on', 3);
      await page.keyboard.press('Enter');
      await expect(
        toasts.getByText('The engine did not store the change. The switch shows what it holds.'),
      ).toBeVisible();
      await expect(toggle).not.toBeChecked();
      await expect(mayRead).toHaveCount(0);
      expect(await stored()).toBe(false);
      await page.unroute(settingsCall);
      await expect.poll(() => focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });

      // On for real. Both re-reads a change sets off, the call's own and the
      // one its event asks for, have answered before going on.
      const before = reads;
      await page.keyboard.press('Space');
      await pressUntil(page, 'Tab', 'Switch it on', 3);
      await page.keyboard.press('Enter');
      await expect(toggle).toBeChecked();
      expect(await stored()).toBe(true);
      await expect.poll(() => reads - before).toBeGreaterThanOrEqual(2);
      await expect(
        page.getByText('Offered to the default model now: ISP figures, ISP customers, ISP invoices.'),
      ).toBeVisible();
      await expect(noLonger).toHaveCount(0, { timeout: 15_000 });
      expect(console.messages).toEqual([]);

      // The call to switch it off never reaches the engine: the screen says
      // the change was not made, in the words it has for an engine it cannot
      // reach, no toast says otherwise, and the switch stays as the engine
      // last said.
      await page.route(settingsCall, async (route) => {
        if (isSet(route.request().postDataJSON())) await route.abort('connectionrefused');
        else await route.fallback();
      });
      await expect.poll(() => focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });
      await page.keyboard.press('Space');
      await expect(page.getByRole('alert').filter({ hasText: 'It was not changed' })).toContainText(
        'Nocturne is not reachable',
      );
      await expect(toggle).toBeChecked();
      await expect(noLonger).toHaveCount(0);
      expect(await stored()).toBe(true);
      await expect.poll(() => focused(page)).toEqual({ name: LEDGER_LABEL, ring: true });
      await page.unroute(settingsCall);
    });
  });
});

test.describe('the chat history', () => {
  test('a question right after New chat is asked there, and what was opened stays open, though the answer goes on', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    await seedDevice(rpc);
    model.reply([thinking('The inventory has it. '), calls('list_devices', { site: 'HQ' })]);
    const opened = held();
    model.reply([text('One device '), opened.here, text('at HQ.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'what is at HQ?');
    const step = log(page).getByRole('button', { name: /List devices/ });
    const thought = log(page).getByRole('button', { name: 'Thinking' });
    await expect(log(page).getByText('One device')).toBeVisible();
    await thought.click();
    await step.click();
    await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible();
    opened.release();
    await expect(log(page).getByText('One device at HQ.')).toBeVisible({ timeout: 30_000 });
    await expect(page.getByRole('button', { name: 'Stop' })).toHaveCount(0, { timeout: 30_000 });
    await expect(thought).toHaveAttribute('aria-expanded', 'true');
    await expect(step).toHaveAttribute('aria-expanded', 'true');
    await expect(step).toBeFocused();

    // The old conversation is still being answered when the next question is
    // typed: it is for the new one, and Enter sends it.
    const asked = held();
    model.reply([text('It runs '), asked.here, text('IOS 15.'), stopped()]);
    model.reply([text('None is down.'), stopped()]);
    await ask(page, 'and what does it run?');
    await expect(log(page).getByText('It runs')).toBeVisible();
    await page.getByRole('button', { name: 'New chat' }).first().click();
    await ask(page, 'is a port down?');
    await expect(composer(page)).toHaveValue('');
    await expect(log(page).getByText('None is down.')).toBeVisible({ timeout: 30_000 });
    await expect(log(page).getByText('is a port down?', { exact: true })).toBeVisible();
    await expect(log(page).getByText('It runs')).toHaveCount(0);

    const rail = page.getByRole('complementary', { name: 'Conversations' });
    await rail.getByRole('button', { name: /^what is at HQ/ }).click();
    await expect(log(page).getByText('and what does it run?')).toBeVisible();
    asked.release();
    await expect(log(page).getByText('It runs IOS 15.')).toBeVisible({ timeout: 30_000 });
    await expect(log(page).getByText('is a port down?')).toHaveCount(0);

    expect(console.messages).toEqual([]);
  });

  test('lists conversations, renames one and deletes one', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);

    model.reply([text('First answer.'), stopped()]);
    model.reply([text('Second answer.'), stopped()]);

    await openApp(page, '/assistant', { backend });
    await ask(page, 'the first question');
    await expect(page.getByText('First answer.')).toBeVisible();

    await page.getByRole('button', { name: 'New chat' }).first().click();
    await ask(page, 'the second question');
    await expect(page.getByText('Second answer.')).toBeVisible();

    // Both are in the rail, titled from what was asked.
    const rail = page.getByRole('complementary', { name: 'Conversations' });
    await expect(rail.getByRole('button', { name: /^the first question/ })).toBeVisible();
    await expect(rail.getByRole('button', { name: /^the second question/ })).toBeVisible();

    // Going back to the first one brings its transcript back.
    await rail.getByRole('button', { name: /^the first question/ }).click();
    await expect(page.getByText('First answer.')).toBeVisible();

    await rail.getByRole('button', { name: /Actions for the first question/ }).click();
    await page.getByRole('menuitem', { name: 'Rename' }).click();
    await page.getByRole('textbox', { name: 'Chat name' }).fill('Monday incident');
    await page.getByRole('textbox', { name: 'Chat name' }).press('Enter');
    await expect(rail.getByRole('button', { name: /^Monday incident/ })).toBeVisible();

    await rail.getByRole('button', { name: /Actions for Monday incident/ }).click();
    await page.getByRole('menuitem', { name: 'Delete' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(rail.getByRole('button', { name: /^Monday incident/ })).toHaveCount(0);

    // The last one as well. Its words go with it, and there is a new one to
    // ask the next question in. (The window began with an empty list, so it
    // has made one of its own accord before.)
    await expect(page.getByText('Second answer.')).toBeVisible();
    await rail.getByRole('button', { name: /Actions for the second question/ }).click();
    await page.getByRole('menuitem', { name: 'Delete' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByRole('heading', { name: 'Ask about your network' })).toBeVisible();
    await expect(page.getByText('Second answer.')).toHaveCount(0);
    model.reply([text('Third answer.'), stopped()]);
    await ask(page, 'the third question');
    await expect(page.getByText('Third answer.')).toBeVisible();

    expect(console.messages).toEqual([]);
  });
});

test.describe('the dock', () => {
  test('answers beside another screen and carries that screen as context', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    await seedDevice(rpc);

    model.reply([text('Nothing is wrong with the inventory.'), stopped()]);

    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await expect(dock).toBeVisible();

    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('anything wrong?');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');
    await expect(dock.getByText('Nothing is wrong with the inventory.')).toBeVisible();

    // The screen the question was asked from travelled with it.
    const sent = model.requests.at(-1) as { messages: { role: string; content: string }[] };
    const asked = sent.messages.map((message) => message.content).join('\n');
    expect(asked).toContain('/devices');

    expect(console.messages).toEqual([]);
  });

  test('keeps to the end when more arrives before its own scroll has been reported', async ({
    page,
    request,
  }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc);
    await seedDevice(rpc);

    // An answer long enough that the dock scrolls, and below it, at the end
    // of the conversation where a card would be, two steps to open.
    model.reply([
      text('The inventory and the alerts agree. '.repeat(60)),
      calls('list_devices', {}, 'call_follow_devices'),
    ]);
    model.reply([calls('list_alerts', {}, 'call_follow_alerts')]);
    model.reply([text('Done.'), stopped()]);

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).fill('do they agree?');
    await dock.getByRole('textbox', { name: 'Message to the assistant' }).press('Enter');
    await expect(dock.getByText('Done.')).toBeVisible();
    const transcript = dock.getByRole('log', { name: 'Conversation' });
    const left = () =>
      transcript.evaluate((element) => element.scrollHeight - element.scrollTop - element.clientHeight);
    await expect.poll(left).toBeLessThan(2);
    expect(await transcript.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);

    // The order an approval card grows in: it appears, the transcript
    // follows, and before that scroll is reported (a frame later) the card
    // grows again, when the list of tools answers. Here two steps open in
    // consecutive frames. The second growth must be followed too, or a
    // card's buttons are left under the fold.
    await transcript.evaluate(async (element) => {
      const header = (title: string) =>
        [...element.querySelectorAll('button')].find((button) => button.textContent?.startsWith(title));
      const frame = () => new Promise<void>((done) => requestAnimationFrame(() => done()));
      header('List devices')?.click();
      // The frame that lays out the first growth and follows it…
      await frame();
      await new Promise<void>((done) => setTimeout(done, 0));
      // …and, before the next one reports that scroll, the second growth.
      header('Alerts')?.click();
      await frame();
      await frame();
    });
    await expect(dock.getByRole('group', { name: 'Data the assistant read' })).toHaveCount(2);
    expect(await left()).toBeLessThan(2);

    // The order one card follows another in: the last one goes, the browser
    // moves the view up to stay inside what is left, and before a frame has
    // reported any of it the next one is there. Here one step closes and the
    // other opens. The view the browser moved must not pass for one the
    // reader moved, or the next card's buttons are left under the fold.
    await transcript.evaluate(async (element) => {
      const header = (title: string) =>
        [...element.querySelectorAll('button')].find((button) => button.textContent?.startsWith(title));
      const opened = () => element.querySelectorAll('[role="group"][aria-label="Data the assistant read"]').length;
      /** Clicks, and waits until it is drawn: in microtasks, so that no frame can come in between. */
      const toggle = async (title: string, count: number) => {
        header(title)?.click();
        for (let turn = 0; turn < 200 && opened() !== count; turn += 1) await Promise.resolve();
        if (opened() !== count) throw new Error(`${title} was not drawn before the next frame`);
      };
      const frame = () => new Promise<void>((done) => requestAnimationFrame(() => done()));
      await toggle('List devices', 1);
      await frame();
      await frame();
      const before = element.scrollTop;
      await toggle('Alerts', 0);
      // Asking how tall it is lays it out, and moves the view.
      if (element.scrollHeight - element.clientHeight >= before) throw new Error('the view was not moved');
      await toggle('List devices', 1);
      await frame();
      await frame();
    });
    expect(await left()).toBeLessThan(2);

    // Typing is not held back while a question is open, and every new line in
    // the message field takes its height from the transcript.
    const field = dock.getByRole('textbox', { name: 'Message to the assistant' });
    const room = () => transcript.evaluate((element) => element.clientHeight);
    const whole = await room();
    await field.fill(Array.from({ length: 6 }, (_unused, index) => `line ${index + 1}`).join('\n'));
    await expect.poll(room).toBeLessThan(whole - 60);
    await expect.poll(left).toBeLessThan(2);

    // Whoever has scrolled up to read stays where they are.
    await transcript.evaluate((element) => element.scrollTo({ top: 0 }));
    await expect.poll(left).toBeGreaterThan(60);
    await field.fill('');
    await expect.poll(room).toBe(whole);
    expect(await transcript.evaluate((element) => element.scrollTop)).toBe(0);

    expect(console.messages).toEqual([]);
  });

  test('tells whoever is reading further up that a question waits, and takes them to it', async ({ page, request }) => {
    const console = watchConsole(page);
    const rpc = rpcFor(request, backend);
    await reset(rpc);
    await configure(rpc, { confirmReads: true });
    await seedDevice(rpc);

    model.reply([
      text('The inventory and the alerts agree. '.repeat(60)),
      calls('run_commands', { devices: ['core-rtr1'], commands: ['show version'] }, 'call_further_up_1'),
    ]);
    model.reply([calls('run_commands', { devices: ['core-rtr1'], commands: ['show clock'] }, 'call_further_up_2')]);
    model.reply([text('Twice no.'), stopped()]);

    await page.setViewportSize({ width: 1280, height: 720 });
    await openApp(page, '/devices', { backend, dock: true });
    const dock = page.getByRole('complementary', { name: 'Assistant' });
    const field = dock.getByRole('textbox', { name: 'Message to the assistant' });
    await field.fill('do they agree?');
    await field.press('Enter');
    const card = dock.getByRole('group', { name: 'Approval needed' });
    const show = dock.getByRole('button', { name: 'Show', exact: true });
    await expect(card).toContainText('show version');
    // The last thing to arrive on it, once the list of tools has answered.
    await expect(card).toContainText('devices.exec');
    await expect(card).toBeInViewport({ ratio: 0.99 });
    await expect(show).toHaveCount(0);

    // Nothing moves the view of somebody who went up to read. But the turn
    // gives up on a question after a few minutes, so they are told of it.
    const transcript = dock.getByRole('log', { name: 'Conversation' });
    await transcript.evaluate((element) => element.scrollTo({ top: 0 }));
    await expect(show).toBeVisible();
    await expect(card).not.toBeInViewport();

    // The first is answered in another window, and the next one is asked
    // while they are still up there.
    const [chat] = await rpc<{ id: string }[]>('ai.chats.list');
    await rpc('ai.approve', { chat_id: chat?.id, call_id: 'call_further_up_1', allow: false });
    await expect(card).toContainText('show clock');
    await expect(show).toBeVisible();
    await expect(card).not.toBeInViewport();
    expect(await transcript.evaluate((element) => element.scrollTop)).toBe(0);

    await show.click();
    await expect(card).toBeInViewport({ ratio: 0.99 });
    await expect(show).toHaveCount(0);
    // The button is gone, and the keyboard is where the question is.
    await expect(transcript).toBeFocused();
    await card.getByRole('button', { name: 'Deny' }).click();
    await expect(dock.getByText('Twice no.')).toBeInViewport();
    await expect(card).toHaveCount(0);

    expect(console.messages).toEqual([]);
  });
});
