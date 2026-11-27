---
status: accepted
---

# Manifests num repositório GitOps separado

O código fica no monorepo `frevo-chat` (`apps/web`, `services/*`, `proto/`, `infra/terraform`) e os manifests
do Kubernetes ficam num repositório GitOps separado, que o CI atualiza. Assim, os commits automáticos de tag
não poluem o histórico do código e o ArgoCD observa um repositório só de manifests.

## Considered Options

- **Repositório separado** (proposto): histórico limpo, permissões separadas para o CI.
- **`deploy/` no monorepo**: mais simples, uma mudança de código e manifest no mesmo commit.
