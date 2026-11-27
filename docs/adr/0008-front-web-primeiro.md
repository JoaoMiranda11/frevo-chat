---
status: accepted
---

# Front web primeiro, Tauri depois

O front é separado do backend: React + Vite, com a casa desenhada em canvas com PixiJS (WebGL), não em DOM. O
app desktop em Tauri fica para depois e vai embrulhar o mesmo código.

## Consequences

- O Tauri no Linux usa WebKitGTK, que historicamente tem suporte fraco a WebRTC; a voz pode não funcionar lá.
  Testar isso cedo quando o Tauri entrar.
