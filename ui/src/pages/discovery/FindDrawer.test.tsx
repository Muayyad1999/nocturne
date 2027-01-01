// @vitest-environment happy-dom
/**
 * One find in full. What it says about where an address came from depends on
 * the table that had it: a neighbour table names the device and its port, an
 * ARP cache and a routing table know neither, and a route adds the network
 * that lies behind the address. The finds are the engine's recorded answers.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Found } from '@/api/types/discovery';
import { FindDrawer } from './FindDrawer';
import { CRAWL_LAB_ONLY, CRAWL_MANAGED, CRAWL_NEXT_HOP, SWEEP_NEW } from './recorded.fixture';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
let host: HTMLElement | null = null;

beforeEach(() => {
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

function open(found: Found): void {
  act(() => {
    root?.render(
      <MemoryRouter>
        <FindDrawer found={found} onClose={() => undefined} onAdd={() => undefined} onIgnore={() => undefined} />
      </MemoryRouter>,
    );
  });
}

/** What the section "Who told us" says, label by label. */
function whoToldUs(found: Found): Record<string, string> {
  open(found);
  const section = document.querySelector('section[aria-labelledby="find-told"]');
  const said: Record<string, string> = {};
  for (const label of section?.querySelectorAll('dt') ?? []) {
    said[label.textContent ?? ''] = label.nextElementSibling?.textContent ?? '';
  }
  return said;
}

describe('who told us about an address', () => {
  it('is said with what a neighbour table knows: the device by name, and the port at its end', () => {
    expect(whoToldUs(CRAWL_MANAGED)).toEqual({
      Device: 'Campus/DS1',
      'From its table': 'cdp',
      'On its interface': 'GigabitEthernet1/0/11',
      'Its interface': 'GigabitEthernet0/1',
      'Reported as': 'AS1',
      Capabilities: 'Switch IGMP',
      'Path from the seed': 'Campus/DS1',
    });
  });

  it('is said without what an ARP cache does not have, rather than as something left unsaid', () => {
    expect(whoToldUs(CRAWL_LAB_ONLY)).toEqual({
      Device: 'Campus/DS2',
      'From its table': 'arp',
      'On its interface': 'Vlan30',
      'Path from the seed': 'Campus/DS2',
    });
  });

  it('is said with the network behind it for a next hop, and with no name the table does not give', () => {
    const told = CRAWL_NEXT_HOP.told_by;
    expect(told?.reported_name).toBe('');
    expect(whoToldUs(CRAWL_NEXT_HOP)).toEqual({
      Device: 'Campus/DS1',
      'From its table': 'route',
      'Next hop to': told?.prefix,
      'On its interface': told?.local_interface,
      'Path from the seed': 'Campus/DS1',
    });
    expect(told?.prefix).toMatch(/^[0-9.]+\/[0-9]+$/);
  });

  it('is not there for a host that answered a sweep: nobody told us', () => {
    expect(whoToldUs(SWEEP_NEW)).toEqual({});
  });
});

describe('a find that nothing was sent to', () => {
  it('is not said to have left a question unanswered', () => {
    open(CRAWL_MANAGED);
    const said = document.body.textContent;
    expect(said).toContain('Why it was not probed');
    expect(said).toContain('Nothing was sent to it, so no port was tried.');
    expect(said).toContain('so no SNMP agent was asked');
    expect(said).not.toContain('How it answered');
    expect(said).not.toContain('No SNMP agent answered');
  });
});

describe('what can be done with a find', () => {
  const offered = (found: Found) => {
    open(found);
    return [...document.querySelectorAll('button')]
      .map((button) => button.textContent ?? '')
      .filter((label) => /^(Ignore|Add)/.test(label));
  };

  it('is to add it or to ignore it while it is new', () => {
    expect(offered(SWEEP_NEW)).toHaveLength(2);
  });

  it('is neither for one that is managed, that is ignored, or that exists only in a lab', () => {
    expect(offered(CRAWL_MANAGED)).toEqual([]);
    expect(offered({ ...SWEEP_NEW, ignored: true })).toEqual([]);
    expect(offered(CRAWL_LAB_ONLY)).toEqual([]);
  });
});
