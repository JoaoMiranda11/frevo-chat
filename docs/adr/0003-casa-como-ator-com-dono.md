---
status: accepted
---

# Casa como ator com dono

Cada casa ativa é um ator: uma goroutine que guarda o estado da casa (até 7 pessoas) e roda um tick fixo (10 a
20 Hz). O servidor é a autoridade e move os avatares no grid com A*.

Nas fatias iniciais, o serviço `room` roda com 1 réplica (acessada pelo DNS interno do Kubernetes), o que já
suporta dezenas de casas sem roteamento extra. Quando escalar para múltiplos pods, a descoberta do pod dono de
cada casa usa um diretório no Redis (`casa_id -> pod_addr` com lease/TTL via `SET NX EX`), permitindo escalar
o `room` horizontalmente sem mover nem derrubar casas já abertas — diferente de hash sobre `StatefulSet`, que
redistribui casas a cada mudança no número de pods.

## Consequences

- O cliente fala com a casa por WebSocket binário (Protobuf), recebendo só as mudanças de estado.
- O `room` não tem banco. O que persiste (layout, mural) vem do serviço `house`.
- O mesmo Redis serve de pub/sub para o `notifier` entregar avisos em tempo real para quem está online.
- Reiniciar um pod derruba as galeras dele; o lease expira e os clientes reconectam em outro pod saudável.
