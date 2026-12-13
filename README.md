# frevo-chat

Um hotel social de voz: cada pessoa tem uma casa isométrica e leva a sua galera para lá (até 7 pessoas, só
amigos ou quem recebeu convite). A voz é por aproximação, as conversas são efêmeras e acontecem em grupos
pequenos. Dá para assistir vídeos juntos, jogar jogos simples e deixar recados no mural dos amigos, que ficam
na casa deles. Espaços públicos podem existir, mas não são o foco agora.

O coração do projeto é um layout minimalista e amigável, um motor leve e performático e uma proposta simples.
Ele é sem fins lucrativos e também serve para praticar Kubernetes, Kafka, ArgoCD e Terraform.

- Vocabulário do domínio: [GLOSSARY.md](GLOSSARY.md)
- Decisões de arquitetura: [docs/adr/](docs/adr/)

## Desenvolvimento local

Com Docker Engine 28 ou mais recente e Docker Compose, execute `make up`. Quando o comando
terminar, abra http://localhost:5173. O Docker Compose
constrói e inicia o frontend React/Vite, o gateway, o social, o room e o Postgres, e aguarda
até 120 segundos pela prontidão dos serviços. Para usar login Google, configure
`GOOGLE_CLIENT_ID` e `GOOGLE_CLIENT_SECRET` no arquivo local `.env` e cadastre
`http://localhost:8787/auth/google/callback` como URI de retorno. Rode `make up` novamente
após alterar o código ou a configuração. Use `make down` para encerrar a stack preservando o banco.

O Docker Compose e os alvos locais `make run-social`, `make run-gateway` e `make run-room` definem `APP_ENV=dev`.

- `make test`: testes unitários do Rust.
- `make test-integration`: exige Postgres e usa o banco local de desenvolvimento por padrão.
  Defina `TEST_DATABASE_ADMIN_URL` para usar outra conexão com permissão para criar e remover bancos de teste.
- `make test-web`: testes do frontend.

### Validar sem credenciais do Google

Para testar o fluxo de visita sem login Google, semeie dois usuários de desenvolvimento:

1. `make up`.
2. `make dev-session`. Imprime uma linha `NOME<TAB>frevo_session=<jwt>` para "Ana (dev)" e "Bia (dev)".
   Só roda com `APP_ENV=dev` (o alvo já define), usa o Postgres do compose e o `JWT_SECRET` exportado
   (ou o padrão do compose). Pode rodar de novo: os usuários e apelidos já escolhidos são preservados.
3. Abra dois perfis de navegador em http://localhost:5173, um para cada usuário.
4. Em cada perfil, crie o cookie `frevo_session` (domínio `localhost`, caminho `/`) com o valor impresso,
   pelas ferramentas de desenvolvedor, e recarregue a página. O onboarding pede o apelido; depois dele o app
   reemite o cookie com o apelido.

## Branches

- `main`: o produto. Hoje o gateway, o social e o room são implementados em Rust.
- `manual`: sandbox em Go do mesmo esqueleto. O trabalho ali é feito à mão e não segue a linha do produto.

## Stack

| Camada | Escolha | ADR |
|---|---|---|
| Backend | Microsserviços em Kubernetes, com Go, Python ou Rust conforme a necessidade de cada serviço. gRPC/Connect interno quando os serviços se falarem de verdade | [0012](docs/adr/0012-backend-em-rust-na-main.md), [0002](docs/adr/0002-microsservicos-por-eventos-com-kafka.md) |
| Autenticação | Google OAuth no `social`, JWT em cookie `HttpOnly` + `Secure` | [0011](docs/adr/0011-autenticacao-google-oauth-e-jwt.md), [0014](docs/adr/0014-configuracao-e-segredos-dos-servicos.md) |
| Tempo real | Casa como ator, WebSocket, Redis para escala e pub/sub | [0003](docs/adr/0003-casa-como-ator-com-dono.md), [0013](docs/adr/0013-fronteira-de-confianca-gateway-room.md) |
| Voz e vídeo | LiveKit (SFU), assinaturas controladas pelo `room` | [0004](docs/adr/0004-voz-por-aproximacao-com-livekit.md) |
| Chat e moderação | Chat efêmero em memória; moderação no mural + denúncias | [0005](docs/adr/0005-chat-efemero.md) |
| Banco | Postgres (CloudNativePG), um schema por serviço, outbox | [0006](docs/adr/0006-postgres-schema-por-servico-e-outbox.md), [0015](docs/adr/0015-migracoes-de-banco.md) |
| Mídia | DO Spaces em produção, MinIO local (API S3) | [0007](docs/adr/0007-armazenamento-de-objetos-s3.md) |
| Front | React + Vite + PixiJS na interface, com Tauri (Rust) previsto para o cliente desktop | [0008](docs/adr/0008-front-web-primeiro.md) |
| Infra | DigitalOcean, Terraform, ArgoCD (repo GitOps separado), GitHub Actions | [0009](docs/adr/0009-infra-gitops-na-digitalocean.md), [0010](docs/adr/0010-onde-ficam-os-manifests.md) |

## Serviços iniciais

| Serviço | Papel | Estado |
|---|---|---|
| `gateway` | Validação de JWT, REST público, encaminhamento WebSocket para a casa | sem estado |
| `room` | Casa como ator (até 7 pessoas), WebSocket, grid, chat efêmero, assinaturas do LiveKit | com estado, sem banco |
| `social` | Login Google OAuth, emissão de JWT, perfil (`@apelido`), amizades, convites, denúncias | Postgres |
| `house` | Layout, móveis, mural (com moderação do dono) | Postgres |
| `media` | URL pré-assinada de upload, miniaturas | armazenamento de objetos |
| `notifier` | Consome eventos do Kafka e avisa quem está online via Redis pub/sub | sem estado |

Começar com poucos e dividir quando doer.

## Fatias

1. **Núcleo**
   - **1a. Jogo e login local**: `gateway`, `social` (login real com Google OAuth + tela de primeiro acesso,
     Postgres local), `room` (1 instância) e `apps/web`, com avatares andando numa casa (até 7 pessoas, só
     amigos ou convidados).
   - **1b. Voz por aproximação**: LiveKit + TURN funcionando entre duas redes diferentes, com `room`
     controlando assinaturas via `UpdateSubscriptions`.
   - **1c. GitOps local**: k3d local com ArgoCD observando o repositório GitOps separado, exposto pelo túnel da
     Cloudflare.
2. **Mural, moderação e eventos**: `house`, `media`, `notifier`, Kafka (Strimzi, KRaft) com outbox e
   consumidores idempotentes, Redis (pub/sub para `notifier` e diretório `casa -> pod`), denúncias e moderação
   do mural.
3. **Produção**: Terraform na DigitalOcean (DOKS, VPC, firewall, Spaces, DNS na Cloudflare) e CloudNativePG no
   cluster com backup no Spaces.
4. **Depois**: sessão de assistir, transmissão, jogos, app Tauri, espaços públicos.

## Em aberto (detalhes de implementação)

- Algoritmo de assinatura do JWT (EdDSA vs HS256) ([0011](docs/adr/0011-autenticacao-google-oauth-e-jwt.md)).
