// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEvent } from '../events';
import type { RpcError } from '../errors';
import type { ConnectionState, Transport } from '../transport';
import { CHANGE_AFTER_LOSS_MS, CHANGE_WHILE_LOST_MS, READ_MS, READ_WHILE_LOST_MS } from '../requestLimits';
import {
  CONNECT_MAX_MS,
  CONNECT_MIN_MS,
  RECONNECT_MAX_MS,
  KEPT_CONNECTIONS,
  PROVE_MS,
  RECONNECT_MIN_MS,
  createHttpTransport,
  reconnectDelay,
} from './http';

/** A stand-in for the browser's WebSocket that tests drive by hand. */
class FakeSocket {
  static instances: FakeSocket[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((message: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  closed = false;
  readonly sent: unknown[] = [];

  constructor(readonly url: URL | string) {
    FakeSocket.instances.push(this);
  }

  close(): void {
    this.closed = true;
  }

  send(data: unknown): void {
    this.sent.push(data);
  }

  open(): void {
    this.onopen?.();
  }

  /** What a server sends when nothing else happens. */
  beat(payload: object = { interval_ms: 5000 }): void {
    this.receive(JSON.stringify({ topic: 'events.heartbeat', payload, at: 1 }));
  }

  receive(data: unknown): void {
    this.onmessage?.({ data });
  }

  drop(): void {
    this.onclose?.();
  }

  static get latest(): FakeSocket {
    const socket = FakeSocket.instances.at(-1);
    if (!socket) throw new Error('no socket was opened');
    return socket;
  }
}

function reply(body: unknown, status = 200): Response {
  return new Response(typeof body === 'string' ? body : JSON.stringify(body), { status });
}

const BASE = 'http://127.0.0.1:7878/';

describe('reconnectDelay', () => {
  it('backs off from 0.5 s to 10 s', () => {
    expect([0, 1, 2, 3, 4, 5, 6, 20].map(reconnectDelay)).toEqual([500, 1000, 2000, 4000, 8000, 10_000, 10_000, 10_000]);
    expect(RECONNECT_MIN_MS).toBe(500);
    expect(RECONNECT_MAX_MS).toBe(10_000);
  });
});

describe('http transport: calls', () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    fetchMock.mockReset();
    vi.stubGlobal('fetch', fetchMock);
  });

  it('posts the method and params with the bearer token', async () => {
    fetchMock.mockResolvedValue(reply({ ok: true, result: [{ id: 1 }] }));
    const transport = createHttpTransport({ baseUrl: BASE, token: 's3cret' });

    await expect(transport.request('devices.list', { site: 'dc1' })).resolves.toEqual([{ id: 1 }]);

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(String(url)).toBe('http://127.0.0.1:7878/api/rpc');
    expect(init?.method).toBe('POST');
    expect(init?.headers).toEqual({ 'Content-Type': 'application/json', Authorization: 'Bearer s3cret' });
    expect(JSON.parse(String(init?.body))).toEqual({ method: 'devices.list', params: { site: 'dc1' } });
  });

  it('omits params and the Authorization header when there are none', async () => {
    fetchMock.mockResolvedValue(reply({ ok: true, result: null }));
    await createHttpTransport({ baseUrl: BASE, token: null }).request('settings.all', undefined);

    const [, init] = fetchMock.mock.calls[0] ?? [];
    expect(init?.headers).toEqual({ 'Content-Type': 'application/json' });
    expect(JSON.parse(String(init?.body))).toEqual({ method: 'settings.all' });
  });

  it('resolves API paths against the address the app was served from', async () => {
    fetchMock.mockResolvedValue(reply({ ok: true, result: null }));
    await createHttpTransport({ baseUrl: 'https://noc.example.net/nocturne/', token: null }).request('x', undefined);
    expect(String(fetchMock.mock.calls[0]?.[0])).toBe('https://noc.example.net/nocturne/api/rpc');
  });

  it('turns an application error into an RpcError', async () => {
    fetchMock.mockResolvedValue(
      reply({ ok: false, error: { code: 'not_found', message: 'device 9 was not found', details: { id: 9 } } }),
    );
    await expect(createHttpTransport({ baseUrl: BASE, token: null }).request('devices.get', { id: 9 })).rejects.toMatchObject({
      name: 'RpcError',
      code: 'not_found',
      message: 'device 9 was not found',
      details: { id: 9 },
    });
  });

  it('prefers the error envelope of a transport-level failure over the bare status', async () => {
    fetchMock.mockResolvedValue(reply({ ok: false, error: { code: 'unauthorized', message: 'missing or wrong token' } }, 401));
    await expect(createHttpTransport({ baseUrl: BASE, token: 'bad' }).request('x', undefined)).rejects.toMatchObject({
      code: 'unauthorized',
      message: 'missing or wrong token',
    });
  });

  it('maps a status without an envelope', async () => {
    fetchMock.mockResolvedValue(reply('<html>Bad Gateway</html>', 502));
    await expect(createHttpTransport({ baseUrl: BASE, token: null }).request('x', undefined)).rejects.toMatchObject({
      code: 'unavailable',
    });
  });

  it('reports a reply it cannot read as internal', async () => {
    fetchMock.mockResolvedValue(reply('not json'));
    await expect(createHttpTransport({ baseUrl: BASE, token: null }).request('x', undefined)).rejects.toMatchObject({
      code: 'internal',
    });
  });

  it('reports a network failure as unavailable', async () => {
    fetchMock.mockRejectedValue(new TypeError('Failed to fetch'));
    await expect(createHttpTransport({ baseUrl: BASE, token: null }).request('x', undefined)).rejects.toMatchObject({
      name: 'RpcError',
      code: 'unavailable',
    });
  });
});

describe('http transport: events', () => {
  let states: ConnectionState[];
  let events: AppEvent[];

  let transport: Transport;
  let sinces: (number | undefined)[];
  let watched: boolean[];
  let close: (() => void) | undefined;

  const open = (baseUrl = BASE, token: string | null = 's3cret') => {
    transport = createHttpTransport({ baseUrl, token });
    close = transport.open({
      onState: (state, since) => {
        states.push(state);
        sinces.push(since);
      },
      onEvent: (event) => events.push(event),
      onWatched: (value) => watched.push(value),
    });
    return close;
  };

  /** A stream that is open and has shown a sign of life. */
  const openAlive = (): FakeSocket => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.beat();
    return FakeSocket.latest;
  };

  /** Lets time pass while the server goes on sending its sign of life. */
  const live = (ms: number) => {
    for (let passed = 0; passed < ms; passed += 5_000) {
      vi.advanceTimersByTime(5_000);
      FakeSocket.latest.beat();
    }
  };

  const hide = (hidden: boolean) => {
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(hidden);
    document.dispatchEvent(new Event('visibilitychange'));
  };

  /** A fetch that is never answered, and rejects when it is aborted, as the browser's does. */
  const silentServer = () => {
    const fetchMock = vi.fn<typeof fetch>(
      (_url, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
        }),
    );
    vi.stubGlobal('fetch', fetchMock);
    return fetchMock;
  };

  /** What has become of a call, without waiting for it. */
  const fate = (call: Promise<unknown>) => {
    const seen: { error?: RpcError; result?: unknown } = {};
    call.then(
      (result) => (seen.result = result),
      (error: RpcError) => (seen.error = error),
    );
    return seen;
  };

  beforeEach(() => {
    vi.useFakeTimers();
    FakeSocket.instances = [];
    vi.stubGlobal('WebSocket', FakeSocket);
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    states = [];
    sinces = [];
    watched = [];
    events = [];
  });

  afterEach(() => {
    close?.();
    close = undefined;
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it('connects to /api/events with the token in the query', () => {
    open();
    expect(String(FakeSocket.latest.url)).toBe('ws://127.0.0.1:7878/api/events?token=s3cret&heartbeat=1');
    expect(states).toEqual(['connecting']);
  });

  it('uses wss when the app is served over https, and no token parameter without a token', () => {
    open('https://noc.example.net/nocturne/', null);
    expect(String(FakeSocket.latest.url)).toBe('wss://noc.example.net/nocturne/api/events?heartbeat=1');
  });

  it('goes online when the stream opens and delivers events', () => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.receive(JSON.stringify({ topic: 'devices.changed', payload: { id: 4 }, at: 99 }));
    expect(states).toEqual(['connecting', 'online']);
    expect(events).toEqual([{ topic: 'devices.changed', payload: { id: 4 }, at: 99 }]);
  });

  it('ignores frames that are not events', () => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.receive('not json');
    FakeSocket.latest.receive(JSON.stringify({ hello: 'world' }));
    FakeSocket.latest.receive(new ArrayBuffer(4));
    expect(events).toEqual([]);
  });

  it('reconnects with back-off after the stream drops', () => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.drop();
    expect(states).toEqual(['connecting', 'online', 'offline']);
    expect(FakeSocket.instances).toHaveLength(1);

    // First retry after 0.5 s, and no sooner.
    vi.advanceTimersByTime(499);
    expect(FakeSocket.instances).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.instances).toHaveLength(2);

    // Each failed attempt doubles the wait: 1 s, 2 s, 4 s, 8 s, then 10 s at most.
    for (const [wait, sockets] of [
      [1000, 3],
      [2000, 4],
      [4000, 5],
      [8000, 6],
      [10_000, 7],
      [10_000, 8],
    ] as const) {
      FakeSocket.latest.drop();
      vi.advanceTimersByTime(wait - 1);
      expect(FakeSocket.instances).toHaveLength(sockets - 1);
      vi.advanceTimersByTime(1);
      expect(FakeSocket.instances).toHaveLength(sockets);
    }
  });

  it('starts the back-off again after a successful reconnect, and keeps delivering', () => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.drop();
    vi.advanceTimersByTime(500);
    FakeSocket.latest.drop();
    vi.advanceTimersByTime(1000);

    FakeSocket.latest.open();
    expect(states.at(-1)).toBe('online');
    FakeSocket.latest.receive(JSON.stringify({ topic: 'jobs.changed', payload: null, at: 1 }));
    expect(events).toHaveLength(1);

    FakeSocket.latest.drop();
    const before = FakeSocket.instances.length;
    vi.advanceTimersByTime(500);
    expect(FakeSocket.instances).toHaveLength(before + 1);
  });

  it('stops for good when closed', () => {
    const close = open();
    FakeSocket.latest.open();
    const socket = FakeSocket.latest;
    close();
    expect(socket.closed).toBe(true);

    socket.drop();
    vi.advanceTimersByTime(60_000);
    expect(FakeSocket.instances).toHaveLength(1);
    expect(states).toEqual(['connecting', 'online']);
  });

  it('does not reconnect if closed while waiting to retry', () => {
    const close = open();
    FakeSocket.latest.drop();
    close();
    vi.advanceTimersByTime(60_000);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it('treats an address WebSocket cannot use as offline, and keeps trying', () => {
    vi.stubGlobal(
      'WebSocket',
      class {
        constructor() {
          throw new SyntaxError('invalid URL');
        }
      },
    );
    open('file:///opt/nocturne/ui/index.html', null);
    expect(states).toEqual(['connecting', 'offline']);
    vi.advanceTimersByTime(500);
    expect(states).toEqual(['connecting', 'offline', 'offline']);
  });

  it('keeps the sign of life to itself: no subscriber sees it', () => {
    const socket = openAlive();
    socket.receive(JSON.stringify({ topic: 'devices.changed', payload: null, at: 2 }));
    socket.beat();
    expect(events.map((event) => event.topic)).toEqual(['devices.changed']);
    expect(watched).toEqual([false, true]);
  });

  it('gives a silent stream up within 15 seconds, and connects again at once', () => {
    const socket = openAlive();
    live(60_000);
    expect(states).toEqual(['connecting', 'online']);

    // From here on nothing comes, and nobody closes anything.
    const died = Date.now();
    vi.advanceTimersByTime(12_000);
    expect(states.at(-1)).toBe('online');
    vi.advanceTimersByTime(3_000);
    expect(states.at(-1)).toBe('offline');
    expect(sinces.at(-1)).toBe(died);
    expect(socket.closed).toBe(true);
    expect(FakeSocket.instances).toHaveLength(2);

    // Its late farewell changes nothing any more.
    FakeSocket.latest.open();
    socket.drop();
    socket.receive(JSON.stringify({ topic: 'late', payload: null, at: 3 }));
    expect(states.at(-1)).toBe('online');
    expect(events).toEqual([]);
    vi.advanceTimersByTime(5_000);
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('goes back to the back-off when the connection made at once fails', () => {
    openAlive();
    vi.advanceTimersByTime(13_000);
    expect(FakeSocket.instances).toHaveLength(2);
    FakeSocket.latest.drop();
    vi.advanceTimersByTime(499);
    expect(FakeSocket.instances).toHaveLength(2);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.instances).toHaveLength(3);
    FakeSocket.latest.drop();
    vi.advanceTimersByTime(999);
    expect(FakeSocket.instances).toHaveLength(3);
  });

  it('has no limit for a server that never sent a sign of life', () => {
    open();
    FakeSocket.latest.open();
    FakeSocket.latest.receive(JSON.stringify({ topic: 'devices.changed', payload: null, at: 1 }));
    vi.advanceTimersByTime(3_600_000);
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(new Event('offline'));
    vi.advanceTimersByTime(3_600_000);
    expect(states).toEqual(['connecting', 'online']);
    expect(FakeSocket.latest.sent).toEqual([]);
    expect(watched).toEqual([false]);
  });

  it('has no limit after an update to a server that sends none, either', () => {
    openAlive();
    FakeSocket.latest.drop();
    vi.advanceTimersByTime(500);
    FakeSocket.latest.open();
    vi.advanceTimersByTime(3_600_000);
    expect(states.at(-1)).toBe('online');
    expect(watched).toEqual([false, true, false]);
  });

  it('does not wait two minutes for a connection into nothing', () => {
    open();
    vi.advanceTimersByTime(CONNECT_MIN_MS - 1);
    expect(states).toEqual(['connecting']);
    vi.advanceTimersByTime(1);
    expect(states).toEqual(['connecting', 'offline']);
    expect(FakeSocket.latest.closed).toBe(true);
    vi.advanceTimersByTime(RECONNECT_MIN_MS);
    expect(FakeSocket.instances).toHaveLength(2);

    // A slow line gets longer the second time.
    vi.advanceTimersByTime(CONNECT_MAX_MS - 1);
    expect(FakeSocket.latest.closed).toBe(false);
    FakeSocket.latest.open();
    vi.advanceTimersByTime(60_000);
    expect(states.at(-1)).toBe('online');
  });

  it('asks the stream when the browser says that the network went or came, and believes the answer', () => {
    const socket = openAlive();
    for (const word of ['offline', 'online']) {
      window.dispatchEvent(new Event(word));
      expect(socket.sent.splice(0)).toEqual(['heartbeat']);
      vi.advanceTimersByTime(4_000);
      socket.beat();
      vi.advanceTimersByTime(4_000);
      socket.beat();
    }
    expect(states).toEqual(['connecting', 'online']);

    window.dispatchEvent(new Event('online'));
    vi.advanceTimersByTime(5_000);
    expect(states.at(-1)).toBe('offline');
    expect(FakeSocket.instances).toHaveLength(2);
  });

  it('connects at once when the network is back, whatever the back-off says', () => {
    open();
    for (const wait of [500, 1000, 2000, 4000, 8000]) {
      FakeSocket.latest.drop();
      vi.advanceTimersByTime(wait);
    }
    FakeSocket.latest.drop();
    const before = FakeSocket.instances.length;
    window.dispatchEvent(new Event('online'));
    expect(FakeSocket.instances).toHaveLength(before + 1);

    // An attempt made into the dead network is not waited for, either.
    const hanging = FakeSocket.latest;
    window.dispatchEvent(new Event('online'));
    expect(hanging.closed).toBe(true);
    expect(FakeSocket.instances).toHaveLength(before + 2);
  });

  it('does not wait for the back-off when somebody looks at the page again', () => {
    open();
    hide(true);
    FakeSocket.latest.drop();
    expect(FakeSocket.instances).toHaveLength(1);
    hide(false);
    expect(FakeSocket.instances).toHaveLength(2);
    hide(true);
    hide(false);
    expect(FakeSocket.instances, 'an attempt under way is left alone').toHaveLength(2);
  });

  it('asks the stream when a call cannot reach the server', async () => {
    const socket = openAlive();
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    await expect(transport.request('devices.list', {})).rejects.toMatchObject({ code: 'unavailable' });
    expect(socket.sent).toEqual(['heartbeat']);
    vi.advanceTimersByTime(5_000);
    expect(states.at(-1)).toBe('offline');
  });

  it('does not tell anybody to do a change again that broke off under way', async () => {
    const socket = openAlive();
    const broken = () =>
      new Response(
        new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(new TextEncoder().encode('{"ok":'));
            controller.error(new TypeError('network error'));
          },
        }),
      );
    const outcome = (method: string) => transport.request(method, {}).then(undefined, (error: RpcError) => error);
    const mayBeDone = { code: 'timeout', message: expect.stringContaining('may have been done or not') as string };

    // The connection was reset, or nobody listens any more: the browser does not say which.
    expect(await outcome('changes.apply')).toMatchObject(mayBeDone);
    expect(await outcome('devices.list')).toMatchObject({ code: 'unavailable' });
    // It broke in the middle of the answer.
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve(broken())));
    expect(await outcome('changes.apply')).toMatchObject(mayBeDone);
    expect(await outcome('devices.list')).toMatchObject({ code: 'unavailable' });

    // Known to be away: then it never got there.
    socket.drop();
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    expect(await outcome('changes.apply')).toMatchObject({ code: 'unavailable' });
  });

  it('does not call a change undone that a proxy gave up waiting for', async () => {
    openAlive();
    const outcome = (method: string) => transport.request(method, {}).then(undefined, (error: RpcError) => error);
    const answer = (status: number) => vi.stubGlobal('fetch', vi.fn(() => Promise.resolve(reply('<html></html>', status))));
    for (const status of [502, 504]) {
      answer(status);
      expect(await outcome('changes.apply')).toMatchObject({ details: { outcome: 'unknown' } });
      expect(await outcome('devices.list')).not.toHaveProperty('details.outcome');
    }

    // With the server away, a proxy that finds nobody has handed it to nobody;
    // one that waited for a minute has.
    FakeSocket.latest.drop();
    answer(502);
    expect(await outcome('changes.apply')).toMatchObject({ code: 'unavailable' });
    answer(504);
    expect(await outcome('changes.apply')).toMatchObject({ details: { outcome: 'unknown' } });
  });

  it('knows that the server is there by its answers, too, where no stream gets through', async () => {
    open();
    FakeSocket.latest.drop();
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve(reply({ ok: true, result: null }))));
    await transport.request('devices.list', {});
    // The stream is tried again meanwhile, and refused as ever.
    vi.advanceTimersByTime(RECONNECT_MIN_MS);
    FakeSocket.latest.drop();

    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    await expect(transport.request('changes.apply', {})).rejects.toMatchObject({ details: { outcome: 'unknown' } });
    // That was the sign that it is away now.
    await expect(transport.request('changes.apply', {})).rejects.toMatchObject({ code: 'unavailable' });
  });

  it('stops listening to the browser once it is closed', () => {
    const shut = open();
    shut();
    window.dispatchEvent(new Event('online'));
    hide(false);
    vi.advanceTimersByTime(60_000);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it('gives a read up when the connection is found dead, and never sends anything twice', async () => {
    const fetchMock = silentServer();
    openAlive();
    const read = fate(transport.request('devices.list', {}));
    const change = fate(transport.request('changes.apply', { id: 'c1' }));
    await vi.advanceTimersByTimeAsync(13_000);
    expect(states.at(-1)).toBe('offline');
    expect(read.error).toMatchObject({ name: 'RpcError', code: 'unavailable' });
    expect(change).toEqual({});

    FakeSocket.latest.open();
    FakeSocket.latest.beat();
    for (let passed = 0; passed < CHANGE_AFTER_LOSS_MS - 5_000; passed += 5_000) {
      await vi.advanceTimersByTimeAsync(5_000);
      FakeSocket.latest.beat();
    }
    expect(change, 'its answer may still come over the connection that came back').toEqual({});
    await vi.advanceTimersByTimeAsync(5_000);
    expect(change.error).toMatchObject({ name: 'RpcError', code: 'timeout' });
    expect(change.error?.message).toContain('may have been done or not');
    expect(fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/rpc'))).toHaveLength(2);
  });

  it('does not hold a terminal up for two minutes after a short break', async () => {
    silentServer();
    openAlive();
    const keys = fate(transport.request('terminal.input', { session_id: 's', data: 'x' }));
    const change = fate(transport.request('changes.apply', { id: 'c1' }));
    await vi.advanceTimersByTimeAsync(20_000);
    FakeSocket.latest.open();
    FakeSocket.latest.beat();
    // Twenty seconds gone: what the network still holds comes within as long again.
    const alive = async (ms: number) => {
      for (let passed = 0; passed < ms; passed += 5_000) {
        await vi.advanceTimersByTimeAsync(5_000);
        FakeSocket.latest.beat();
      }
    };
    await alive(25_000);
    expect(keys, 'old keys must not arrive behind new ones').toEqual({});
    await alive(5_000);
    expect(keys.error).toMatchObject({ code: 'timeout' });
    expect(change).toEqual({});
  });

  it('gives up what was waiting when the stream was closed and then nobody answers', async () => {
    silentServer();
    openAlive();
    const read = fate(transport.request('devices.list', {}));
    const change = fate(transport.request('changes.apply', { id: 'c1' }));
    FakeSocket.latest.drop();
    await vi.advanceTimersByTimeAsync(RECONNECT_MIN_MS + CONNECT_MAX_MS);
    expect(read.error).toMatchObject({ code: 'unavailable' });
    expect(change).toEqual({});
    // Further attempts that fail do not put it off.
    await vi.advanceTimersByTimeAsync(CHANGE_AFTER_LOSS_MS);
    expect(change.error).toMatchObject({ code: 'timeout' });
  });

  it('sends nothing over a connection the break has killed', async () => {
    const answered: string[] = [];
    let dead = KEPT_CONNECTIONS - 2;
    vi.stubGlobal(
      'fetch',
      vi.fn<typeof fetch>((url, init) => {
        answered.push(String(url).split('/api/')[1] ?? '');
        if (!String(url).endsWith('/health') || dead-- <= 0) return Promise.resolve(reply({ ok: true, result: 1 }));
        return new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
        });
      }),
    );
    openAlive();
    await vi.advanceTimersByTimeAsync(13_000);
    FakeSocket.latest.open();
    FakeSocket.latest.beat();
    const change = fate(transport.request('changes.apply', { id: 'c1' }));
    await vi.advanceTimersByTimeAsync(PROVE_MS - 1);
    expect(answered).toEqual(Array.from({ length: KEPT_CONNECTIONS }, () => 'health'));
    await vi.advanceTimersByTimeAsync(1);
    expect(change).toEqual({ result: 1 });
    expect(answered.at(-1)).toBe('rpc');
  });

  it('asks a read made in the dark anew when there is light, and lets a change be', async () => {
    const fetchMock = silentServer();
    openAlive();
    await vi.advanceTimersByTimeAsync(13_000);
    const read = fate(transport.request('devices.list', {}));
    const change = fate(transport.request('devices.create', {}));
    await vi.advanceTimersByTimeAsync(1_000);
    const sent = (method: string) => fetchMock.mock.calls.filter(([, init]) => String(init?.body).includes(method));
    expect(sent('devices.list')).toHaveLength(1);

    fetchMock.mockImplementation((_url, init) =>
      String(init?.body).includes('devices.list')
        ? Promise.resolve(reply({ ok: true, result: 7 }))
        : Promise.resolve(reply({ status: 'ok' })),
    );
    FakeSocket.latest.open();
    FakeSocket.latest.beat();
    await vi.advanceTimersByTimeAsync(0);
    expect(read).toEqual({ result: 7 });
    expect(sent('devices.list')).toHaveLength(2);
    expect(change).toEqual({});
    expect(sent('devices.create')).toHaveLength(1);
  });

  it('waits for a change as long as it takes while the connection lives', async () => {
    silentServer();
    openAlive();
    const change = fate(transport.request('config.backup', {}));
    const slowRead = fate(transport.request('locate.host', {}));
    for (let minute = 0; minute < 60; minute += 1) {
      live(60_000);
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(change).toEqual({});
    expect(slowRead).toEqual({});
  });

  it('gives up a read of stored data that nobody answers', async () => {
    silentServer();
    open();
    const read = fate(transport.request('devices.list', {}));
    await vi.advanceTimersByTimeAsync(READ_MS - 1);
    expect(read).toEqual({});
    await vi.advanceTimersByTimeAsync(1);
    expect(read.error).toMatchObject({ code: 'timeout' });
  });

  it('gives an answer that has begun all the time it needs', async () => {
    let finish: (() => void) | undefined;
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode('{"ok":true,'));
        finish = () => {
          controller.enqueue(new TextEncoder().encode('"result":7}'));
          controller.close();
        };
      },
    });
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(body)));
    open();
    const read = fate(transport.request('devices.list', {}));
    await vi.advanceTimersByTimeAsync(10 * READ_MS);
    expect(read).toEqual({});
    finish?.();
    await vi.advanceTimersByTimeAsync(0);
    expect(read).toEqual({ result: 7 });
  });

  /** An answer that comes in pieces, as over a slow line. */
  const slowAnswer = () => {
    let piece: () => void = () => undefined;
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode('{"ok":true,"result":"'));
        piece = () => controller.enqueue(new TextEncoder().encode('xxxx'));
      },
    });
    return { response: new Response(body), piece: () => piece() };
  };

  it('never says offline while a long answer fills a slow line, and does once that stands still, too', async () => {
    const { response, piece } = slowAnswer();
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(response).mockReturnValue(new Promise(() => undefined)));
    const socket = openAlive();
    fate(transport.request('config.search', {}));
    const waiting = fate(transport.request('devices.list', {}));
    // Ten minutes in which the answer comes and the stream waits behind it.
    for (let second = 0; second < 600; second += 1) {
      piece();
      await vi.advanceTimersByTimeAsync(1_000);
    }
    expect(states).toEqual(['connecting', 'online']);
    expect(waiting, 'a call behind it in line is not called slow').toEqual({});
    // The server, which cannot hear a pong either, is told that somebody is here.
    expect(socket.sent.length).toBeGreaterThanOrEqual(600 / 20);

    await vi.advanceTimersByTimeAsync(15_000);
    expect(states.at(-1)).toBe('offline');
  });

  it('does not take the answers to other calls for a sign that the stream lives', async () => {
    vi.stubGlobal('fetch', vi.fn(() => Promise.resolve(reply({ ok: true, result: 1 }))));
    openAlive();
    for (let second = 0; second < 15; second += 1) {
      fate(transport.request('devices.list', {}));
      await vi.advanceTimersByTimeAsync(1_000);
    }
    expect(states).toContain('offline');
  });

  it('gives every change a name of its own, and a read none', async () => {
    const names: (string | null)[] = [];
    vi.stubGlobal(
      'fetch',
      vi.fn<typeof fetch>((_url, init) => {
        names.push(new Headers(init?.headers).get('X-Nocturne-Call'));
        return Promise.resolve(reply({ ok: true, result: 1 }));
      }),
    );
    open();
    for (const method of ['devices.list', 'changes.apply', 'changes.apply']) await transport.request(method, {});
    expect(names[0]).toBeNull();
    expect(names[1]).toMatch(/^[0-9a-f]{32}$/);
    expect(names[2]).toMatch(/^[0-9a-f]{32}$/);
    expect(names[2]).not.toBe(names[1]);
  });

  it('does not keep anybody waiting long for a call made while there is no connection', async () => {
    silentServer();
    openAlive();
    await vi.advanceTimersByTimeAsync(13_000);
    expect(states.at(-1)).toBe('offline');
    const read = fate(transport.request('devices.list', {}));
    const change = fate(transport.request('devices.create', {}));
    await vi.advanceTimersByTimeAsync(READ_WHILE_LOST_MS);
    expect(read.error).toMatchObject({ code: 'unavailable' });
    expect(change).toEqual({});
    await vi.advanceTimersByTimeAsync(CHANGE_WHILE_LOST_MS - READ_WHILE_LOST_MS);
    expect(change.error).toMatchObject({ code: 'timeout' });
  });
});
