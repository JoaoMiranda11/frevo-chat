---
status: accepted
---

# Backend em Rust na main

A `main` implementa o backend em Rust (Tokio e Axum). A branch `manual` guarda o esqueleto em Go e é um sandbox
para experimentar à mão; não é a linha do produto.

Rust foi descartado na [0001](0001-backend-em-go.md) porque a iteração em Go era mais rápida e o ecossistema de
WebRTC (Pion, LiveKit) estava mais maduro lá. A decisão agora é a inversa na `main`: o backend acompanha o
estudo de Rust, e o LiveKit continua sendo o SFU da voz (o serviço `room` só controla as assinaturas). O modelo
da casa como ator da [0003](0003-casa-como-ator-com-dono.md) permanece; a tarefa do ator é uma task Tokio em vez
de uma goroutine.

## Consequences

- `gateway`, `social` e `room` são três binários no mesmo workspace Cargo. O front continua React + Vite + PixiJS.
- O contrato da fatia 1a que o React já fala fica: cookie `frevo_session` (JWT HS256), JSON no WebSocket da casa,
  acesso só do dono, de amigos ou de convidados. O Protobuf descrito em `proto/` continua sendo o alvo do
  WebSocket binário e ainda não está ligado.
- O algoritmo do JWT e o envio do token no handshake seguem em aberto, como na [0011](0011-autenticacao-google-oauth-e-jwt.md).
  A fatia 1a assina com HS256 e lê o cookie no `gateway` antes de abrir o socket.
