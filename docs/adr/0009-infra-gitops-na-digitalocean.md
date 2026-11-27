---
status: accepted
---

# Infra GitOps na DigitalOcean

Produção num cluster DOKS na DigitalOcean. Kubernetes, ArgoCD e Terraform foram escolhidos para praticar, não
por necessidade de escala.

- **Terraform** cria o que fica fora do cluster: DOKS, VPC, firewall, bucket do Spaces, banco gerenciado (se
  houver) e DNS na Cloudflare. O estado fica no Spaces (backend S3). O Terraform também instala o ArgoCD (provider
  Helm) e a aplicação raiz.
- **ArgoCD** cuida de tudo dentro do cluster, no padrão app-of-apps, com overlays do Kustomize por ambiente.
- **GitHub Actions** testa, publica as imagens no GHCR e atualiza a tag nos manifests; o ArgoCD sincroniza.

Até o servidor da DO ser contratado, o mesmo ArgoCD roda num k3d local exposto pelo túnel da Cloudflare (o do
`whisper-hotel`). Na DO, o túnel pode continuar na frente do ingress para o tráfego HTTP, evitando o custo de
um load balancer.
