import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { TwinNode, TwinResult } from '@/api/types/lab';
import { TwinReport } from './TwinDrawer';

const NODE: TwinNode = {
  device_id: 'd1',
  device: 'south-core',
  node: 'SOUTH-CORE',
  model: 'switch-l3',
  model_label: 'Layer-3 switch (24 × GE + 4 × 10GE)',
  config_source: 'running',
  config_at: 1,
  read_at: 1,
  config_lines: 207,
  accepted: 207,
  rejected: [],
  missing: [],
  interfaces_mapped: [],
  interfaces_unmapped: [],
  copy: {
    node: 'SOUTH-CORE',
    device_id: 'd2',
    problems: [],
    tables: [
      { kind: 'vlans', command: 'show vlan brief', known: true, same: 14, explained: 0, different: 0 },
    ],
  },
};

const text = (result: Partial<TwinResult>) =>
  renderToStaticMarkup(
    <TwinReport
      result={{ lab_id: 'l1', name: 'Twin', nodes: [NODE], links: [], refused: [], ...result }}
    />,
  )
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ');

describe('what is said of a finished twin', () => {
  it('never says how many lines were taken without what is missing', () => {
    const shown = text({ nodes: [{ ...NODE, missing: ['VLAN 998 without its name'] }] });
    expect(shown).toContain(
      'It took 207 of 207 lines of the running configuration, and does not have: VLAN 998 without its name',
    );
    expect(text({})).toContain('It took 207 of 207 lines of the running configuration.');
  });

  it('calls a model what people call it', () => {
    expect(text({})).toContain('Layer-3 switch');
    expect(text({})).not.toContain('switch-l3');
  });

  it('says when a copy is ready, and when its console had to be opened', () => {
    expect(text({})).toContain('Ready to work with');
    const copy = { ...NODE.copy!, opened: 'login failed: % Login invalid' };
    const shown = text({ nodes: [{ ...NODE, copy }] });
    expect(shown).not.toContain('Ready to work with');
    expect(shown).toContain('its console was opened');
    expect(shown).toContain('% Login invalid');
  });

  it('does not call a copy ready that understood nothing of its configuration', () => {
    const shown = text({ nodes: [{ ...NODE, config_lines: 4, accepted: 0 }] });
    expect(shown).toContain('It took 0 of 4 lines');
    expect(shown).not.toContain('Ready to work with');
    expect(shown).toContain('an empty device of this name');
  });

  it('says that a lab is there and does not run, and that its copies are read later', () => {
    const shown = text({ nodes: [{ ...NODE, copy: null }], not_started: '8 labs run already' });
    expect(shown).toContain('it does not run: 8 labs run already');
    expect(shown).toContain('read and backed up when it is started');
  });

  it('names a device that could not be copied, with the reason', () => {
    const refused = [{ device_id: 'd9', device: 'north-sw', reason: 'connection refused' }];
    expect(text({ refused })).toContain('north-sw : connection refused');
  });
});
