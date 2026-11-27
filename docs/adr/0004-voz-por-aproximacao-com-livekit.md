---
status: accepted
---

# Voz por aproximação com LiveKit

A voz e a transmissão passam por um LiveKit auto-hospedado (SFU em Go), em vez de um servidor de mídia próprio
ou de P2P em malha. O serviço `room` conhece a posição de cada avatar, emite os tokens do LiveKit e controla
quem assina o áudio de quem chamando a API do servidor do LiveKit (`UpdateSubscriptions`) sempre que a
vizinhança muda — assim o cliente não consegue ouvir quem está longe. O cliente ajusta o volume pela distância
com a Web Audio API. Não há mistura de áudio no servidor.

## Consequences

- A mídia do WebRTC usa UDP e não passa pelo túnel da Cloudflare, que só serve HTTP e WebSocket. Nos testes, é
  preciso abrir portas UDP ou usar TURN (inclusive TURN sobre TLS na 443). Na DO, o LiveKit roda com
  `hostNetwork` num nó dedicado, com a faixa UDP liberada no firewall pelo Terraform, sem load balancer.
- A sessão de assistir não usa o LiveKit: é um embed (YouTube) com o tempo sincronizado pela casa.
