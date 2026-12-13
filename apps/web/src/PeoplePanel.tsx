import { FormEvent, ReactNode, useEffect, useRef, useState } from 'react';

interface Person {
  handle: string;
  display_name: string;
  avatar_url: string;
}

interface FriendLists {
  incoming: Person[];
  outgoing: Person[];
  accepted: Person[];
}

interface Invite {
  handle: string;
  display_name: string;
  expires_at: string;
}

interface InviteLists {
  sent: Invite[];
  received: Invite[];
}

const FETCH_TIMEOUT_MS = 8000;

const emptyFriends: FriendLists = { incoming: [], outgoing: [], accepted: [] };
const emptyInvites: InviteLists = { sent: [], received: [] };

export function PeoplePanel({ onEnter }: { onEnter: (handle: string) => void }) {
  const [friends, setFriends] = useState<FriendLists>(emptyFriends);
  const [invites, setInvites] = useState<InviteLists>(emptyInvites);
  const [friendHandle, setFriendHandle] = useState('');
  const [inviteHandle, setInviteHandle] = useState('');
  const [inviteHours, setInviteHours] = useState('24');
  const [visitHandle, setVisitHandle] = useState('');
  const [error, setError] = useState('');
  const [friendsError, setFriendsError] = useState('');
  const [invitesError, setInvitesError] = useState('');
  const [refreshing, setRefreshing] = useState(false);
  const reloadSeq = useRef(0);
  const inFlight = useRef(0);
  const unmountSignal = useRef<AbortSignal>(new AbortController().signal);

  async function loadList<T>(url: string, label: string, signal: AbortSignal): Promise<{ data?: T; error: string }> {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
    const onAbort = () => controller.abort();
    signal.addEventListener('abort', onAbort);
    try {
      const res = await fetch(url, { credentials: 'include', signal: controller.signal });
      if (!res.ok) return { error: `não foi possível carregar ${label}` };
      return { data: (await res.json()) as T, error: '' };
    } catch {
      return { error: `não foi possível carregar ${label}` };
    } finally {
      window.clearTimeout(timer);
      signal.removeEventListener('abort', onAbort);
    }
  }

  // Each list is applied as soon as it settles; a newer reload invalidates older ones.
  async function reload() {
    const seq = ++reloadSeq.current;
    const unmount = unmountSignal.current;
    inFlight.current += 1;
    setRefreshing(true);
    const current = () => seq === reloadSeq.current && !unmount.aborted;
    const friendsTask = loadList<FriendLists>('/api/friends', 'os amigos', unmount).then((f) => {
      if (!current()) return;
      if (f.data) setFriends({ ...emptyFriends, ...f.data });
      setFriendsError(f.error);
    });
    const invitesTask = loadList<InviteLists>('/api/invites', 'os convites', unmount).then((r) => {
      if (!current()) return;
      if (r.data) setInvites({ ...emptyInvites, ...r.data });
      setInvitesError(r.error);
    });
    await Promise.all([friendsTask, invitesTask]);
    inFlight.current -= 1;
    if (!unmount.aborted && inFlight.current === 0) setRefreshing(false);
  }

  // Automatic triggers (focus + visibilitychange arriving together, or a reload already running) coalesce.
  function autoReload() {
    if (inFlight.current > 0) return;
    void reload();
  }

  useEffect(() => {
    const controller = new AbortController();
    unmountSignal.current = controller.signal;
    void reload();
    const onVisible = () => {
      if (document.visibilityState === 'visible') autoReload();
    };
    const onFocus = () => autoReload();
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      controller.abort();
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onVisible);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function requestFriend(e: FormEvent) {
    e.preventDefault();
    const ok = await mutate('/api/friends', {
      method: 'POST',
      body: JSON.stringify({ handle: friendHandle.trim().toLowerCase() }),
    });
    if (ok) setFriendHandle('');
  }

  async function createInvite(e: FormEvent) {
    e.preventDefault();
    const hours = Number(inviteHours);
    const ok = await mutate('/api/invites', {
      method: 'POST',
      body: JSON.stringify({
        handle: inviteHandle.trim().toLowerCase(),
        expires_in_hours: Number.isFinite(hours) ? hours : 24,
      }),
    });
    if (ok) setInviteHandle('');
  }

  function enterHouse(e: FormEvent) {
    e.preventDefault();
    const handle = visitHandle.trim().toLowerCase();
    if (!handle) return;
    onEnter(handle);
  }

  async function mutate(url: string, init: RequestInit): Promise<boolean> {
    setError('');
    const res = await fetch(url, {
      method: init.method,
      body: init.body,
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
    });
    if (!res.ok) {
      setError(await readError(res));
      return false;
    }
    await reload();
    return true;
  }

  return (
    <aside className="people-panel">
      <section className="people-section">
        <h2>Entrar numa casa</h2>
        <p className="muted">
          A casa de cada pessoa tem o apelido dela. Para entrar, você precisa ser amigo ou ter um convite de quem
          mora lá.
        </p>
        <form className="stack" onSubmit={enterHouse}>
          <input
            className="input"
            placeholder="apelido de quem mora na casa"
            value={visitHandle}
            onChange={(e) => setVisitHandle(e.target.value)}
          />
          <button className="btn" type="submit">
            Entrar
          </button>
        </form>
      </section>

      {error && <div className="error-text">{error}</div>}

      <section className="people-section">
        <button className="btn btn-ghost btn-small" type="button" onClick={() => void reload()} disabled={refreshing}>
          {refreshing ? 'Atualizando...' : 'Atualizar'}
        </button>
      </section>

      <section className="people-section">
        <h2>Amigos</h2>
        {friendsError && <div className="error-text">{friendsError}</div>}
        <form className="stack" onSubmit={requestFriend}>
          <input
            className="input"
            placeholder="apelido para pedir amizade"
            value={friendHandle}
            onChange={(e) => setFriendHandle(e.target.value)}
          />
          <button className="btn" type="submit">
            Pedir amizade
          </button>
        </form>
        <PersonList
          title="Pedidos recebidos"
          empty="Nenhum pedido recebido."
          people={friends.incoming}
          actions={(person) => (
            <>
              <button
                className="btn btn-small"
                type="button"
                onClick={() => mutate(`/api/friends/${encodeURIComponent(person.handle)}/accept`, { method: 'POST' })}
              >
                Aceitar
              </button>
              <button
                className="btn btn-ghost btn-small"
                type="button"
                onClick={() => mutate(`/api/friends/${encodeURIComponent(person.handle)}/decline`, { method: 'POST' })}
              >
                Recusar
              </button>
            </>
          )}
        />
        <PersonList
          title="Pedidos enviados"
          empty="Nenhum pedido enviado."
          people={friends.outgoing}
          actions={(person) => (
            <button
              className="btn btn-ghost btn-small"
              type="button"
              onClick={() => mutate(`/api/friends/${encodeURIComponent(person.handle)}/decline`, { method: 'POST' })}
            >
              Cancelar
            </button>
          )}
        />
        <PersonList
          title="Amigos"
          empty="Nenhum amigo ainda. Peça por apelido."
          people={friends.accepted}
          actions={(person) => (
            <button className="btn btn-ghost btn-small" type="button" onClick={() => onEnter(person.handle)}>
              Entrar
            </button>
          )}
        />
      </section>

      <section className="people-section">
        <h2>Convites</h2>
        {invitesError && <div className="error-text">{invitesError}</div>}
        <form className="stack" onSubmit={createInvite}>
          <input
            className="input"
            placeholder="apelido para convidar"
            value={inviteHandle}
            onChange={(e) => setInviteHandle(e.target.value)}
          />
          <input
            className="input"
            type="number"
            min={1}
            max={168}
            value={inviteHours}
            onChange={(e) => setInviteHours(e.target.value)}
            aria-label="prazo do convite em horas"
          />
          <button className="btn" type="submit">
            Convidar
          </button>
        </form>
        <p className="muted">
          Convide pelo apelido para a pessoa entrar na sua casa sem ser amiga. O prazo é em horas, de 1 a 168. O
          padrão é 24.
        </p>
        {invites.sent.length === 0 ? (
          <p className="muted">Nenhum convite enviado.</p>
        ) : (
          invites.sent.map((invite) => (
            <div className="person-row" key={`sent-${invite.handle}`}>
              <span>
                @{invite.handle}
                <span className="muted"> até {invite.expires_at}</span>
              </span>
              <button
                className="btn btn-ghost btn-small"
                type="button"
                onClick={() => mutate(`/api/invites/${encodeURIComponent(invite.handle)}`, { method: 'DELETE' })}
              >
                Revogar
              </button>
            </div>
          ))
        )}
        {invites.received.length === 0 ? (
          <p className="muted">Nenhum convite recebido.</p>
        ) : (
          invites.received.map((invite) => (
            <div className="person-row" key={`received-${invite.handle}`}>
              <span>Casa de @{invite.handle}</span>
              <button className="btn btn-ghost btn-small" type="button" onClick={() => onEnter(invite.handle)}>
                Entrar
              </button>
            </div>
          ))
        )}
      </section>
    </aside>
  );
}

function PersonList({
  title,
  empty,
  people,
  actions,
}: {
  title: string;
  empty: string;
  people: Person[];
  actions: (person: Person) => ReactNode;
}) {
  return (
    <div className="people-section">
      <h3>{title}</h3>
      {people.length === 0 ? (
        <p className="muted">{empty}</p>
      ) : (
        people.map((person) => (
          <div className="person-row" key={person.handle}>
            <span>
              {person.display_name || person.handle} <span className="muted">@{person.handle}</span>
            </span>
            <span className="row-actions">{actions(person)}</span>
          </div>
        ))
      )}
    </div>
  );
}

async function readError(res: Response): Promise<string> {
  try {
    const data = (await res.json()) as { error?: string };
    return data.error ?? 'não foi possível concluir';
  } catch {
    return 'não foi possível concluir';
  }
}
