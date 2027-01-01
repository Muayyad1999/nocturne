/**
 * `cameras.save` and `cameras.undo`.
 * Source: `crates/nocturne-cameras/src/save/`.
 */

/** Fields `cameras.save` takes; `null` takes one away. */
export type CameraField =
  | 'name'
  | 'kind'
  | 'number'
  | 'address'
  | 'port'
  | 'notes'
  | 'tags'
  | 'also'
  | 'state'
  | 'looks_at'
  | 'shows'
  | 'why'
  | 'keep_days'
  | 'hands_off'
  | 'powered_by'
  | 'ports'
  | 'streams'
  | 'through'
  | 'on_box'
  | 'direct'
  | 'mount'
  | 'label';

export interface CameraEdit {
  device_id: string;
  rev: number;
  set: Partial<Record<CameraField, unknown>>;
}

/** `cameras.save` {@link CameraSaveParams} → {@link CameraSaved} */
export interface CameraSaveParams {
  rows: CameraEdit[];
  title?: string;
}

/** A field somebody else wrote meanwhile; what was typed was not written over it. */
export interface CameraConflict {
  device_id: string;
  field: string;
  now: unknown;
  by: string;
}

/** `cameras.undo` `{step}` → the same */
export interface CameraSaved {
  /** What `cameras.undo` takes; absent where nothing was changed. */
  step?: string;
  rows: { device_id: string; rev: number }[];
  conflicts: CameraConflict[];
  /** Cameras whose address held a login, which was not kept. */
  login_left_out?: string[];
  removed?: string[];
  kept?: string[];
  /** Entries of the vault the step had made and that stay, by name. */
  logins_kept?: string[];
}
