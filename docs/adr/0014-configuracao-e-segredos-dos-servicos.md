---
status: accepted
---

# Configuração e segredos dos serviços

Registra o achado I1/I2 da revisão de infra (sobre o commit 3745ed7): os serviços têm defaults inseguros que
sobem calados. Esta ADR fixa como a configuração deve se comportar entre dev e produção.

## Contexto

Antes desta decisão, cada serviço lia a configuração de variáveis de ambiente com fallback embutido:

- `JWT_SECRET` tem default `"troque-este-segredo-em-producao"` no `social` e no `gateway`. Os dois precisam do
  mesmo valor porque o `social` assina o JWT e o `gateway` valida. Esse default está no código e no
  `.env.example`.
- `COOKIE_SECURE` tem default `false` (cookie de sessão sem o atributo `Secure`).
- `DATABASE_URL`, `GOOGLE_CLIENT_ID/SECRET` etc. também têm fallback ou ficam vazios.

Nada impedia um serviço de subir em produção com o segredo placeholder e o cookie sem `Secure`. Como o default do
JWT é público (está no git), qualquer um que o use consegue forjar um cookie de sessão de qualquer usuário.

## Decisão

Os defaults embutidos existem só para desenvolvimento local. Em produção a configuração é obrigatória e a
ausência ou o uso de um placeholder **impede a inicialização** em vez de degradar em silêncio.

Regras:

- Todo serviço exige `APP_ENV=dev` ou `APP_ENV=prod`. Se a variável estiver ausente ou tiver outro valor, o
  serviço falha no boot.
- Só em `dev` valem os defaults locais. O `social` pode subir sem as credenciais do Google e devolve 503 no
  login enquanto estiverem ausentes.
- Em `prod`, cada serviço exige seus endereços e URLs de configuração. O `social` também exige
  `DATABASE_URL` e as duas credenciais do Google preenchidas.
- O `social` aceita apenas os valores literais `true` e `false` para `COOKIE_SECURE`. Em `dev`, a ausência
  equivale a `false`. Em `prod`, a variável é obrigatória e deve valer `true`.
- Em `prod`, `social` e `gateway` exigem o mesmo `JWT_SECRET`, com pelo menos 32 bytes. Os placeholders
  `troque-este-segredo-em-producao` e `frevo-local-dev` são rejeitados. Em produção o segredo vem de um Secret
  do Kubernetes.
- Cada serviço valida a configuração antes de se conectar ao Postgres ou abrir o socket de escuta. Em caso
  de erro, o processo sai com código diferente de zero e informa a variável sem imprimir seu valor.

## Consequências

- Um deploy sem as variáveis obrigatórias falha no boot e identifica a variável a corrigir.
- O `social` carrega `WEB_ORIGIN` como cabeçalho HTTP antes de atender o callback do Google.
- O Docker Compose, o `.env.example` e os alvos locais do Makefile usam explicitamente o modo `dev`.
