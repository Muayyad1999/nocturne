// @vitest-environment happy-dom
/** The whole screen: what stands above its tabs follows the switch in the settings. */

import { afterEach, expect, it, vi } from 'vitest';
import { Route, Routes } from 'react-router';
import MonitoringPage from '.';
import { engine } from './engine.fixture';
import { emit, page } from './pageKit.fixture';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});

afterEach(() => page.close());

it('somebody switches monitoring off, and every screen that shows this page says so at once', async () => {
  const summary = { open: 0, by_severity: {}, monitoring_off: null as { last_look_at: number | null } | null };
  const status = { enabled: true, polls_per_min: 0, last_cycle_ms: 0, problems: [] as unknown[] };
  engine.answers['app.methods'] = ['app.methods', 'monitor.status', 'alerts.summary', 'alerts.list'];
  engine.answers['alerts.summary'] = () => ({ ...summary });
  engine.answers['monitor.status'] = () => ({ ...status });
  for (const list of ['alerts.list', 'devices.list', 'alerts.rules.list', 'notify.channels.list']) engine.answers[list] = [];
  await page.open(
    <Routes>
      <Route path="/monitoring/:tab?" element={<MonitoringPage />} />
    </Routes>,
    '/monitoring/alerts',
  );
  const off = 'Monitoring is switched off: nothing here has been looked at since';
  expect(document.body.textContent).not.toContain(off);
  const last = new Date();
  last.setHours(0, 0, 0, 0);
  summary.monitoring_off = { last_look_at: last.getTime() };
  status.enabled = false;
  await emit('settings.changed', { section: 'monitoring' });
  expect(document.body.textContent).toContain(`${off} 00:00.`);
});
