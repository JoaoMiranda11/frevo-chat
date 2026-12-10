import { FormEvent, ReactNode, useEffect, useState } from 'react';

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

  async function reload() {
    const [friendsRes, invitesRes] = await Promise.all([
      fetch('/api/friends', { credentials: 'include' }),
      fetch('/api/invites', { credentials: 'include' }),
    ]);
    if (friendsRes.ok) {
      setFriends((await friendsRes.json()) as FriendLists);
    }
    if (invitesRes.ok) {
      setInvites((await invitesRes.json()) as InviteLists);
    }
  }

  useEffect(() => {
    void reload();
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
        <form className="stack" onSubmit={enterHouse}>
          <input
            className="input"
            placeholder="apelido da casa"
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
        <h2>Amigos</h2>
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
        <p className="muted">O prazo é em horas, de 1 a 168. O padrão é 24.</p>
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
