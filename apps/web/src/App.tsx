import { FormEvent, useEffect, useRef, useState } from 'react';
import { HouseCanvas } from './game/HouseCanvas';
import { PeoplePanel } from './PeoplePanel';
import { SessionGuard, emptyHouseState, handleFrame } from './wsProtocol';

interface User {
  id: string;
  email: string;
  handle: string;
  display_name: string;
  avatar_url: string;
}

export function App() {
  const [loading, setLoading] = useState(true);
  const [user, setUser] = useState<User | null>(null);
  const [needsOnboarding, setNeedsOnboarding] = useState(false);

  // Onboarding
  const [handleInput, setHandleInput] = useState('');
  const [nameInput, setNameInput] = useState('');
  const [formError, setFormError] = useState('');

  // Casa
  const [houseHandle, setHouseHandle] = useState('');
  const [house, setHouse] = useState(emptyHouseState);
  const [attempt, setAttempt] = useState(0);
  const [chatText, setChatText] = useState('');
  const [localError, setLocalError] = useState('');
  const [wsStatus, setWsStatus] = useState<'conectando' | 'conectado' | 'desconectado'>('desconectado');
  const wsRef = useRef<WebSocket | null>(null);
  const guardRef = useRef(new SessionGuard());
  const houseStateRef = useRef(house);
  houseStateRef.current = house;
  const houseHandleRef = useRef(houseHandle);
  const navSeq = useRef(0);

  useEffect(() => {
    let cancelled = false;
    fetch('/api/me', { credentials: 'include' })
      .then(async (res) => {
        if (!res.ok) return null;
        return res.json() as Promise<{ user: User; needs_onboarding: boolean }>;
      })
      .then((data) => {
        if (data && !cancelled) {
          setUser(data.user);
          setNeedsOnboarding(data.needs_onboarding);
          setNameInput(data.user.display_name);
          if (data.user.handle) {
            openHouse(data.user.handle);
          }
        }
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!user || needsOnboarding || !houseHandle) return;

    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(`${proto}//${window.location.host}/ws/houses/${encodeURIComponent(houseHandle)}`);
    wsRef.current = ws;
    const guard = guardRef.current;
    const token = guard.begin();
    setWsStatus('conectando');

    ws.onclose = () => {
      if (!guard.isCurrent(token)) return;
      const wasReady = guard.isReady();
      guard.markClosed(token);
      setWsStatus('desconectado');
      setHouse((prev) =>
        prev.error
          ? prev
          : {
              ...prev,
              error: {
                code: 'disconnected',
                message: wasReady ? 'conexão com a casa perdida' : 'não foi possível entrar nesta casa',
              },
            },
      );
    };
    ws.onmessage = (e) => {
      // Compute from the latest state; stale sockets and invalid frames yield null.
      const result = handleFrame(guard, token, houseStateRef.current, e.data);
      if (!result) return;
      houseStateRef.current = result.state;
      setHouse(result.state);
      if (result.snapshot) setWsStatus('conectado');
    };

    return () => {
      guard.invalidate();
      ws.close();
      if (wsRef.current === ws) wsRef.current = null;
    };
  }, [user, needsOnboarding, houseHandle, attempt]);

  // Starts a fresh connection attempt, clearing every piece of house state in the same transition.
  function openHouse(handle: string) {
    guardRef.current.invalidate(); // supersede the old socket before anything else
    navSeq.current += 1;
    houseHandleRef.current = handle;
    setLocalError('');
    const fresh = emptyHouseState();
    houseStateRef.current = fresh;
    setHouse(fresh);
    setWsStatus('conectando');
    setHouseHandle(handle);
    setAttempt((n) => n + 1);
  }

  async function enterHouse(handle: string) {
    const normalized = handle.trim().toLowerCase();
    if (!normalized) return;
    setLocalError('');
    const seq = ++navSeq.current;
    let res: Response;
    let data: { error?: string; allowed?: boolean; reason?: string };
    try {
      res = await fetch(`/api/houses/${encodeURIComponent(normalized)}/access`, {
        credentials: 'include',
      });
      data = await res.json().catch(() => ({}));
    } catch {
      if (seq === navSeq.current) setLocalError('não foi possível abrir a casa');
      return;
    }
    if (seq !== navSeq.current) return; // a newer navigation superseded this check
    if (!res.ok) {
      setLocalError(data.error ?? 'não foi possível abrir a casa');
      return;
    }
    if (!data.allowed) {
      setLocalError(data.reason || 'apenas amigos ou convidados podem entrar nesta casa');
      return;
    }
    if (normalized === houseHandleRef.current && wsRef.current && guardRef.current.isReady()) return;
    openHouse(normalized);
  }

  function goHome() {
    if (!user?.handle) return;
    openHouse(user.handle);
  }

  async function submitOnboarding(e: FormEvent) {
    e.preventDefault();
    setFormError('');
    const res = await fetch('/api/onboarding', {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ handle: handleInput.trim().toLowerCase(), display_name: nameInput.trim() }),
    });
    const data = await res.json();
    if (!res.ok) {
      setFormError(data.error ?? 'Erro ao salvar apelido');
      return;
    }
    setUser(data.user);
    setNeedsOnboarding(false);
    openHouse(data.user.handle);
  }

  async function logout() {
    await fetch('/auth/logout', { method: 'POST', credentials: 'include' });
    setUser(null);
    guardRef.current.invalidate();
    navSeq.current += 1;
    houseHandleRef.current = '';
    setHouse(emptyHouseState());
    setLocalError('');
    setHouseHandle('');
    setWsStatus('desconectado');
  }

  function canSend(): boolean {
    return wsRef.current?.readyState === WebSocket.OPEN && guardRef.current.isReady();
  }

  function sendMove(x: number, y: number) {
    if (canSend() && wsRef.current) {
      wsRef.current.send(JSON.stringify({ type: 'move', x, y }));
    }
  }

  function sendChat(e: FormEvent) {
    e.preventDefault();
    const text = chatText.trim();
    if (!text || !canSend() || !wsRef.current) return;
    wsRef.current.send(JSON.stringify({ type: 'chat', text }));
    setChatText('');
  }

  const houseError = localError || house.error?.message || '';

  if (loading) {
    return (
      <div className="center-card">
        <p>Carregando...</p>
      </div>
    );
  }

  if (!user) {
    return (
      <div className="center-card">
        <div className="card">
          <h1>frevo-chat</h1>
          <p>Sua casa isométrica com voz por aproximação para receber a galera.</p>
          <a className="btn" href="/auth/google/login">
            Entrar com Google
          </a>
        </div>
      </div>
    );
  }

  if (needsOnboarding) {
    return (
      <div className="center-card">
        <form className="card" onSubmit={submitOnboarding}>
          <h1>Primeiro acesso</h1>
          <p>Escolha um apelido único para a sua casa e para os amigos te encontrarem.</p>
          <input
            className="input"
            placeholder="apelido (ex: joao_frevo)"
            value={handleInput}
            onChange={(e) => setHandleInput(e.target.value)}
            required
          />
          <input
            className="input"
            placeholder="Nome de exibição"
            value={nameInput}
            onChange={(e) => setNameInput(e.target.value)}
            required
          />
          {formError && <div className="error-text">{formError}</div>}
          <button className="btn" type="submit">
            Criar minha casa
          </button>
        </form>
      </div>
    );
  }

  return (
    <div className="house-shell">
      <header className="topbar">
        <div className="topbar-group">
          <strong>frevo-chat</strong>
          <span>· Casa de @{houseHandle}</span>
          <span style={{ color: '#8f9bb3', fontSize: '0.85rem' }}>
            ({house.avatars.length}/{house.capacity} · {wsStatus})
          </span>
        </div>
        <div className="topbar-group">
          {houseHandle !== user.handle && (
            <button className="btn btn-ghost" onClick={goHome}>
              Minha casa
            </button>
          )}
          <span style={{ fontSize: '0.9rem' }}>@{user.handle}</span>
          <button className="btn btn-ghost" onClick={logout}>
            Sair
          </button>
        </div>
      </header>

      <div className="stage-wrap">
        {houseError && (
          <div className="house-banner">
            {houseError}
            {wsStatus === 'desconectado' && (
              <button className="btn btn-small" type="button" onClick={() => openHouse(houseHandle)}>
                Tentar de novo
              </button>
            )}
          </div>
        )}
        <HouseCanvas
          width={house.width}
          height={house.height}
          avatars={house.avatars}
          myUserId={user.id}
          onTileClick={sendMove}
        />

        <div className="chat-panel">
          <div className="chat-log">
            {house.chatLog.length === 0 ? (
              <span style={{ color: '#7f899d' }}>Clique no chão para andar. Chat efêmero da casa:</span>
            ) : (
              house.chatLog.map((m, i) => (
                <div key={`${m.sent_at_unix_ms}-${i}`}>
                  <strong>@{m.handle}:</strong> {m.text}
                </div>
              ))
            )}
          </div>
          <form className="chat-form" onSubmit={sendChat}>
            <input
              className="input"
              placeholder="Falar na casa..."
              value={chatText}
              onChange={(e) => setChatText(e.target.value)}
            />
            <button className="btn" type="submit">
              Enviar
            </button>
          </form>
        </div>
      </div>
      <PeoplePanel onEnter={enterHouse} />
    </div>
  );
}
