import { Cctv } from 'lucide-react';
import { useNavigate } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { CameraList } from '@/api/types/cameras/list';
import type { Finder } from './index';

const MOST = 6;

/** `mod+K · 14 · Enter` opens camera 14. */
export const finder: Finder = {
  title: 'Cameras',
  useFound: (query) => {
    const navigate = useNavigate();
    const methods = useRpc<string[]>('app.methods');
    const q = query.trim();
    const enabled = q !== '' && (methods.data?.includes('cameras.list') ?? false);
    const found = useRpc<CameraList>('cameras.list', { q, limit: MOST }, { enabled });
    return {
      pending: enabled && found.isPending,
      first: /\d/.test(q),
      commands: (enabled ? (found.data?.rows ?? []) : []).map((row) => ({
        id: `cameras.open.${row.device_id}`,
        title: row.number === undefined ? row.name : `${row.number} · ${row.name}`,
        // No camera is named without its place, here either.
        group: row.where.line,
        icon: Cctv,
        run: () => void navigate(`/cameras/c/${row.device_id}`),
      })),
    };
  },
};
