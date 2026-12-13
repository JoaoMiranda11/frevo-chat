<!-- gerado pelo jsmd-board (projeto FREVO): não edite à mão, a próxima geração apaga a edição.
     Mude no board (hub, #/tarefas) e rode: jsmd-board generate --repo . --write -->
# TODO — frevo-chat

Decisões e histórico que saíram daqui: [docs/historico-todo.md](docs/historico-todo.md)

Hotel social de voz (visão e stack no [README.md](README.md), vocabulário no [GLOSSARY.md](GLOSSARY.md), decisões em
[docs/adr/](docs/adr/)). Itens: `- [ ] P0–P3 descrição (AAAA-MM-DD)`.

- [ ] P1 Reforçar fronteira gateway→room (ADR 0013): room confia em cabeçalhos sem validar JWT/segredo; se exposto, pula amizade e convite. Revisão 3745ed7 S1 (2026-12-10) (FREVO-8)
- [ ] P3 onmessage faz JSON.parse sem try/catch (App.tsx): frame malformado lança no handler. Parse defensivo. Revisão 3745ed7 C2 (2026-12-10) (FREVO-9)
- [ ] P2 Trocar de casa não limpa avatars nem chatLog no App.tsx: chat da casa anterior (efêmero) aparece por um instante na nova. Resetar ao mudar houseHandle. Revisão 3745ed7 C1 (2026-12-10) (FREVO-10)
- [ ] P3 Gaps de escopo da fatia 1a: não há desfazer amizade nem expulsar visitante (glossário prevê); convite para quem já é amigo é aceito e redundante. Confirmar escopo. Revisão 3745ed7 (2026-12-10) (FREVO-11)
- [ ] P1 Amizade pode criar linhas simétricas (A,B) e (B,A): PK (user_a,user_b) e request_friend só checa antes do INSERT (TOCTOU). Índice único least/greatest. Revisão 3745ed7 (2026-12-10) (FREVO-12)
- [ ] P2 Testes de banco do social dão skip silencioso sem Postgres e passam verde: CI sem Postgres = falso positivo. Separar unit dos de integração. Revisão 3745ed7 (2026-12-10) (FREVO-13)
- [ ] P1 Validar config no boot (ADR 0014): social/gateway sobem com JWT_SECRET placeholder e COOKIE_SECURE=false sem avisar. Fora de dev, falhar no boot. Revisão infra I1/I2 (2026-12-10) (FREVO-14)
- [ ] P2 Estratégia de migração do banco (I3): social roda migrate() no boot sem lock nem versão; várias réplicas e ALTER futuros quebram. Decidir sqlx migrate+lock ou Job k8s. Revisão infra (2026-12-10) (FREVO-15)
- [ ] P2 Containerização (I4, ADR 0009): sem Dockerfile dos serviços Rust nem do front; pré-requisito da fatia 1c/produção. Dockerfile multi-stage por serviço + front estático. Revisão infra (2026-12-10) (FREVO-16)
- [ ] P2 Cookie de sessão emitido antes do onboarding fica sem apelido: outro navegador logado antes de escolher o apelido recebe 403 no WebSocket da própria casa até refazer o login. /api/me deveria reemitir o cookie quando o apelido do token difere do banco. Achado na validação de dois navegadores (2026-12-13) (FREVO-17)
- [ ] P2 Keepalive do WebSocket (ping/pong com prazo) no room e no gateway: conexão que some sem fechar segura uma das 7 vagas até o timeout do TCP. Revisão do PR feat/room-boundary (2026-12-13) (FREVO-18)
- [ ] P3 Limite de taxa para move/chat por conexão no room: um cliente inundando a fila do ator atrasa entrada e saída dos outros. Revisão do PR feat/room-boundary (2026-12-13) (FREVO-19)
- [ ] P1 MVP: voz, transmissão de tela e interface (FREVO-20)
  Épico do MVP: voz por aproximação, transmissão de tela, acesso fechado por convite e interface. Spec em docs/spec-mvp.md, plano em docs/plano-mvp.md (PR #7). Um item filho por PR do plano.
  - [ ] P1 W5-1 CI nos PRs: fmt, clippy, testes, integração com Postgres, front e compose config — ~0.5h (FREVO-21)
    PR W5-1 do plano do MVP (docs/plano-mvp.md). Onda 1. Sem dependência.
  - [ ] P1 W5-2 Renovar o cookie de sessão sem apelido em /api/me (resolve FREVO-17) — ~0.5h (FREVO-22)
    PR W5-2 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1.
  - [ ] P1 W5-3 Verificar Origin no upgrade do WebSocket e limite de taxa por IP no gateway — ~1.25h (FREVO-23)
    PR W5-3 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1 e da ADR 0021.
  - [ ] P1 W5-4 Keepalive do WebSocket no room e no gateway (resolve FREVO-18) — ~0.5h (FREVO-24)
    PR W5-4 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1.
  - [ ] W5-5 Expulsar visitante: revoga convite, bloqueio de 5 min, corta conexão e mídia — ~1.25h (FREVO-25)
    PR W5-5 do plano do MVP (docs/plano-mvp.md). Onda 4. Depende de W1-1, W2-2 e da ADR 0019. Cobre parte do FREVO-11.
  - [ ] P1 W5-6 Tirar a sessão da casa do App.tsx (useHouseSession) e reconectar sozinho — ~1.25h (FREVO-26)
    PR W5-6 do plano do MVP (docs/plano-mvp.md). Onda 2. Depende de W5-4.
  - [ ] P1 W1-1 Migrações versionadas (sqlx::migrate!), schema de acesso e ADMIN_EMAILS — ~1.25h (FREVO-27)
    PR W1-1 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1, ADR 0015 aceita e ADR 0018. Resolve FREVO-15.
  - [ ] P1 W1-2 Login com e-mail e senha (Argon2id), limite de tentativas e definir senha — ~1.25h (FREVO-28)
    PR W1-2 do plano do MVP (docs/plano-mvp.md). Onda 2. Depende de W1-1.
  - [ ] P1 W1-3 Cadastro fechado por convite e link único de convite (Google e senha) — ~1.25h (FREVO-29)
    PR W1-3 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende de W1-2.
  - [ ] W1-4 Link de redefinição de senha emitido pelo administrador — ~0.5h (FREVO-30)
    PR W1-4 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende de W1-2.
  - [ ] W1-5 Primeiro administrador num banco vazio e make dev-session atualizado — ~0.5h (FREVO-31)
    PR W1-5 do plano do MVP (docs/plano-mvp.md). Onda 4. Depende de W1-3.
  - [ ] P1 W2-0 Prova: o servidor impede um cliente adulterado de ouvir quem está longe — ~0.5h (FREVO-32)
    PR W2-0 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W2-1. Decide o mecanismo do W2-3.
  - [ ] P1 W2-1 LiveKit no Compose e configuração de mídia validada no boot — ~0.5h (FREVO-33)
    PR W2-1 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1.
  - [ ] P1 W2-2 Credencial de mídia só depois da admissão; remover do LiveKit ao sair — ~1.25h (FREVO-34)
    PR W2-2 do plano do MVP (docs/plano-mvp.md). Onda 2. Depende de W2-1, W5-4 e da ADR 0017.
  - [ ] P1 W2-3 Vizinhança por distância e assinaturas de áudio controladas pelo room — ~1.25h (FREVO-35)
    PR W2-3 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende de W2-0 e W2-2.
  - [ ] P1 W2-4 Voz no navegador: volume pela distância, mudo, microfone, quem fala — ~2.5h (FREVO-36)
    PR W2-4 do plano do MVP (docs/plano-mvp.md). Onda 4. Depende de W2-3 e W5-6.
  - [ ] W3-1 Estado da transmissão no room: uma por casa, assistir por escolha, dono encerra — ~1.25h (FREVO-37)
    PR W3-1 do plano do MVP (docs/plano-mvp.md). Onda 4. Depende de W2-3.
  - [ ] W3-2 Transmissão no navegador: capturar, assistir e encerrar — ~1.25h (FREVO-38)
    PR W3-2 do plano do MVP (docs/plano-mvp.md). Onda 4. Depende de W2-4 e W3-1.
  - [ ] W4-1 Cenário sem redesenho total: movimento suave, profundidade, anel de quem fala — ~1.25h (FREVO-39)
    PR W4-1 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1.
  - [ ] W4-2 Presença de amigos (/api/presence) e rotas do front para convite e redefinição — ~1.25h (FREVO-40)
    PR W4-2 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende de W5-6.
  - [ ] P1 W4-3 Três direções visuais navegáveis para o dono do produto escolher — ~1.25h (FREVO-41)
    PR W4-3 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1. Parada: o dono escolhe uma.
  - [ ] W4-4 Tokens de design e componentes base da direção escolhida — ~1.25h (FREVO-42)
    PR W4-4 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende da escolha do W4-3.
  - [ ] W4-5 Telas de entrada, convite, primeiro acesso e redefinição de senha — ~1.25h (FREVO-43)
    PR W4-5 do plano do MVP (docs/plano-mvp.md). Onda 5. Depende de W1-3, W1-4, W4-2 e W4-4.
  - [ ] W4-6 Casa com barra de voz, visualizador da transmissão e estados de conexão — ~1.25h (FREVO-44)
    PR W4-6 do plano do MVP (docs/plano-mvp.md). Onda 5. Depende de W2-4, W3-2, W4-1 e W4-4.
  - [ ] W4-7 Painel de pessoas refeito: presença, entrar com um clique, link de convite, expulsar, administrador — ~1.25h (FREVO-45)
    PR W4-7 do plano do MVP (docs/plano-mvp.md). Onda 5. Depende de W1-3, W1-4, W4-2, W4-4 e W5-5.
  - [ ] W6-1 Imagem de produção do front com retorno para index.html — ~0.5h (FREVO-46)
    PR W6-1 do plano do MVP (docs/plano-mvp.md). Onda 1. Depende de W5-1. Cobre parte do FREVO-16.
  - [ ] P1 W6-2 Servidor único com HTTPS (Caddy), LiveKit com IP externo e TURN — ~1.25h (FREVO-47)
    PR W6-2 do plano do MVP (docs/plano-mvp.md). Onda 2. Depende de W2-1, W5-3, W6-1 e da ADR 0020. Precisa de domínio, conta de servidor e OAuth de produção.
  - [ ] W6-3 Backup diário do Postgres com teste de restauração — ~0.5h (FREVO-48)
    PR W6-3 do plano do MVP (docs/plano-mvp.md). Onda 3. Depende de W6-2.

## Pendências novas

- [x] P0 Commitar o código da fatia 1a e dar push do `ccf6d5f` e do que vier (2026-12-02) (FREVO-2)
- [x] P1 Validar a fatia 1a (README): `make db-up`, `make test`, login Google real em `localhost:8080`, avatares andando numa casa (até 7) com dois navegadores. Não há evidência de execução (2026-12-02) (FREVO-3)
- [ ] Estimativa de infra para 100 usuários na DO: cerca de US$ 65–75 por mês (3 nós DOKS pequenos, volumes de bloco e Spaces), dominada por Kafka, ArgoCD, CloudNativePG e LiveKit, que existem para estudo; um droplet de US$ 24 roda o produto. Números são estimativa, não medição; a tabela detalhada só está no chat (sessão 8c4d53aa, 2026-11-29) (FREVO-4)
- [ ] P3 Monetização, se o usuário quiser rentabilizar (hoje "sem fins lucrativos" no README): apoiador de R$ 5–10 com vantagens só cosméticas, venda direta de móveis e visuais (sem loot box: ECA Digital, Lei 15.211/2025, proíbe em jogos acessíveis a menores), doação recorrente com meta pública; pagamento por Pix e cartão com checkout hospedado e webhook. Decidir antes de qualquer trabalho (sessão 8c4d53aa, 2026-11-29) (FREVO-5)
- [ ] P3 A senha do Postgres local e do `.env.example` são valores de desenvolvimento; confirmar que o `.env` real continua fora do git ao commitar (`.gitignore` já cobre `.env` e `.env.local`) (2026-12-02) (FREVO-6)
- [ ] P3 Registro de portas: `GATEWAY_ADDR`, `SOCIAL_ADDR`, `ROOM_ADDR` (8080 a 8082), Postgres 5432 e vite 5173 estão no `../../jsmd/jsmd-ops/services/registry.toml`; o `apps/web/vite.config.ts` mudou em 2026-11-29 (mudança de porta sem commit, item P3 do jsmd-ops) (2026-12-02) (FREVO-7)
