/** The pages of Places on top of each of them. */

import { Smartphone } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link, NavLink, useParams } from 'react-router';
import { useRpc } from '@/api/hooks';
import { Badge } from '@/design/Badge';
import { Icon } from '@/design/Icon';
import { formatCount } from '@/lib/format';
import { PAGES, pagesOf } from './pages';
import { useReviewCount } from './review/useReviewCount';
import styles from './SectionNav.module.css';

export function SectionNav({ children }: { children?: ReactNode }) {
  const methods = useRpc<string[]>('app.methods');
  const findings = useReviewCount();
  const { '*': rest = '' } = useParams();
  // The tree and everything in it is current wherever no other page is: all
  // addresses here begin alike, so a router cannot tell.
  const isTree = !PAGES.some((page) => page.path === rest.split('/')[0]);
  const tabs = pagesOf(methods.data)
    .flatMap((page) => (page.tab ? [{ path: page.path, ...page.tab }] : []))
    .sort((a, b) => a.order - b.order);
  return (
    <div className={styles.bar}>
      <nav aria-label="Places" className={styles.nav}>
        <Link to="/places" className={styles.link} aria-current={isTree ? 'page' : undefined}>
          Places
        </Link>
        {tabs.map(({ path, label }) => (
          <NavLink key={path} to={`/places/${path}`} className={styles.link}>
            {label}
            {path === 'review' && findings !== undefined && findings > 0 && (
              <Badge tone="warn">{formatCount(findings)}</Badge>
            )}
          </NavLink>
        ))}
      </nav>
      <div className={styles.actions}>
        {children}
        {/* Shown where the window is as narrow as a telephone. */}
        <Link to="/go/find" className={styles.phone}>
          <Icon icon={Smartphone} size={16} /> Find, large
        </Link>
      </div>
    </div>
  );
}
