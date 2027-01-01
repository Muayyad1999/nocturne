import { describe, expect, it } from 'vitest';
import { COLUMNS } from '../frame/parts';
import { rowOf, whereOf } from '../testing';
import { stays } from '../offers';
import { carrierLine } from '../words/list';
import { partsOfLine } from '../words/place';
import { sheetOf, separatorOf } from './export';
import { filterOf, isFiltered, paramsOf, withPart } from './filter';
import { groupsOf } from './group';
import { linesOf } from './PasteSelection';

const nobody = () => undefined;

describe('the address of the list', () => {
  it('tells the cameras without a building from a list that is not filtered', () => {
    const without = filterOf(new URLSearchParams('place='));
    expect(isFiltered(without)).toBe(true);
    expect(paramsOf(without, undefined)).toEqual({ place: '' });
    expect(isFiltered(filterOf(new URLSearchParams('q=&by=tag')))).toBe(false);
  });

  it('asks for nobody, and not for everybody, where a list of this window is gone', () => {
    // The address of it was kept or sent, the list itself was not.
    expect(paramsOf(filterOf(new URLSearchParams('shown=l9')), undefined)).toEqual({ ids: [] });
  });

  it('keeps the other parts when one is set or taken away', () => {
    const search = withPart(new URLSearchParams('q=gate&by=tag'), 'word', 'silent');
    expect(search.toString()).toBe('q=gate&by=tag&word=silent');
    expect(withPart(search, 'q', null).toString()).toBe('by=tag&word=silent');
  });
});

describe('the line of a place', () => {
  it('is cut behind the port and never before it', () => {
    const line = 'SW-B2 Gi1/0/7, alone there: directly, or through something nobody can read';
    expect(partsOfLine(whereOf(), line)).toEqual([
      'SW-B2 ',
      'Gi1/0/7',
      ', alone there: directly, or through something nobody can read',
    ]);
    const attic = whereOf({ box: { name: 'ATTIC-B', port: '3' } });
    expect(partsOfLine(attic, 'port 3 (list, today)')).toEqual(['', 'port 3', ' (list, today)']);
    expect(partsOfLine(whereOf({ switch: undefined }), 'In no table.')).toBeNull();
  });

  it('opens its form over the list as it is filtered', () => {
    const here = { pathname: '/cameras', search: '?place=Building+B&by=tag' };
    expect(stays(here, '/cameras?box=core&port=Gi1%2F0%2F8')).toBe(
      '/cameras?place=Building+B&by=tag&box=core&port=Gi1%2F0%2F8',
    );
    // A group of the coverage is another list, and another page is another page.
    expect(stays(here, '/cameras?group=behind')).toBe('/cameras?group=behind');
    expect(stays({ pathname: '/cameras/c/gate', search: '?edit=1' }, '/cameras?box=core')).toBe('/cameras?box=core');
  });
});

describe('the headings', () => {
  const box = (port?: string) =>
    whereOf({
      word: port ? 'box_port' : 'box',
      box: { device_id: 'attic', name: 'ATTIC-B', port },
      switch: { device_id: 'sw-b2', name: 'SW-B2', port: 'Gi1/0/12' },
    });

  it('stand by building and box, with what is not known at the end', () => {
    const rows = [
      rowOf('Lost', { where: whereOf({ word: 'never', building: undefined, switch: undefined }) }),
      rowOf('Roof', { where: box() }),
      rowOf('Shed', { where: whereOf({ building: undefined }) }),
      rowOf('Gate'),
    ];
    expect([...groupsOf(rows, 'place', nobody).values()].map((one) => [one.title, one.sub])).toEqual([
      ['Building B', 'ATTIC-B'],
      ['Building B', 'SW-B2'],
      ['Building not known', 'SW-B2'],
      ['Place not known', undefined],
    ]);
  });

  it('say of a switch that cannot be asked where it hangs and how many ports are known', () => {
    expect(carrierLine([rowOf('Roof', { where: box('3') }), rowOf('Yard', { where: box() })])).toBe(
      'cannot be asked itself, on SW-B2 Gi1/0/12; 1 port known',
    );
    expect(carrierLine([rowOf('Gate')])).toBe('');
  });

  it('put cameras without a maker, an address or a recorder under words and not under nothing', () => {
    for (const by of ['model', 'network', 'recorder', 'tag'] as const) {
      const [only] = [...groupsOf([rowOf('Gate')], by, nobody).values()];
      expect(only?.title).not.toBe('');
      expect(only?.unknown).toBe(true);
    }
  });

  it('take the network from the address in both families', () => {
    const names = [...groupsOf(
      [rowOf('A', { address: '192.0.2.14' }), rowOf('B', { address: '2001:db8:0:1::14' })],
      'network',
      nobody,
    ).values()].map((one) => one.title);
    expect(names).toEqual(['192.0.2.…', '2001:db8:0:1:…']);
  });
});

describe('the export', () => {
  const rows = [
    rowOf('=HYPERLINK("http://192.0.2.1")', { number: 14, address: '192.0.2.14' }),
    rowOf('Roof; north', { where: whereOf({ word: 'never', line: 'Seen by no switch', building: undefined }) }),
    rowOf('Hidden'),
  ];
  const view = {
    columns: ['number', 'name', 'building', 'address'],
    keys: [rows[1]!.device_id, rows[0]!.device_id],
  };

  it('is the list as it stands on the screen, with words for what is not known', () => {
    const [head, first, second, end] = sheetOf(rows, COLUMNS, view, null, ';').split('\r\n');
    expect(head).toBe('\uFEFFNo.;Name;Building;Address');
    expect(first).toBe(';"Roof; north";Not known;No address');
    expect(second?.startsWith('14;')).toBe(true);
    expect(end).toBe('');
  });

  it('makes no program of a name that wants to be one', () => {
    const sheet = sheetOf(rows, COLUMNS, view, null, ',');
    expect(sheet).toContain(`"'=HYPERLINK(""http://192.0.2.1"")"`);
    expect(sheet).not.toMatch(/(^|[,;"\n])=HYPERLINK/);
  });

  it('holds the chosen ones only, where some are chosen', () => {
    const sheet = sheetOf(rows, COLUMNS, view, new Set([rows[1]!.device_id, rows[2]!.device_id]), ',');
    expect(sheet.trim().split('\r\n')).toHaveLength(2);
    expect(sheet).toContain('Roof');
  });

  it('puts between the cells what the spreadsheets of the region take apart', () => {
    expect(separatorOf('de-DE')).toBe(';');
    expect(separatorOf('en-US')).toBe(',');
  });
});

describe('a pasted selection', () => {
  it('is one thing a line, or one line with signs between', () => {
    expect(linesOf('Gate\r\n\r\n 14 \n')).toEqual(['Gate', '14']);
    expect(linesOf('14, 15;16')).toEqual(['14', '15', '16']);
    expect(linesOf('Gate, north\nYard')).toEqual(['Gate, north', 'Yard']);
  });
});
