/**
 * What the header shows for the current page. A page calls `usePageHeader`
 * once, at the top of its route component.
 *
 * The window title has one writer, `writeTitle`, which builds it from the
 * page's title and the alert mark local alerts put on a hidden tab
 * (`setTitleMark`). With two writers, a page changing its title would wipe
 * the mark, and the mark going would leave the previous page's title behind.
 */

import { useEffect, type ReactNode } from 'react';
import { create } from 'zustand';

export interface Breadcrumb {
  label: string;
  /** Route to go to. The last crumb, the page itself, has none. */
  to?: string;
}

export interface PageHeader {
  /** The page's name: the header's heading and the window title. */
  title: string;
  /** Ancestors of the page, outermost first: `[{ label: 'Devices', to: '/devices' }]`. */
  breadcrumbs?: Breadcrumb[];
  /** Page-level actions shown at the right of the header. */
  actions?: ReactNode;
}

/** The alert mark on the window title: `(!) 2 alerts`, and whether it stands alone. */
export interface TitleMark {
  text: string;
  /**
   * `(!) 2 alerts — Nocturne` instead of `(!) 2 alerts — Devices · Nocturne`:
   * the frame a hidden tab alternates with the page's own title.
   */
  alone: boolean;
}

interface PageHeaderState {
  header: PageHeader | null;
  /** The page's title for the window, or null while no page has set one. */
  pageTitle: string | null;
  mark: TitleMark | null;
}

export const usePageHeaderStore = create<PageHeaderState>(() => ({ header: null, pageTitle: null, mark: null }));

const PRODUCT = 'Nocturne';

/** The window title for a page title and a mark. */
export function windowTitle(pageTitle: string | null, mark: TitleMark | null): string {
  const own = pageTitle ? `${pageTitle} · ${PRODUCT}` : PRODUCT;
  if (!mark) return own;
  return `${mark.text} — ${mark.alone ? PRODUCT : own}`;
}

/** The one place `document.title` is written. */
function writeTitle({ pageTitle, mark }: Pick<PageHeaderState, 'pageTitle' | 'mark'>): void {
  if (typeof document === 'undefined') return;
  const next = windowTitle(pageTitle, mark);
  if (document.title !== next) document.title = next;
}

usePageHeaderStore.subscribe((state, previous) => {
  if (state.pageTitle !== previous.pageTitle || state.mark !== previous.mark) writeTitle(state);
});

/**
 * Puts a mark in front of the window title — `setTitleMark('(!) 2 alerts')`
 * — or takes it away with `null`. With `alone`, the page's title is left out.
 */
export function setTitleMark(text: string | null, options: { alone?: boolean } = {}): void {
  const current = usePageHeaderStore.getState().mark;
  const next = text === null ? null : { text, alone: options.alone ?? false };
  if (current?.text === next?.text && current?.alone === next?.alone) return;
  usePageHeaderStore.setState({ mark: next });
}

/** Sets the header's title, breadcrumbs and actions while the page is mounted. */
export function usePageHeader({ title, breadcrumbs, actions }: PageHeader): void {
  // Breadcrumbs are usually written inline; compare them by content so a new
  // array on every render does not count as a change.
  const crumbs = JSON.stringify(breadcrumbs ?? []);

  useEffect(() => {
    usePageHeaderStore.setState({
      header: { title, breadcrumbs: JSON.parse(crumbs) as Breadcrumb[], actions },
    });
  }, [title, crumbs, actions]);

  useEffect(() => {
    usePageHeaderStore.setState({ pageTitle: title });
  }, [title]);

  useEffect(
    () => () => {
      usePageHeaderStore.setState({ header: null, pageTitle: null });
    },
    [],
  );
}
