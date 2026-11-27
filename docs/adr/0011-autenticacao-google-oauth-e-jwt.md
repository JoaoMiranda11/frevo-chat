---
status: accepted
---

# Autenticação com Google OAuth e JWT

A entrada no `frevo-chat` é feita exclusivamente via **Google OAuth**, implementado diretamente em Go no
serviço `social`, desde a fatia 1a. Não há senha própria nem vinculação de múltiplos provedores.

No primeiro login, a pessoa passa por uma tela inicial para escolher um apelido único (`@handle`); nome e foto
do Google servem apenas como sugestão.

## Emissão e sessão

- O serviço `social` emite e renova os JWTs; o `gateway` apenas valida a assinatura.
- Os tokens são trafegados em cookies `HttpOnly` e `Secure` (HTTPS).

## Em aberto (detalhes de implementação)

- Algoritmo de assinatura do JWT (EdDSA/JWKS vs HS256).
- Forma de autenticação no handshake do WebSocket da casa.
