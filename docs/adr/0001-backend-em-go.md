---
status: superseded
superseded-by: "0012"
---

# Backend em Go

Substituída na `main` pela [0012](0012-backend-em-rust-na-main.md). O texto abaixo vale para a branch `manual`.

O backend é escrito em Go. As goroutines dão um modelo simples para muitas conexões em tempo real, a iteração
é mais rápida que em Rust e o melhor ecossistema de WebRTC está em Go (Pion, LiveKit). Rust foi considerado e
só compensaria se o objetivo fosse aprender Rust.
