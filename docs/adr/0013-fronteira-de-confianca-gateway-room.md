---
status: accepted
---

# Fronteira de confiança entre gateway e room

Resolve o item "forma de autenticação no handshake do WebSocket da casa" que estava em aberto na
[0011](0011-autenticacao-google-oauth-e-jwt.md).

## Contexto

O controle de acesso à casa (dono, amigo ou convite válido) vive no `social` e é aplicado pelo `gateway`:
ele valida o JWT do cookie, consulta o `social` em `/internal/house-access` e só então faz o upgrade do
WebSocket. Ao conectar no `room`, o `gateway` repassa a identidade já validada em cabeçalhos
(`x-user-id`, `x-handle`, `x-display-name`, `x-avatar-url`) e marca `x-is-owner` quando é a própria casa.

O `room` **confia nesses cabeçalhos sem revalidar**: não verifica JWT nem compartilha segredo com o `gateway`.
Toda a autorização de entrada fica, portanto, concentrada no `gateway`.

## Decisão

Nas fatias iniciais, o `room` confia nos cabeçalhos de identidade injetados pelo `gateway`. A proteção é
**topológica**: o `room` é um serviço interno e nunca é exposto fora da rede do cluster.

Invariante de segurança, que vale enquanto esta ADR estiver `accepted`:

- O `room` **não pode** ser alcançável por clientes. Só o `gateway` fala com ele.
  - Em produção: acesso por DNS interno do Kubernetes, sem `Service` do tipo LoadBalancer/NodePort nem Ingress
    apontando para o `room` ([0003](0003-casa-como-ator-com-dono.md)).
  - Em dev: `ROOM_ADDR` fica em `127.0.0.1` (default no `.env.example`). Não trocar para `0.0.0.0` numa máquina
    exposta.
- Quem puder falar direto com o `room` consegue forjar identidade e `is_owner` e entrar em qualquer casa,
  ignorando amizade e convite. Expor o `room` quebra toda a regra de acesso. Essa é a razão do invariante.

## Consequências

- Simples para a fatia 1a: o `room` não precisa conhecer o segredo do JWT nem consultar o `social`.
- A regra de acesso depende da topologia de rede, não só do código. A revisão de qualquer manifesto/compose que
  mude a exposição do `room` (`ROOM_ADDR`, `Service`, Ingress) é parte da fronteira de segurança.
- Dívida consciente registrada: endurecer a fronteira para não depender só da rede. Caminhos possíveis, a decidir
  quando a fatia de produção chegar:
  - repassar o próprio JWT para o `room` e validá-lo lá (reusa o segredo já existente); ou
  - um segredo compartilhado gateway↔room num cabeçalho, verificado pelo `room`; ou
  - mTLS entre os serviços internos.
- O `/internal/house-access` do `social` segue a mesma lógica: sem autenticação própria, protegido por não ser
  roteado pelo `gateway` (só `/api/*` e `/auth/*` chegam ao `social`) e por não ser exposto. O mesmo invariante
  de não-exposição se aplica ao `social`.
