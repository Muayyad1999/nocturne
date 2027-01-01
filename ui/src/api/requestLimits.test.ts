import { describe, expect, it } from 'vitest';
import { changes, reads } from './methods.json';
import { requestKind } from './requestLimits';

describe('requestKind', () => {
  it('knows the reads of stored data', () => {
    for (const method of ['devices.list', 'app.methods', 'ai.chats.get', 'alerts.summary', 'logs.query', 'terminal.attach', 'vault.state']) {
      expect(requestKind(method), method).toBe('quick read');
    }
  });

  it('knows reads that may take their time', () => {
    for (const method of ['sftp.list', 'ipam.prefixes', 'config.search', 'topology.path', 'ipam.export']) {
      const expected = method === 'ipam.export' ? 'change' : 'read';
      expect(requestKind(method), method).toBe(expected);
    }
  });

  it('goes by the list the server is tested against', () => {
    expect(reads.filter((method) => requestKind(method) === 'change')).toEqual([]);
    expect(changes.filter((method) => requestKind(method) !== 'change')).toEqual([]);
  });

  it('takes everything else for a change, a method nobody has heard of among them', () => {
    for (const method of [
      'changes.apply',
      'terminal.input',
      'devices.delete',
      'settings.set',
      'config.backup',
      'isp.customer.state',
      'labs.start',
      'ai.send',
      'something.new',
      // Ends like a read, and nobody has said that it is one.
      'devices.purge.list',
      '',
    ]) {
      expect(requestKind(method), method).toBe('change');
    }
  });
});
