# Histórico dos TODO

Texto que saiu dos TODO*.md quando o jsmd-board passou a gerá-los (2026-12-05). Não é gerado: pode editar.

## De TODO.md

### Retomar (varredura de 2026-12-02)

- **Foco atual:** fatia 1a do README ("Jogo e login local": `gateway`, `social` com Google OAuth, `room`, `apps/web`
  com avatares andando numa casa). O código existe em esqueleto, escrito em 2026-11-26 e 2026-11-29, e **não há registro
  de que tenha rodado**: nenhuma sessão lida mostra `make db-up`, `make test` ou login real. **Próximo passo:** commitar
  o código, subir o Postgres (`make db-up`), criar o OAuth Client no Google (sem versionar o segredo) e fazer
  `make test` e o login local de ponta a ponta.
- **RISCO DE PERDA: só existe cópia neste disco do código.** O repositório tem 2 commits (`14812ba` e `ccf6d5f`, que traz
  README, GLOSSARY e as 11 ADRs); `main` está **1 commit à frente** de `origin/main`
  (git@github.com:JoaoMiranda11/frevo-chat.git): o `ccf6d5f` não teve push. **Sem commit (10 entradas)**: `services/`
  (`gateway`, `room` com `internal/house` e `internal/ws`, `social` com `store` e a migração `001_init.sql`), `apps/web/`
  (React + Vite + PixiJS, `HouseCanvas.tsx`), `pkg/auth/` (JWT, com teste), `proto/` (`room.proto`, `social.proto`,
  `buf*.yaml`), `go.mod`, `go.sum`, `Makefile`, `docker-compose.yml`, `.env.example`, `.gitignore`. Não há stash, branch
  extra nem worktree. O `.gitignore` já exclui `.env`, `node_modules` e `dist` (as pastas `apps/web/node_modules` e
  `apps/web/dist` existem em disco). Isto é o P0 do TODO do jsmd-ops.
- **Decisões esperando o usuário:** repositório GitOps separado ou `deploy/` no monorepo (ADR 0010 está "proposto");
  CloudNativePG ou Postgres gerenciado da DO; Spaces ou MinIO em produção; algoritmo do JWT (EdDSA ou HS256) e envio do
  token no handshake do WebSocket (ADR 0011, "em aberto" no README); aval dos termos oficiais do glossário (Casa, Galera,
  Recado, Mural, Sessão de assistir x Transmissão); a pergunta "monetizar?" abriu o conflito com o README ("sem fins
  lucrativos") e ficou sem decisão (sessão 8c4d53aa).
- **Histórico lido:** chave `...-joao-projects-frevo-chat`, 2 sessões, a última em 2026-11-29 (8c4d53aa, só perguntas de
  custo e monetização; a anterior, 46e9f0be, de 2026-11-26, fechou o escopo e escreveu os ADRs). A sessão que escreveu o
  código (serviços e app web) não está nessas duas; provavelmente foi delegada a outro agente. Memória do Claude: não existe.
- **Planos e pesquisas (ponteiros):** `docs/adr/0001` a `0011`; a infra de teste por túnel Cloudflare vem de
  `../whisper-hotel/nitro/voice-room/` (README e `docs/guia-teste-tunel.md` de lá; hostname `voz.frevo.dev`).
