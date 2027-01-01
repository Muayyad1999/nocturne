import { useEffect, useState } from 'react';
import { useGate, useVault } from '@/app/VaultGate';

/**
 * Whether what an address asks for may be opened: not while Nocturne asks for
 * the master password.
 *
 * Whichever of two such layers opens last lies on top. A form that an address
 * opens on a fresh start would cover the question, and its own way to the
 * password would lead to a question nobody can see. Once answered it stays
 * answered here: a vault that is locked later takes no open form away.
 */
export function useAfterTheVault(): boolean {
  const vault = useVault();
  const asking = useGate()?.state === 'asking';
  const [free, setFree] = useState(false);
  const mayOpen = !vault.isPending && !asking;
  useEffect(() => {
    if (mayOpen) setFree(true);
  }, [mayOpen]);
  return free;
}
