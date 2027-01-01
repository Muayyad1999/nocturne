/** Where a packet or some traffic goes: a device of the lab, or any address. */

import { useId } from 'react';
import type { NodeView } from '@/api/types/lab';
import { Input } from '@/design/Input';
import { nodeAddress } from './model';

export interface DestinationProps {
  nodes: readonly NodeView[];
  value: string;
  onChange: (value: string) => void;
  size?: 'sm' | 'md';
}

/**
 * A plain field with the devices offered under it, and not a list to choose
 * from: an address outside the lab is as good a destination as any.
 */
export function Destination({ nodes, value, onChange, size = 'md' }: DestinationProps) {
  const list = useId();
  return (
    <>
      <Input
        size={size}
        value={value}
        list={list}
        placeholder="Device or address"
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
      />
      <datalist id={list}>
        {nodes.map((node) => (
          <option key={node.id} value={node.name}>
            {nodeAddress(node)}
          </option>
        ))}
      </datalist>
    </>
  );
}
