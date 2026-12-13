import { FormEvent, useEffect, useRef, useState } from 'react';
import { HouseCanvas } from './game/HouseCanvas';
import { PeoplePanel } from './PeoplePanel';
import { applyServerEvent, emptyHouseState, parseServerEvent } from './wsProtocol';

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

  useEffect(() => {
    fetch('/api/me', { credentials: 'include' })
      .then(async (res) => {
        if (!res.ok) return null;
        return res.json() as Promise<{ user: User; needs_onboarding: boolean }>;
      })
      .then((data) => {
        if (data) {
          setUser(data.user);
          setNeedsOnboarding(data.needs_onboarding);
          setNameInput(data.user.display_name);
          if (data.user.handle) {
            setHouseHandle(data.user.handle);
          }
        }
      })
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    if (!user || needsOnboarding || !houseHandle) return;

    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(`${proto}//${window.location.host}/ws/houses/${encodeURIComponent(houseHandle)}`);
    wsRef.current = ws;
    setWsStatus('conectando');
    let superseded = false;
    let gotSnapshot = false;

    ws.onclose = () => {
      if (superseded) return;
      setWsStatus('desconectado');
      setHouse((prev) =>
        prev.error
          ? prev
          : {
              ...prev,
              error: {
                code: 'disconnected',
                message: gotSnapshot ? 'conexão com a casa perdida' : 'não foi possível entrar nesta casa',
              },
            },
      );
    };
    ws.onmessage = (e) => {
      if (superseded) return;
      const ev = parseServerEvent(e.data);
      if (!ev) return;
      if (ev.type === 'snapshot') {
        gotSnapshot = true;
        setWsStatus('conectado');
      }
      setHouse((prev) => applyServerEvent(prev, ev));
    };

    return () => {
      superseded = true;
      ws.close();
      if (wsRef.current === ws) wsRef.current = null;
    };
  }, [user, needsOnboarding, houseHandle, attempt]);

  // Starts a fresh connection attempt, clearing every piece of house state in the same transition.
  function openHouse(handle: string) {
    setLocalError('');
    setHouse(emptyHouseState());
    setHouseHandle(handle);
    setAttempt((n) => n + 1);
  }

  async function enterHouse(handle: string) {
    const normalized = handle.trim().toLowerCase();
    if (!normalized) return;
    setLocalError('');
    const res = await fetch(`/api/houses/${encodeURIComponent(normalized)}/access`, {
      credentials: 'include',
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      setLocalError(data.error ?? 'não foi possível abrir a casa');
      return;
    }
    if (!data.allowed) {
      setLocalError(data.reason || 'apenas amigos ou convidados podem entrar nesta casa');
      return;
    }
    if (normalized === houseHandle && wsStatus !== 'desconectado') return;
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
    setHouse(emptyHouseState());
    setLocalError('');
    setHouseHandle('');
  }

  function sendMove(x: number, y: number) {
    if (wsRef.current?.readyState === WebSocket.OPEN) {
      wsRef.current.send(JSON.stringify({ type: 'move', x, y }));
    }
  }

  function sendChat(e: FormEvent) {
    e.preventDefault();
    const text = chatText.trim();
    if (!text || wsRef.current?.readyState !== WebSocket.OPEN) return;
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
