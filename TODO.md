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

## Pendências novas

- [ ] P0 Commitar o código da fatia 1a e dar push do `ccf6d5f` e do que vier (2026-12-02) (FREVO-2)
- [ ] P1 Validar a fatia 1a (README): `make db-up`, `make test`, login Google real em `localhost:8080`, avatares andando numa casa (até 7) com dois navegadores. Não há evidência de execução (2026-12-02) (FREVO-3)
- [ ] Estimativa de infra para 100 usuários na DO: cerca de US$ 65–75 por mês (3 nós DOKS pequenos, volumes de bloco e Spaces), dominada por Kafka, ArgoCD, CloudNativePG e LiveKit, que existem para estudo; um droplet de US$ 24 roda o produto. Números são estimativa, não medição; a tabela detalhada só está no chat (sessão 8c4d53aa, 2026-11-29) (FREVO-4)
- [ ] P3 Monetização, se o usuário quiser rentabilizar (hoje "sem fins lucrativos" no README): apoiador de R$ 5–10 com vantagens só cosméticas, venda direta de móveis e visuais (sem loot box: ECA Digital, Lei 15.211/2025, proíbe em jogos acessíveis a menores), doação recorrente com meta pública; pagamento por Pix e cartão com checkout hospedado e webhook. Decidir antes de qualquer trabalho (sessão 8c4d53aa, 2026-11-29) (FREVO-5)
- [ ] P3 A senha do Postgres local e do `.env.example` são valores de desenvolvimento; confirmar que o `.env` real continua fora do git ao commitar (`.gitignore` já cobre `.env` e `.env.local`) (2026-12-02) (FREVO-6)
- [ ] P3 Registro de portas: `GATEWAY_ADDR`, `SOCIAL_ADDR`, `ROOM_ADDR` (8080 a 8082), Postgres 5432 e vite 5173 estão no `../../jsmd/jsmd-ops/services/registry.toml`; o `apps/web/vite.config.ts` mudou em 2026-11-29 (mudança de porta sem commit, item P3 do jsmd-ops) (2026-12-02) (FREVO-7)
