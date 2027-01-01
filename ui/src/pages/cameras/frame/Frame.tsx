import type { ReactNode } from 'react';
import { useNavigate } from 'react-router';
import { TabPanel, Tabs } from '@/design/Tabs';
import { LIST } from '../words/list';
import type { CamerasTab } from './registry';
import styles from './frame.module.css';

export interface FrameProps {
  tabs: readonly CamerasTab[];
  current: string;
  children: ReactNode;
}

/** The tabs over a page of Cameras. One alone is no choice and is not shown. */
export function Frame({ tabs, current, children }: FrameProps) {
  const navigate = useNavigate();
  if (tabs.length < 2) return children;
  return (
    <div className={styles.frame}>
      <Tabs
        id="cameras"
        className={styles.tabs}
        aria-label={LIST.title}
        value={current}
        onChange={(id) => {
          const tab = tabs.find((one) => one.id === id);
          if (tab) void navigate(tab.path ? `/cameras/${tab.path}` : '/cameras');
        }}
        tabs={tabs.map(({ id, label }) => ({ id, label }))}
      />
      <TabPanel tabs="cameras" value={current} className={styles.framePanel}>
        {children}
      </TabPanel>
    </div>
  );
}
