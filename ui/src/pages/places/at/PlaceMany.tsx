/** *Place…* for what is selected in Devices. */

import { MapPin } from 'lucide-react';
import { useState } from 'react';
import { useHasMethod } from '@/api/hooks';
import { Button } from '@/design/Button';
import { toast } from '@/design/Toast';
import { type Located, PutDevices } from './Where';

export function PlaceMany({ devices }: { devices: readonly Located[] }) {
  const canSet = useHasMethod('places.set') === true;
  const [asked, setAsked] = useState<readonly Located[] | null>(null);
  if (!canSet) return null;
  const real = devices.filter((device) => !device.lab);
  const open = () => {
    if (real.length < devices.length) {
      toast.info(
        real.length === 0 ? 'A device of a lab stands nowhere' : `${devices.length - real.length} of them are of a lab`,
        { description: 'The places here are those of the real network. Simulated devices are left out.' },
      );
    }
    // As it is now: what is ticked may change while the question is open.
    if (real.length > 0) setAsked(real);
  };
  return (
    <>
      <Button size="sm" icon={MapPin} onClick={open}>
        Place…
      </Button>
      {asked && <PutDevices devices={asked} onClose={() => setAsked(null)} />}
    </>
  );
}
