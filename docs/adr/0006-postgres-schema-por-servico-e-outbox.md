---
status: accepted
---

# Postgres com um schema por serviço e outbox

Um único Postgres, com um schema e um usuário por serviço: a disciplina de banco por serviço sem pagar várias
instâncias. Nenhum serviço lê o schema de outro. Quem grava e publica evento usa o outbox pattern: grava a
mudança e o evento na mesma transação, e um relay publica no Kafka.

Em produção, o Postgres roda dentro do próprio cluster com **CloudNativePG** (operador Kubernetes), fazendo
backup contínuo no DigitalOcean Spaces. Isso evita o custo mensal de banco gerenciado e dá prática real com
workloads stateful no Kubernetes.
