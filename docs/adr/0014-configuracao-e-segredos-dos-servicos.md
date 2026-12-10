---
status: proposed
---

# Configuração e segredos dos serviços

Registra o achado I1/I2 da revisão de infra (sobre o commit 3745ed7): os serviços têm defaults inseguros que
sobem calados. Esta ADR fixa como a configuração deve se comportar entre dev e produção.

## Contexto

Hoje cada serviço lê a configuração de variáveis de ambiente com fallback embutido:

- `JWT_SECRET` tem default `"troque-este-segredo-em-producao"` no `social` e no `gateway`. Os dois precisam do
  mesmo valor porque o `social` assina o JWT e o `gateway` valida. Esse default está no código e no
  `.env.example`.
- `COOKIE_SECURE` tem default `false` (cookie de sessão sem o atributo `Secure`).
- `DATABASE_URL`, `GOOGLE_CLIENT_ID/SECRET` etc. também têm fallback ou ficam vazios.

Nada impede um serviço de subir em produção com o segredo placeholder e o cookie sem `Secure`. Como o default do
JWT é público (está no git), qualquer um que o use consegue forjar um cookie de sessão de qualquer usuário.

## Decisão

Os defaults embutidos existem só para desenvolvimento local. Em produção a configuração é obrigatória e a
ausência ou o uso de um placeholder **impede a inicialização** em vez de degradar em silêncio.

Regras:

- Há um modo explícito de ambiente (ex.: `APP_ENV=dev|prod`, a definir o nome). Fora de `dev`:
  - `JWT_SECRET` ausente, igual ao placeholder, ou abaixo de um tamanho mínimo → o serviço falha no boot com erro
    claro.
  - `COOKIE_SECURE` deve ser `true`; se vier `false` em produção, falha no boot.
  - `GOOGLE_CLIENT_ID`/`GOOGLE_CLIENT_SECRET` vazios → falha no boot (hoje o `social` só devolve 503 no login).
- Em `dev`, os defaults atuais continuam valendo, para não atritar o fluxo local.
- O `JWT_SECRET` é o mesmo segredo compartilhado entre `social` e `gateway`; em produção vem de um Secret do
  Kubernetes, nunca do `.env` versionado.

## Consequências

- Um deploy que esqueça de setar segredo ou `COOKIE_SECURE` não sobe inseguro: ele não sobe. Falha cedo e visível.
- Custa uma função de validação de config na inicialização de cada serviço e a escolha do nome/semântica de
  `APP_ENV`.
- O `.env.example` continua com os valores de dev, agora claramente marcados como só-dev.
- Enquanto esta ADR estiver `proposed`, a validação ainda não foi implementada; o item correspondente está no
  board (projeto FREVO).
