/**
 * The addresses nobody wants offered again, and the way back.
 *
 * The engine keeps one list for every scan (`discovery.ignored`); a find on it
 * is still recorded by a scan, and shown as *Ignored*, but never offered as
 * new and never added. Taking an address off the list (`discovery.unignore`)
 * sends nothing anywhere either.
 */

import { Ban, Undo2 } from 'lucide-react';
import { useState } from 'react';
import type { Ignored } from '@/api/types/discovery';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { plural } from '@/lib/format';
import { compareIp } from '@/lib/net';
import { useIgnored, useUnignore } from './data';
import styles from './Discovery.module.css';

const COLUMNS: TableColumn<Ignored>[] = [
  {
    id: 'address',
    header: 'Address',
    cell: (row) => row.address,
    compare: (a, b) => compareIp(a.address, b.address),
    mono: true,
    required: true,
    width: 180,
  },
  {
    id: 'note',
    header: 'Note',
    cell: (row) => (row.note ? <span title={row.note}>{row.note}</span> : <span className={styles.quiet}>no note</span>),
    sortValue: (row) => row.note,
  },
  {
    id: 'at',
    header: 'Ignored',
    cell: (row) => <TimeAgo at={row.at} />,
    sortValue: (row) => row.at,
    width: 140,
  },
];

export function IgnoreList() {
  const ignored = useIgnored();
  const unignore = useUnignore();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const rows = ignored.data ?? [];
  const chosen = rows.filter((row) => selected.has(row.address)).map((row) => row.address);

  const stopIgnoring = (addresses: string[]) => {
    if (addresses.length === 0) return;
    unignore.mutate(
      { addresses },
      {
        onSuccess: (result) => {
          setSelected(new Set());
          toast.success(`${plural(result.unignored.length, 'address', 'addresses')} will be offered again`, {
            description: 'The next scan that finds them lists them as new.',
          });
        },
      },
    );
  };

  if (ignored.error) {
    return (
      <ErrorState
        title="The ignore list could not be read"
        error={ignored.error}
        onRetry={() => void ignored.refetch()}
      />
    );
  }

  return (
    <div className={styles.ignoreList}>
      <Toolbar>
        <span className={styles.quiet}>
          {ignored.isPending
            ? 'Reading the list…'
            : rows.length === 0
              ? 'Nothing is ignored'
              : `${plural(rows.length, 'address', 'addresses')} never offered as new`}
        </span>
        <ToolbarSpacer />
        <Button
          icon={Undo2}
          disabled={chosen.length === 0}
          loading={unignore.isPending}
          onClick={() => stopIgnoring(chosen)}
        >
          {chosen.length === 0 ? 'Stop ignoring' : `Stop ignoring ${plural(chosen.length, 'address', 'addresses')}`}
        </Button>
      </Toolbar>
      <Table
        id="discovery.ignored"
        aria-label="Ignored addresses"
        columns={COLUMNS}
        rows={rows}
        rowKey={(row) => row.address}
        loading={ignored.isPending}
        selection={{ selected, onChange: setSelected }}
        rowActions={(row) => [
          { label: 'Stop ignoring', icon: Undo2, onSelect: () => stopIgnoring([row.address]) },
        ]}
        defaultSort={{ columnId: 'address', direction: 'asc' }}
        empty={
          <EmptyState
            size="compact"
            icon={Ban}
            title="Nothing is ignored"
            description="Addresses you ignore from a scan's finds are kept here: they are still recorded when a scan meets them, but never offered as new."
          />
        }
        fill
      />
    </div>
  );
}
