---
status: accepted
---

# Autenticação com Google OAuth e JWT

> A [0016](0016-login-com-senha-e-cadastro-por-convite.md) acrescenta login com senha e fecha o cadastro por convite.

A entrada no `frevo-chat` é feita exclusivamente via **Google OAuth**, no serviço `social`, desde a fatia 1a.
Na `main` isso é Rust ([0012](0012-backend-em-rust-na-main.md)); na branch `manual`, Go. Não há senha própria
nem vinculação de múltiplos provedores.

No primeiro login, a pessoa passa por uma tela inicial para escolher um apelido único (`@handle`); nome e foto
do Google servem apenas como sugestão.

## Emissão e sessão

- O serviço `social` emite e renova os JWTs; o `gateway` apenas valida a assinatura.
- Os tokens são trafegados em cookies `HttpOnly` e `Secure` (HTTPS).

A fronteira de confiança entre o `gateway` e o `room` no handshake do WebSocket está na
[0013](0013-fronteira-de-confianca-gateway-room.md).

## Em aberto (detalhes de implementação)

- Algoritmo de assinatura do JWT (EdDSA/JWKS vs HS256).
