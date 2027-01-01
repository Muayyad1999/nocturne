/** Settings of cameras: one group a delivery, found by itself. */

import { useRpc } from '@/api/hooks';
import { SETTING_GROUPS } from '@/pages/cameras/settings/groups';

export function Cameras() {
  const methods = useRpc<string[]>('app.methods');
  return (
    <>
      {SETTING_GROUPS.filter(
        (group) => !group.requires || (methods.data?.includes(group.requires) ?? false),
      ).map((group) => (
        <group.Body key={group.id} />
      ))}
    </>
  );
}
