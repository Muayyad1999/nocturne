/**
 * The Devices toolbar's way into discovery.
 *
 * It lives with the discovery screen so the Devices page carries one line
 * for it, and it is not there at all in a build without discovery: a button
 * to a screen that says "not in this build" is a dead end.
 */

import { Radar } from 'lucide-react';
import { useNavigate } from 'react-router';
import { useHasMethod } from '@/api/hooks';
import { Button } from '@/design/Button';

export function DiscoverButton() {
  const navigate = useNavigate();
  if (useHasMethod('discovery.scan') !== true) return null;
  return (
    <Button icon={Radar} onClick={() => void navigate('/discovery')}>
      Discover
    </Button>
  );
}
