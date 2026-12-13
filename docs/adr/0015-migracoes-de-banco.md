---
status: proposed
---

# Migrações de banco de dados

Registra o achado I3 da revisão de infra: o `social` aplica o schema no boot rodando um script SQL idempotente, sem
histórico, sem versionamento e sem lock entre instâncias. Esta ADR fixa a estratégia de migrações para os serviços com
banco no projeto.

## Contexto

Hoje `Store::migrate()` (`services/social/src/store.rs`) é chamado na inicialização em `services/social/src/main.rs` e
executa `services/social/migrations/001_init.sql` inteiro via `sqlx::raw_sql(include_str!(...))`. O arquivo usa
`CREATE SCHEMA/TABLE IF NOT EXISTS`, sem tabela de controle (ledger), sem número de versão aplicado e sem lock entre
instâncias.

Com múltiplas réplicas subindo em paralelo ou com mudanças incrementais futuras (`ALTER TABLE`, backfills, novos
índices), esse modelo quebra: duas instâncias podem disputar DDL ao mesmo tempo e não há registro do que já rodou em
cada ambiente.

Na fatia atual, um índice único em `social.friendships (LEAST(user_a, user_b), GREATEST(user_a, user_b))` ainda entra
em `001_init.sql` de forma idempotente (com passo de deduplicação antes da criação). **Esta é a última mudança
permitida nesse formato.**

## Decisão

Adotar migrações SQL versionadas e **forward-only**, isoladas por schema de serviço, usando `sqlx::migrate!` e a
tabela `_sqlx_migrations` do próprio `sqlx`.

Regras:

- **Um ledger por schema de serviço:** coerente com a ADR 0006 (um schema e um usuário por serviço), cada serviço
  mantém sua própria `_sqlx_migrations` dentro do seu schema, sem compartilhar histórico no schema `public`. O
  `sqlx` cria essa tabela sem nome de schema, então a conexão de migração precisa fixar o `search_path` no schema do
  serviço (ou o usuário do serviço ter esse `search_path` por padrão); sem isso, todos os serviços gravariam em
  `public._sqlx_migrations`. O advisory lock do `sqlx` é por banco, não por schema: migrações de serviços diferentes
  no mesmo banco rodam em fila, o que é inofensivo.
- **Desenvolvimento local (Compose):** o serviço continua aplicando as migrações no boot. A execução concorrente é
  serializada pelo lock que o `sqlx` adquire automaticamente (Postgres advisory lock).
- **Kubernetes:** as migrações rodam em um Job pré-deploy (hook `PreSync` do ArgoCD, conforme a ADR 0009), usando a
  mesma imagem e o mesmo binário do serviço com um subcomando `migrate`. Os pods de aplicação não rodam migrações e
  **falham rápido no boot** se a versão do schema no banco estiver atrás da esperada pelo binário.
- **Regra expand/contract:** mudanças que quebram compatibilidade com a versão anterior do código (remover ou renomear
  colunas, mudar tipos, apertar constraints) devem ser feitas em duas etapas — primeiro expandir mantendo
  compatibilidade com código antigo e novo, e só contrair depois do rollout concluído — porque pods antigos e novos
  coexistem durante a atualização.
- **Transição:** o `001_init.sql` atual vira a migração baseline. A adoção entra antes da criação do próximo serviço
  com schema próprio (`house`). Não há mudança de código na fatia atual.

## Alternativas consideradas

- **Manter o bootstrap idempotente (`IF NOT EXISTS`):** simples no início, mas não resolve `ALTER`s, backfills nem
  corrida de DDL entre réplicas.
- **Outra ferramenta (`refinery`, `goose` etc.):** adicionaria dependência ou binário extra à imagem; o `sqlx` já está
  no `social` e entrega versionamento, checksum e advisory lock integrados.
- **`initContainer` por pod no Kubernetes:** roda em todo pod em vez de uma vez por deploy, ainda exige permissão de
  DDL para a credencial dos pods de aplicação e mistura o ciclo de vida do pod com a migração do banco.

## Consequências

- A evolução do schema fica versionada, rastreável e segura com múltiplas réplicas; pods em produção não executam DDL
  no boot nem sobem contra um banco desatualizado.
- Custa habilitar a feature `migrate` do `sqlx`, implementar o subcomando `migrate` e a verificação de versão no boot
  de cada serviço com banco, além de manter o Job `PreSync` nos manifests do ArgoCD.
- Ficam em aberto para definição posterior: a política de rollback (como tratar falha no meio de uma migração ou
  reversão de deploy num modelo forward-only) e testes automatizados de tentativas concorrentes de migração.
- Enquanto esta ADR estiver `proposed`, a troca ainda não foi implementada; a fatia atual apenas encerra o uso do
  bootstrap idempotente em `001_init.sql`.
