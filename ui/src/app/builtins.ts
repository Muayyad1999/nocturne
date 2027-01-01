/**
 * What the shell itself contributes: navigation and view commands, and the
 * engine and version items of the status bar.
 */

import { Component, PanelLeft, Sparkles, SunMoon } from 'lucide-react';
import { useEffect } from 'react';
import { useNavigate } from 'react-router';
import { useConnection } from '@/api/connection';
import { useRpc } from '@/api/hooks';
import type { ConnectionState, TransportKind } from '@/api/transport';
import type { ProfileList } from '@/api/types/core';
import { useTheme } from '@/design/theme';
import { formatCount, plural } from '@/lib/format';
import { registerCommand } from './CommandPalette/commands';
import { visibleDestinations } from './destinations';
import { useLayout } from './layout';
import { useStatusItem, type StatusItem } from './StatusBar/statusItems';

/** Registers "Go to …" for every destination and the view toggles. */
export function useBuiltinCommands(): void {
  const navigate = useNavigate();
  // A destination the build cannot reach is not offered here either, so the
  // palette never navigates to a screen that says the feature is missing.
  const methods = useRpc<string[]>('app.methods');
  const destinations = visibleDestinations(methods.data);
  const reachable = destinations.map((item) => item.id).join(',');

  useEffect(() => {
    const unregister = [
      ...destinations.map((item) =>
        registerCommand({
          id: `nav.${item.id}`,
          title: `Go to ${item.label}`,
          group: 'Navigate',
          keywords: item.keywords,
          icon: item.icon,
          run: () => void navigate(item.path),
        }),
      ),
      registerCommand({
        id: 'view.assistant',
        title: 'Toggle assistant',
        group: 'View',
        keywords: ['ai', 'chat', 'dock'],
        shortcut: 'mod+j',
        icon: Sparkles,
        run: () => useLayout.getState().toggleDock(),
      }),
      registerCommand({
        id: 'view.navigation',
        title: 'Toggle navigation',
        group: 'View',
        keywords: ['sidebar', 'rail', 'collapse', 'expand'],
        shortcut: 'mod+b',
        icon: PanelLeft,
        run: () => useLayout.getState().toggleNav(),
      }),
      registerCommand({
        id: 'view.theme',
        title: 'Toggle theme',
        group: 'View',
        keywords: ['night', 'day', 'dark', 'light', 'appearance'],
        icon: SunMoon,
        run: () => useTheme.getState().toggleTheme(),
      }),
    ];
    if (import.meta.env.DEV) {
      unregister.push(
        registerCommand({
          id: 'nav.dev.components',
          title: 'Go to Component showcase',
          group: 'Navigate',
          keywords: ['design system', 'dev', 'storybook'],
          icon: Component,
          run: () => void navigate('/dev/components'),
        }),
      );
    }
    return () => {
      for (const off of unregister) off();
    };
    // `reachable` is the list as a string, so the commands are registered
    // again when `app.methods` answers and not on every render.
  }, [navigate, reachable]);
}

function engineStatus(state: ConnectionState, transport: TransportKind | null): StatusItem {
  const base = { id: 'engine', order: 0 } as const;
  if (state === 'offline') {
    return { ...base, tone: 'crit', label: 'Engine offline', detail: 'The connection was lost. Reconnecting…' };
  }
  if (state === 'connecting') {
    return { ...base, tone: 'idle', label: 'Connecting to engine…' };
  }
  if (transport === 'mock') {
    return {
      ...base,
      tone: 'maint',
      label: 'Mock engine',
      detail: 'No engine is connected: data comes from the mock transport (src/dev/mocks).',
    };
  }
  return {
    ...base,
    tone: 'ok',
    label: 'Engine online',
    detail: transport === 'tauri' ? 'Connected to the built-in engine' : 'Connected to the Nocturne server',
  };
}

/** Keeps the engine and version items of the status bar current. */
export function useShellStatusItems(): void {
  const state = useConnection((connection) => connection.state);
  const transport = useConnection((connection) => connection.transport);
  useStatusItem(engineStatus(state, transport));
  useStatusItem(useOlderTypes());
  useStatusItem({
    id: 'version',
    side: 'right',
    order: 100,
    label: `Nocturne ${__APP_VERSION__}`,
    detail: 'Version of this interface',
  });
}

/**
 * Device types of a person that do not load any more, or are older than the
 * rules for what runs without an approval. It stands here from the first start on, because nobody opens
 * Settings to look for it.
 */
function useOlderTypes(): StatusItem | null {
  const navigate = useNavigate();
  const types = useRpc<ProfileList>('profiles.list', undefined, {
    invalidateOn: ['profiles.changed'],
  });
  const broken = types.data?.problems.filter((problem) => problem.origin === 'user').length ?? 0;
  const count = broken + (types.data?.outdated.length ?? 0);
  if (count === 0) return null;
  return {
    id: 'older-types',
    order: 90,
    tone: 'warn',
    label: `${plural(count, 'device type')} to check`,
    detail:
      broken > 0
        ? `Written by you; ${formatCount(broken)} of them cannot be used until repaired. Opens Settings.`
        : 'Written by you, before the rules for what may run without an approval were repaired. Opens Settings.',
    onSelect: () => navigate('/settings/device-types'),
  };
}
