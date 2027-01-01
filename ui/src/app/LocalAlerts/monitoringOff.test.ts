import { expect, it } from 'vitest';
import { monitoringOffWords } from './monitoringOff';
import { reachable } from './reach';

it('says since when nobody has looked, on this computer’s clock, and no time where nothing ever did', () => {
  const at = new Date(2026, 11, 5, 14, 2, 40).getTime();
  const now = new Date(2026, 11, 5, 18, 0).getTime();
  const since = 'Monitoring is switched off: nothing here has been looked at since';
  expect(monitoringOffWords({ last_look_at: at }, now)).toBe(`${since} 14:02`);
  expect(monitoringOffWords({ last_look_at: at }, now + 86_400_000)).toBe(`${since} 14:02 on 2026-12-05`);
  expect(monitoringOffWords({ last_look_at: null }, now)).toBe('Monitoring is switched off: nothing here is being looked at');
  const end = reachable({ acknowledged: () => {}, readAgain: () => {}, toLocal: (engine) => engine + 10 * 60_000 });
  expect(monitoringOffWords({ last_look_at: at }, now)).toBe(`${since} 14:12`);
  end();
});
