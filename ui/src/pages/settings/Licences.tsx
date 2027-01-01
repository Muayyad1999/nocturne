/**
 * What Nocturne ships that others made, each with the text of its licence.
 *
 * These projects let their work be used on one condition: that their licence
 * comes with it. So the text itself is here, and not only its name.
 */

import interLicence from '@fontsource-variable/inter/LICENSE?raw';
import monoLicence from '@fontsource-variable/jetbrains-mono/LICENSE?raw';
import { useRpc } from '@/api/hooks';
import type { LicencesResult, LicensedComponent } from '@/api/types/core';
import { CodeBlock } from '@/design/CodeBlock';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import lucideLicence from '../../../node_modules/lucide-react/LICENSE?raw';
import { Group } from './parts';
import styles from './Settings.module.css';

/** What the interface is made of; the engine does not know it. */
const IN_THE_INTERFACE: readonly LicensedComponent[] = [
  {
    id: 'inter',
    what: 'the font Inter',
    licence: 'OFL-1.1',
    link: 'https://github.com/rsms/inter',
    text: interLicence,
  },
  {
    id: 'jetbrains_mono',
    what: 'the font JetBrains Mono',
    licence: 'OFL-1.1',
    link: 'https://github.com/JetBrains/JetBrainsMono',
    text: monoLicence,
  },
  {
    id: 'lucide',
    what: 'the icons of Lucide',
    licence: 'ISC',
    link: 'https://github.com/lucide-icons/lucide',
    text: lucideLicence,
  },
];

export function Licences() {
  const licences = useRpc<LicencesResult>('system.licences');
  const components = [...(licences.data?.components ?? []), ...IN_THE_INTERFACE];

  return (
    <Group
      title="Licences"
      description="Nocturne uses the work of these projects. Open one to read its licence. The program libraries it is built from are named in the files Cargo.lock and pnpm-lock.yaml of its source."
    >
      {licences.isError && (
        <ErrorState
          title="The engine did not say what it ships"
          error={licences.error}
          onRetry={() => void licences.refetch()}
        />
      )}
      {licences.isPending && <Skeleton height={120} shape="block" />}
      <ul className={styles.licences} aria-label="Licences">
        {components.map((component) => (
          <li key={component.id}>
            <details>
              <summary>
                {component.what} <span className={styles.muted}>{component.licence}</span>
              </summary>
              <CodeBlock
                code={component.text}
                title={component.link ?? component.licence}
                copyable
                wrap
                maxHeight={320}
              />
            </details>
          </li>
        ))}
      </ul>
    </Group>
  );
}
