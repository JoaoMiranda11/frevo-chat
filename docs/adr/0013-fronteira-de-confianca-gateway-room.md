---
status: accepted
---

# Fronteira de confiança entre gateway e room

Resolve o item "forma de autenticação no handshake do WebSocket da casa" que estava em aberto na
[0011](0011-autenticacao-google-oauth-e-jwt.md).

## Contexto

O controle de acesso à casa (dono, amigo ou convite válido) vive no `social` e é aplicado pelo `gateway`:
ele valida o JWT do cookie, consulta o `social` em `/internal/house-access` e só então faz o upgrade do
WebSocket. O `room` precisa confirmar que o pedido de entrada naquela casa veio de um `gateway` que já fez
essa checagem.

## Decisão

O `gateway` emite um JWT de admissão HS256, válido por 30 segundos, e o envia no cabeçalho
`x-frevo-room-token` do handshake com o `room`. O token carrega o ID da pessoa, o apelido, o nome de exibição,
a URL do avatar, o apelido normalizado da casa, a condição de dono e os horários de emissão e expiração.
O `room` valida a assinatura, a validade e a casa antes do upgrade. A identidade do avatar e a condição de
dono vêm das claims verificadas. O ator admite a sessão depois do upgrade, respeitando o limite de sete
pessoas, incluindo o dono.

Os dois serviços compartilham o `ROOM_AUTH_SECRET`, dedicado à admissão. Ambos validam o valor ao iniciar.
Com `APP_ENV=dev`, há um valor padrão local. Em produção, o segredo precisa de pelo menos 32 bytes e deve ser
diferente dos valores de desenvolvimento e do `JWT_SECRET`.

O token e o isolamento de rede são camadas complementares. O `room` continua sendo um serviço interno,
acessível apenas pelo `gateway`.

- Em produção, o acesso usa DNS interno do Kubernetes, sem `Service` do tipo LoadBalancer/NodePort nem Ingress
  apontando para o `room` ([0003](0003-casa-como-ator-com-dono.md)).
- Em dev, `ROOM_ADDR` usa `127.0.0.1` na execução local. No Compose, a rede interna `room-backend` liga o
  `gateway` ao `room`, que fica sem porta publicada no host.

## Consequências

- O `room` valida a autorização com o segredo de admissão. A consulta ao `social` e o segredo do JWT de
  sessão ficam no fluxo atendido pelo `gateway`.
- A revisão de qualquer manifesto ou Compose que mude a exposição do `room` (`ROOM_ADDR`, `Service`, Ingress)
  continua fazendo parte da fronteira de segurança.
- A proteção de `/internal/house-access` no `social` continua topológica. O endpoint fica na rede interna,
  sem autenticação própria. O `gateway` só roteia `/api/*` e `/auth/*` para o `social`.
