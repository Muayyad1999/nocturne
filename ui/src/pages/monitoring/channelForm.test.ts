import { describe, expect, test } from 'vitest';
import { RpcError } from '@/api/errors';
import type { EmailSettings } from '@/api/types/monitor';
import { channelSaveParams, refusalField, type ChannelForm } from './channelForm';

const email: EmailSettings = {
  host: 'smtp.example.net',
  port: 587,
  starttls: 'auto',
  username: 'noc',
  from: 'nocturne@example.net',
  to: ['noc@example.net'],
};

function form(patch: Partial<ChannelForm> = {}): ChannelForm {
  return {
    name: ' Night shift ',
    kind: 'webhook',
    enabled: true,
    min_severity: 'info',
    email,
    secret: undefined,
    own_network: false,
    ...patch,
  };
}

describe('what the channel form sends', () => {
  test('a webhook says whether its receiver is on your own network, and sends its URL only when typed', () => {
    expect(channelSaveParams(form({ own_network: true }))).toEqual({
      name: 'Night shift',
      kind: 'webhook',
      enabled: true,
      min_severity: 'info',
      own_network: true,
    });
    expect(channelSaveParams(form({ id: 'c1', secret: 'http://10.0.0.5/hook' }))).toMatchObject({
      id: 'c1',
      url: 'http://10.0.0.5/hook',
      own_network: false,
    });
    // An empty string is "clear it", which the backend refuses for a webhook
    // and says so beside the field.
    expect(channelSaveParams(form({ secret: '' }))).toMatchObject({ url: '' });
  });

  test('an e-mail channel sends its settings and password, and never the own-network mark', () => {
    // Ticked on a webhook and then switched to e-mail: the mark is about a
    // webhook's receiver, and the backend refuses it on e-mail.
    const params = channelSaveParams(form({ kind: 'email', secret: 'hunter2', own_network: true }));
    expect(params).toEqual({
      name: 'Night shift',
      kind: 'email',
      enabled: true,
      min_severity: 'info',
      email,
      password: 'hunter2',
    });
    expect('own_network' in params).toBe(false);
    expect('url' in params).toBe(false);
  });
});

describe('which field a refusal belongs beside', () => {
  test('a refusal that names a field of the form goes beside it', () => {
    const refusal = new RpcError('invalid', 'the webhook URL is http://, …', { field: 'url' });
    expect(refusalField(refusal)).toBe('url');
    expect(refusalField(new RpcError('invalid', 'STARTTLS…', { field: 'starttls' }))).toBe('starttls');
  });

  test('anything else stays at the top of the form, where it is still read', () => {
    expect(refusalField(null)).toBeNull();
    expect(refusalField(new RpcError('invalid', 'no field'))).toBeNull();
    expect(refusalField(new RpcError('invalid', 'odd', { field: 'colour' }))).toBeNull();
    expect(refusalField(new RpcError('invalid', 'odd', 'url'))).toBeNull();
    // Only a refusal of what was typed belongs to a field: an engine that
    // could not save is not the URL's fault.
    expect(refusalField(new RpcError('internal', 'disk full', { field: 'url' }))).toBeNull();
  });
});
