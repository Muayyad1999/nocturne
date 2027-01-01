/**
 * The frame of every page of the phone: on top the way back, which leads one
 * layer up and not to wherever one came from; below, what the page is for as
 * one large button, and the bar.
 */

import { ChevronLeft, LayoutGrid, WifiOff } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import { Link, useLocation } from 'react-router';
import { useConnection } from '@/api/connection';
import { useRpc } from '@/api/hooks';
import { usePageHeader } from '@/app/Header';
import { ConfirmHost } from '@/design/Dialog';
import { Icon } from '@/design/Icon';
import { Toaster } from '@/design/Toast';
import { barOf } from '../pages';
import styles from './GoFrame.module.css';

/** Dialogs and messages are drawn outside the frame, and are of the phone too. */
export function useGoDocument(): void {
  useEffect(() => {
    document.documentElement.dataset.go = '';
    return () => {
      delete document.documentElement.dataset.go;
    };
  }, []);
}

export interface GoFrameProps {
  title: string;
  /** One layer up; missing on the page one begins with. */
  back?: { to: string; label: string };
  /** What the page is for: one button, as wide as the phone. */
  main?: ReactNode;
  children: ReactNode;
}

export function GoFrame({ title, back, main, children }: GoFrameProps) {
  // The name of the tab, as of every other page.
  usePageHeader({ title });
  const methods = useRpc<string[]>('app.methods');
  const isOffline = useConnection((connection) => connection.state) === 'offline';
  const { pathname } = useLocation();
  const body = useRef<HTMLElement>(null);
  const bar = barOf(methods.data);

  // Another page begins at its top, and a reader begins with its name.
  useEffect(() => {
    body.current?.scrollTo?.({ top: 0 });
  }, [pathname]);

  return (
    <div className={styles.frame}>
      <header className={styles.top}>
        {back ? (
          <Link className={styles.key} to={back.to} aria-label={`Back to ${back.label}`}>
            <Icon icon={ChevronLeft} size={22} />
          </Link>
        ) : (
          <span className={styles.edge} />
        )}
        <h1>
          <bdi>{title}</bdi>
        </h1>
        <Link className={styles.key} to="/" aria-label="All of Nocturne">
          <Icon icon={LayoutGrid} size={20} />
        </Link>
      </header>
      {isOffline && (
        <p className={styles.offline} role="status">
          <Icon icon={WifiOff} size={16} />
          No connection to Nocturne. What stands here is from before.
        </p>
      )}
      <main ref={body} className={styles.body}>
        {children}
      </main>
      <footer className={styles.bottom}>
        {main && <div className={styles.main}>{main}</div>}
        {bar.length > 0 && (
          <nav className={styles.bar} aria-label="Pages for the phone">
            {bar.map((page) => (
              <Link
                key={page.path}
                to={`/go/${page.path}`}
                aria-current={pathname === `/go/${page.path}` ? 'page' : undefined}
              >
                {page.bar && <Icon icon={page.bar.icon} size={20} />}
                {page.bar?.label}
              </Link>
            ))}
          </nav>
        )}
      </footer>
      <ConfirmHost />
      <Toaster />
    </div>
  );
}
