import { lazy, Suspense, useRef } from 'react';
import { Outlet } from 'react-router';
import { ConfirmHost } from '@/design/Dialog';
import { Toaster } from '@/design/Toast';
import styles from './AppShell.module.css';
import { AssistantDock } from './AssistantDock/AssistantDock';
import { useBuiltinCommands, useShellStatusItems } from './builtins';
import { CommandPalette } from './CommandPalette';
import { Header } from './Header';
import { HostKeyDialog } from './HostKeyDialog';
import { useLayout } from './layout';
import { LocalAlerts } from './LocalAlerts/LocalAlerts';
import { Nav } from './Nav';
import { useGlobalShortcuts } from './shortcuts';
import { StatusBar } from './StatusBar';
import { VaultBand, VaultGate } from './VaultGate';

// The shift log's key is rarely the first thing pressed, and what the first
// page loads is counted (`tests/bundle.spec.ts`).
const ShiftLogKey = lazy(() => import('@/pages/ops/ShiftLogKey'));

/**
 * The frame every screen lives in: nav rail, header, the page, the assistant
 * dock and the status bar, plus the layers that float above them.
 */
export function AppShell() {
  const navCollapsed = useLayout((state) => state.navCollapsed);
  const dockOpen = useLayout((state) => state.dockOpen);
  const mainRef = useRef<HTMLElement>(null);

  useGlobalShortcuts();
  useBuiltinCommands();
  useShellStatusItems();

  return (
    <div className={styles.shell} data-nav={navCollapsed ? 'collapsed' : 'expanded'}>
      <button type="button" className={styles.skip} onClick={() => mainRef.current?.focus()}>
        Skip to content
      </button>
      <LocalAlerts />
      <Nav />
      <Header />
      <main ref={mainRef} className={styles.main} tabIndex={-1}>
        <VaultBand />
        <Outlet />
      </main>
      {dockOpen && <AssistantDock />}
      <StatusBar />
      <CommandPalette />
      <Suspense fallback={null}>
        <ShiftLogKey />
      </Suspense>
      <ConfirmHost />
      <HostKeyDialog />
      <VaultGate />
      <Toaster />
    </div>
  );
}
