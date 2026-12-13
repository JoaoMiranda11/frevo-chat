import type { Avatar } from './game/HouseCanvas';

export const DEFAULT_CAPACITY = 7;
export const DEFAULT_GRID = { width: 12, height: 12 };
export const CHAT_LOG_LIMIT = 30;

export interface ChatItem {
  user_id: string;
  handle: string;
  text: string;
  sent_at_unix_ms: number;
}

export type ServerEvent =
  | { type: 'snapshot'; house_handle: string; width: number; height: number; capacity: number; avatars: Avatar[] }
  | { type: 'avatar_joined'; avatar: Avatar }
  | { type: 'avatar_left'; user_id: string }
  | { type: 'avatar_moved'; user_id: string; x: number; y: number }
  | ({ type: 'chat' } & ChatItem)
  | { type: 'error'; code: string; message: string };

export interface HouseError {
  code: string;
  message: string;
}

export interface HouseState {
  width: number;
  height: number;
  capacity: number;
  avatars: Avatar[];
  chatLog: ChatItem[];
  error: HouseError | null;
}

type Obj = Record<string, unknown>;

function isObj(v: unknown): v is Obj {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function isStr(v: unknown): v is string {
  return typeof v === 'string';
}

function isInt(v: unknown): v is number {
  return typeof v === 'number' && Number.isInteger(v);
}

function toAvatar(v: unknown): Avatar | null {
  if (!isObj(v)) return null;
  if (!isStr(v.user_id) || !isStr(v.handle) || !isInt(v.x) || !isInt(v.y)) return null;
  return {
    user_id: v.user_id,
    handle: v.handle,
    display_name: isStr(v.display_name) ? v.display_name : '',
    avatar_url: isStr(v.avatar_url) ? v.avatar_url : '',
    x: v.x,
    y: v.y,
  };
}

/** Parses a raw WebSocket payload (string) or an already-decoded value. Returns null if invalid. */
export function parseServerEvent(raw: unknown): ServerEvent | null {
  try {
    const data: unknown = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (!isObj(data) || !isStr(data.type)) return null;
    switch (data.type) {
      case 'snapshot': {
        if (!isInt(data.width) || !isInt(data.height) || data.width <= 0 || data.height <= 0) return null;
        if (!Array.isArray(data.avatars)) return null;
        const avatars: Avatar[] = [];
        for (const item of data.avatars) {
          const a = toAvatar(item);
          if (!a) return null;
          avatars.push(a);
        }
        const capacity = isInt(data.max_galera) && data.max_galera > 0 ? data.max_galera : DEFAULT_CAPACITY;
        return {
          type: 'snapshot',
          house_handle: isStr(data.house_handle) ? data.house_handle : '',
          width: data.width,
          height: data.height,
          capacity,
          avatars,
        };
      }
      case 'avatar_joined': {
        const avatar = toAvatar(data.avatar);
        return avatar ? { type: 'avatar_joined', avatar } : null;
      }
      case 'avatar_left':
        return isStr(data.user_id) ? { type: 'avatar_left', user_id: data.user_id } : null;
      case 'avatar_moved':
        return isStr(data.user_id) && isInt(data.x) && isInt(data.y)
          ? { type: 'avatar_moved', user_id: data.user_id, x: data.x, y: data.y }
          : null;
      case 'chat':
        return isStr(data.user_id) &&
          isStr(data.handle) &&
          isStr(data.text) &&
          typeof data.sent_at_unix_ms === 'number' &&
          Number.isFinite(data.sent_at_unix_ms)
          ? {
              type: 'chat',
              user_id: data.user_id,
              handle: data.handle,
              text: data.text,
              sent_at_unix_ms: data.sent_at_unix_ms,
            }
          : null;
      case 'error':
        return isStr(data.code) && isStr(data.message)
          ? { type: 'error', code: data.code, message: data.message }
          : null;
      default:
        return null;
    }
  } catch {
    return null;
  }
}

export function emptyHouseState(): HouseState {
  return {
    width: DEFAULT_GRID.width,
    height: DEFAULT_GRID.height,
    capacity: DEFAULT_CAPACITY,
    avatars: [],
    chatLog: [],
    error: null,
  };
}

export function applyServerEvent(state: HouseState, ev: ServerEvent): HouseState {
  switch (ev.type) {
    case 'snapshot':
      return { ...state, width: ev.width, height: ev.height, capacity: ev.capacity, avatars: ev.avatars, error: null };
    case 'avatar_joined':
      return { ...state, avatars: [...state.avatars.filter((a) => a.user_id !== ev.avatar.user_id), ev.avatar] };
    case 'avatar_left':
      return { ...state, avatars: state.avatars.filter((a) => a.user_id !== ev.user_id) };
    case 'avatar_moved':
      return {
        ...state,
        avatars: state.avatars.map((a) => (a.user_id === ev.user_id ? { ...a, x: ev.x, y: ev.y } : a)),
      };
    case 'chat': {
      const { type: _type, ...item } = ev;
      return { ...state, chatLog: [...state.chatLog, item].slice(-CHAT_LOG_LIMIT) };
    }
    case 'error':
      return { ...state, error: { code: ev.code, message: ev.message } };
  }
}
