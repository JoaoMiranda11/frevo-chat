---
status: accepted
---

# Mídia em armazenamento de objetos compatível com S3

As mídias dos recados (imagens, vídeos) ficam em armazenamento de objetos compatível com S3, e o banco guarda
só a referência. O upload vai direto do cliente, com URL pré-assinada emitida pelo serviço `media`.

Em produção usamos **DigitalOcean Spaces** (barato e sem precisar gerir volumes de mídia no cluster); no
ambiente local (k3d / docker compose) usamos **MinIO**, mantendo a mesma API S3.
