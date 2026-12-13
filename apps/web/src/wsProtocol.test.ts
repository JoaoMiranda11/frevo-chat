import { describe, expect, it } from 'vitest';
import {
  CHAT_LOG_LIMIT,
  SessionGuard,
  handleFrame,
  applyServerEvent,
  emptyHouseState,
  parseServerEvent,
  type ServerEvent,
} from './wsProtocol';

const avatar = (id: string, x = 1, y = 2) => ({
  user_id: id,
  handle: `h_${id}`,
  display_name: `N ${id}`,
  avatar_url: '',
  x,
  y,
});

const snapshotJson = (extra: object = {}) =>
  JSON.stringify({
    type: 'snapshot',
    house_handle: 'casa',
    width: 10,
    height: 8,
    max_galera: 5,
    avatars: [avatar('a')],
    ...extra,
  });

function must(raw: unknown): ServerEvent {
  const ev = parseServerEvent(raw);
  expect(ev).not.toBeNull();
  return ev as ServerEvent;
}

describe('parseServerEvent', () => {
  it('rejects malformed JSON', () => {
    expect(parseServerEvent('{not json')).toBeNull();
    expect(parseServerEvent('')).toBeNull();
  });

  it('rejects null and non-objects', () => {
    expect(parseServerEvent('null')).toBeNull();
    expect(parseServerEvent(null)).toBeNull();
    expect(parseServerEvent(undefined)).toBeNull();
    expect(parseServerEvent('42')).toBeNull();
    expect(parseServerEvent('"text"')).toBeNull();
    expect(parseServerEvent('[1,2]')).toBeNull();
    expect(parseServerEvent(7)).toBeNull();
  });

  it('rejects unknown type', () => {
    expect(parseServerEvent('{"type":"nope"}')).toBeNull();
    expect(parseServerEvent('{}')).toBeNull();
  });

  it('parses a snapshot with capacity', () => {
    const ev = must(snapshotJson());
    expect(ev).toMatchObject({ type: 'snapshot', width: 10, height: 8, capacity: 5 });
  });

  it('requires house_handle and a positive integer max_galera in a snapshot', () => {
    const noHandle = JSON.parse(snapshotJson());
    delete noHandle.house_handle;
    expect(parseServerEvent(JSON.stringify(noHandle))).toBeNull();
    const noCap = JSON.parse(snapshotJson());
    delete noCap.max_galera;
    expect(parseServerEvent(JSON.stringify(noCap))).toBeNull();
    expect(parseServerEvent(snapshotJson({ max_galera: 5.5 }))).toBeNull();
    expect(parseServerEvent(snapshotJson({ max_galera: 0 }))).toBeNull();
  });

  it('requires string profile fields on avatars and integer chat timestamps', () => {
    const { display_name: _d, ...noName } = avatar('z');
    expect(parseServerEvent(JSON.stringify({ type: 'avatar_joined', avatar: noName }))).toBeNull();
    expect(parseServerEvent(JSON.stringify({ type: 'avatar_joined', avatar: { ...avatar('z'), avatar_url: 3 } }))).toBeNull();
    expect(
      parseServerEvent('{"type":"chat","user_id":"a","handle":"h","text":"t","sent_at_unix_ms":1.5}'),
    ).toBeNull();
  });

  it('rejects a snapshot with a bad avatar', () => {
    expect(parseServerEvent(snapshotJson({ avatars: [{ user_id: 'a' }] }))).toBeNull();
    expect(parseServerEvent(snapshotJson({ avatars: 'x' }))).toBeNull();
    expect(parseServerEvent(snapshotJson({ width: 'big' }))).toBeNull();
  });

  it('rejects invalid avatar events', () => {
    expect(parseServerEvent('{"type":"avatar_joined","avatar":{"user_id":1}}')).toBeNull();
    expect(parseServerEvent('{"type":"avatar_joined"}')).toBeNull();
    expect(parseServerEvent('{"type":"avatar_left"}')).toBeNull();
    expect(parseServerEvent('{"type":"avatar_moved","user_id":"a","x":"1","y":2}')).toBeNull();
    expect(parseServerEvent('{"type":"chat","user_id":"a"}')).toBeNull();
    expect(parseServerEvent('{"type":"error","code":1}')).toBeNull();
  });
});

describe('applyServerEvent', () => {
  it('state stays sane after an invalid avatar event followed by a valid snapshot', () => {
    let state = emptyHouseState();
    const bad = parseServerEvent('{"type":"avatar_joined","avatar":{"user_id":null}}');
    if (bad) state = applyServerEvent(state, bad);
    expect(state.avatars).toEqual([]);
    state = applyServerEvent(state, must(snapshotJson()));
    expect(state.avatars).toHaveLength(1);
    expect(state.width).toBe(10);
    expect(state.capacity).toBe(5);
  });

  it('handles join (replacing duplicates), move and leave', () => {
    let state = applyServerEvent(emptyHouseState(), must(snapshotJson()));
    state = applyServerEvent(state, { type: 'avatar_joined', avatar: avatar('b') });
    state = applyServerEvent(state, { type: 'avatar_joined', avatar: avatar('b', 5, 5) });
    expect(state.avatars.map((a) => a.user_id)).toEqual(['a', 'b']);
    expect(state.avatars[1]).toMatchObject({ x: 5, y: 5 });
    state = applyServerEvent(state, { type: 'avatar_moved', user_id: 'a', x: 9, y: 7 });
    expect(state.avatars[0]).toMatchObject({ x: 9, y: 7 });
    state = applyServerEvent(state, { type: 'avatar_left', user_id: 'a' });
    expect(state.avatars.map((a) => a.user_id)).toEqual(['b']);
  });

  it('appends chat and caps the log', () => {
    let state = emptyHouseState();
    for (let i = 0; i < CHAT_LOG_LIMIT + 10; i++) {
      state = applyServerEvent(
        state,
        must(JSON.stringify({ type: 'chat', user_id: 'a', handle: 'h', text: `m${i}`, sent_at_unix_ms: i })),
      );
    }
    expect(state.chatLog).toHaveLength(CHAT_LOG_LIMIT);
    expect(state.chatLog[CHAT_LOG_LIMIT - 1].text).toBe(`m${CHAT_LOG_LIMIT + 9}`);
    expect(state.chatLog[0].text).toBe('m10');
    expect('type' in state.chatLog[0]).toBe(false);
  });

  it('records error events and clears them on snapshot', () => {
    let state = applyServerEvent(
      emptyHouseState(),
      must('{"type":"error","code":"house_full","message":"casa lotada"}'),
    );
    expect(state.error).toEqual({ code: 'house_full', message: 'casa lotada' });
    state = applyServerEvent(state, must(snapshotJson()));
    expect(state.error).toBeNull();
  });

  it('reset yields a clean state', () => {
    let state = applyServerEvent(emptyHouseState(), must(snapshotJson()));
    state = applyServerEvent(state, { type: 'error', code: 'x', message: 'y' });
    expect(emptyHouseState()).toEqual({
      width: 12,
      height: 12,
      capacity: 7,
      avatars: [],
      chatLog: [],
      error: null,
    });
    expect(state).not.toEqual(emptyHouseState());
  });
});

describe('house switch with SessionGuard', () => {
  const chatFrame = (text: string) =>
    JSON.stringify({ type: 'chat', user_id: 'a', handle: 'h', text, sent_at_unix_ms: 1 });

  it('empties a populated state on switch and ignores late frames of the old socket', () => {
    const guard = new SessionGuard();
    const oldToken = guard.begin();
    let state = emptyHouseState();
    for (const raw of [snapshotJson(), chatFrame('old chat')]) {
      const r = handleFrame(guard, oldToken, state, raw);
      expect(r).not.toBeNull();
      state = (r as { state: typeof state }).state;
    }
    expect(state.avatars).toHaveLength(1);
    expect(state.chatLog).toHaveLength(1);
    expect(guard.isReady()).toBe(true);

    // switch house: supersede synchronously and reset state
    const newToken = guard.begin();
    state = emptyHouseState();
    expect(state.avatars).toEqual([]);
    expect(state.chatLog).toEqual([]);
    expect(guard.isReady()).toBe(false);

    // late frames from the superseded socket are dropped
    expect(handleFrame(guard, oldToken, state, chatFrame('late'))).toBeNull();
    expect(handleFrame(guard, oldToken, state, snapshotJson())).toBeNull();
    expect(guard.isReady()).toBe(false);

    // the new socket works
    const r = handleFrame(guard, newToken, state, snapshotJson({ house_handle: 'outra' }));
    expect(r?.snapshot).toBe(true);
    expect(guard.isReady()).toBe(true);
  });

  it('invalidate (logout) drops all frames and readiness', () => {
    const guard = new SessionGuard();
    const token = guard.begin();
    handleFrame(guard, token, emptyHouseState(), snapshotJson());
    guard.invalidate();
    expect(guard.isReady()).toBe(false);
    expect(handleFrame(guard, token, emptyHouseState(), chatFrame('x'))).toBeNull();
  });

  it('does not become ready before a snapshot and clears ready on close', () => {
    const guard = new SessionGuard();
    const token = guard.begin();
    handleFrame(guard, token, emptyHouseState(), chatFrame('x'));
    expect(guard.isReady()).toBe(false);
    handleFrame(guard, token, emptyHouseState(), snapshotJson());
    expect(guard.isReady()).toBe(true);
    guard.markClosed(token);
    expect(guard.isReady()).toBe(false);
  });
});
