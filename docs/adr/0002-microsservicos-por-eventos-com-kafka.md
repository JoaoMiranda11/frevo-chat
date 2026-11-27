---
status: accepted
---

# Microsserviços por eventos com Kafka, fora do caminho do tempo real

O sistema é dividido em microsserviços em Go que se comunicam por eventos no Kafka. A escala não pede isso: a
escolha é deliberada para praticar Kafka e arquitetura orientada a eventos.

O Kafka não fica no caminho do tempo real. Movimento, presença e chat precisam de milissegundos e ficam na
memória do processo dono da casa ([0003](0003-casa-como-ator-com-dono.md)). O Kafka carrega eventos
assíncronos, como `mural.posted`, `media.uploaded`, `friendship.accepted` e `house.visited`.

## Consequences

- Contratos dos eventos e chamadas internas em Protobuf, versionados com `buf` em `proto/`.
- Chamadas síncronas entre serviços (como `gateway -> social/house` e `room -> house`) usam gRPC ou Connect
  reaproveitando os mesmos contratos em `proto/`.
- Consumidores idempotentes, porque o Kafka reentrega.
- Eventos emitidos por serviços com banco usam outbox ([0006](0006-postgres-schema-por-servico-e-outbox.md)).
  O `room` não tem banco, então publica eventos não críticos como `house.visited` direto no Kafka, aceitando
  eventual perda.
- Strimzi em KRaft com um broker só no começo; o Kafka consome bastante memória.
- Comunicação em tempo real entre pods (como o `notifier` avisar quem está online) vai por Redis pub/sub, não
  pelo Kafka.
