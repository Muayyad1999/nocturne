/** What waits to be saved, what else it would change, and the one button. */

import { Save } from 'lucide-react';
import type { Ref } from 'react';
import type { Applied } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Kbd } from '@/design/Kbd';
import { Tooltip } from '@/design/Tooltip';
import { plural } from '@/lib/format';
import { listed } from '../shared/text';
import { When } from '../shared/When';
import styles from './SetBuildings.module.css';

export interface SaveBarProps {
  /** How many rows are changed, and how many of them cannot be saved. */
  count: number;
  held: number;
  /** Those somebody else changed after they were chosen. */
  overtaken: number;
  /** Waiting here too, and no longer in the inventory: left out. */
  gone: number;
  /** When what is on the sheet was left here. */
  leftAt: number | null;
  applied: Applied | undefined;
  /** As the person ticked it; undefined: as the settings say. */
  fillSite: boolean | undefined;
  onFillSite: (fill: boolean) => void;
  onSave: () => void;
  onDiscard: () => void;
  saving: boolean;
  /** Why it could not be checked. */
  error?: string;
  saveRef: Ref<HTMLButtonElement>;
}

export function SaveBar({
  count,
  held,
  overtaken,
  gone,
  leftAt,
  applied,
  fillSite,
  onFillSite,
  onSave,
  onDiscard,
  saving,
  error,
  saveRef,
}: SaveBarProps) {
  const possible = count - held;
  const sites = (applied?.sites ?? []).filter((site) => site.devices > 0);
  const filled = sites.filter((site) => site.fill);
  const devices = sites.reduce((sum, site) => sum + site.devices, 0);

  return (
    <div className={styles.save} role="region" aria-label="Save">
      <div className={styles.saveText}>
        {count === 0 ? (
          <span className={styles.keys}>
            <span>
              <Kbd shortcut="enter" /> takes it and goes down
            </span>
            <span>
              <Kbd shortcut="down" /> leaves it empty
            </span>
            <span>
              <Kbd shortcut="mod+z" /> takes back
            </span>
          </span>
        ) : (
          <span>
            <strong>{plural(count, 'change')}</strong> not saved yet
            {leftAt !== null && (
              <>
                , left here on <When at={leftAt} />
              </>
            )}
            {held > 0 && <span className={styles.held}> · {held} cannot be saved: see the rows with a red mark</span>}
            {overtaken > 0 && (
              <span className={styles.overtakenNote}> · {overtaken} changed by somebody else after you chose</span>
            )}
          </span>
        )}
        {gone > 0 && (
          <span className={styles.touches}>
            {plural(gone, 'thing')} that waited here {gone === 1 ? 'is' : 'are'} not in the list any more, and left out.
          </span>
        )}
        {error && count > 0 && <span className={styles.held}>Could not be checked beforehand: {error}</span>}
        {(applied?.touches ?? []).map((text) => (
          <span key={text} className={styles.touches}>
            {text}
          </span>
        ))}
      </div>

      {devices > 0 && (
        <Tooltip
          content={
            <>
              {sites.map((site) => (
                <span key={site.text} className={styles.siteLine}>
                  {site.text}: {site.devices} of {site.of} have none
                </span>
              ))}
            </>
          }
        >
          <span>
            <Checkbox
              checked={fillSite ?? filled.length === sites.length}
              indeterminate={fillSite === undefined && filled.length > 0 && filled.length < sites.length}
              onChange={(event) => onFillSite(event.target.checked)}
            >
              Write {listed(sites.map((site) => site.text), 2)} into the empty Site of {plural(devices, 'device')}
            </Checkbox>
          </span>
        </Tooltip>
      )}

      <div className={styles.saveButtons}>
        {count + gone > 0 && (
          <Button variant="ghost" onClick={onDiscard} disabled={saving}>
            Throw away
          </Button>
        )}
        <Button
          ref={saveRef}
          variant="primary"
          icon={Save}
          loading={saving}
          disabled={possible === 0}
          title="Ctrl+Enter from any row"
          onClick={onSave}
        >
          {possible === 0 ? 'Save' : `Save ${possible}`}
        </Button>
      </div>
    </div>
  );
}
