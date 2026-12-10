# Frevo Chat — especificação de produto e arquitetura

**Estado:** proposta inicial para revisão. A base de implementação consultada é o commit `9ac4788`. As seções de requisitos e diretrizes registram o pedido de produto. Os contratos e critérios de aceite abaixo descrevem o desenho proposto e orientam a implementação futura.

## Experiência e requisitos

O Frevo Chat é um hotel social isométrico inspirado em Habbo Hotel. A unidade de convivência é o apartamento, chamado de **casa** no código. A pessoa decora sua casa, recebe a galera e conversa enquanto os avatares se movem. Uma visita deixa dois tipos de experiência com ciclos de vida diferentes.

| Requisito | Comportamento esperado |
|---|---|
| Visita e lotação | O dono, seus amigos e pessoas com convite válido podem entrar. Cada apartamento começa pequeno. Sete ocupantes é a referência atual, sujeita à decisão sobre os planos. O servidor arbitra a última vaga mesmo quando duas entradas são simultâneas. |
| Conversa efêmera e proximidade | A posição no apartamento determina quem ouve a voz. O texto da sessão expira e quem chega depois não recupera conversas passadas. Propõe-se aplicar proximidade também ao texto. Raio, atenuação, duração na tela e regra para quem se afasta ficam para teste de experiência. |
| Decoração e murais | O dono posiciona móveis e instala murais identificáveis. Visitantes autorizados podem publicar uma frase ou um meme em um mural específico. Planta, objetos e publicações sobrevivem a visitas e reinícios. O dono precisa poder remover conteúdo e o visitante precisa poder denunciá-lo. |
| Transmissão de tela | Um ocupante inicia e encerra o compartilhamento. Outros ocupantes escolhem assistir. A sessão termina ao sair da casa ou revogar a captura. Ainda é preciso decidir quem pode transmitir e quantas transmissões cabem em uma casa. |
| Expansão paga | A ampliação exige pagamento confirmado. A proposta inicial aumenta área decorável e vagas, modeladas como limites independentes. Preço, teto, compra avulsa ou assinatura e regras de estorno dependem de decisão de produto. |

Jogos, espaços públicos e reprodução sincronizada de vídeos ficam para fatias posteriores. Compartilhar a tela já faz parte deste escopo.

## Diretrizes tecnológicas

- **Frontend:** React e Vite, PixiJS para o cenário isométrico e Tauri com Rust para o aplicativo desktop. Web e desktop compartilham interface e protocolo. O desktop requer validação própria do OAuth, dos cookies da sessão e da permissão de captura de tela em cada plataforma suportada.
- **Backend:** microsserviços em Kubernetes. Go, Python e Rust são opções por serviço. Os serviços existentes usam Rust com Axum e Tokio. A escolha de outra linguagem deve ter um motivo no serviço, como biblioteca, operação ou perfil de processamento.
- **Eventos:** Kafka integra mudanças duráveis entre serviços. Postgres mantém o estado transacional, com propriedade dos dados por serviço. Redis é candidato para localizar a instância responsável por cada casa em múltiplas réplicas. LiveKit transporta mídia via WebRTC. Objetos compatíveis com S3 guardam imagens dos murais.
- **Ambientes:** um projeto Docker Compose e um único `make up` devem iniciar toda a aplicação implementada localmente. A base versionada acima inclui Postgres no Compose e executa os serviços separadamente. A ampliação do Compose para gateway, social, room e web foi preparada em separado. Kafka, armazenamento de objetos e LiveKit entram conforme as respectivas fatias. O destino do backend é Kubernetes, com manifests e entrega GitOps conforme as ADRs de infraestrutura.

## Fronteiras e propriedade dos dados

| Componente | Responsabilidade e contrato |
|---|---|
| Gateway | Expõe HTTP e WebSocket, valida o JWT do cookie, consulta o social para autorizar a visita e encaminha a conexão ao room responsável. A identidade encaminhada vem da sessão validada. |
| Social | Mantém perfil, amizade e convites. Faz OAuth Google, emite a sessão e responde à consulta interna de acesso à casa. |
| Room | Um ator por apartamento ocupado serializa admissões e movimentos, mantém participantes e posições em memória e determina proximidade. Ao abrir a casa, carrega planta e capacidade do house. Ao reconectar, envia um retrato atual da casa e da ocupação. |
| House (proposto) | Autoridade sobre planta, móveis, murais, posts e capacidade adquirida. Autoriza cada alteração, persiste a revisão da casa e registra os eventos na transação. |
| Mídia (proposto) | Autoriza upload com tamanho e formatos aceitos, valida o objeto antes da publicação e associa uma referência estável ao post. Downloads devem respeitar a visibilidade da casa. |
| Pagamentos (fronteira proposta) | Verifica a confirmação do provedor e registra a compra pelo identificador externo. House aplica a concessão uma única vez. Provedor, linguagem e necessidade de deploy separado ficam em aberto. |
| LiveKit | Entrega áudio e tela aos assinantes autorizados. A emissão de credenciais de mídia depende de admissão na casa. O backend controla permissões de assinatura de áudio segundo a proximidade. |

O gateway é a entrada pública do backend de aplicação. O endpoint de mídia precisa ser alcançável pelos clientes. O room e as rotas internas do social permanecem privados. No Kubernetes, aplicar política de rede que permita conexões de entrada no room apenas do gateway, conforme a [ADR 0013](adr/0013-fronteira-de-confianca-gateway-room.md). No Compose, revisar também a conectividade entre serviços dentro da rede. Para produção, validar segredos obrigatórios e cookies seguros conforme a [proposta da ADR 0014](adr/0014-configuracao-e-segredos-dos-servicos.md).

## Fluxos e garantias a revisar

1. **Admissão e reconexão.** O gateway consulta o social antes do upgrade. O roteamento leva as conexões de uma casa ao mesmo ator. O ator concede ou recusa a vaga antes de liberar mídia. A proposta é contar pessoas únicas, incluindo o dono. Uma reconexão precisa substituir a sessão anterior ou obedecer a uma política explícita de múltiplas abas. Em Kubernetes, o diretório precisa impedir dois donos ativos para a mesma casa durante uma troca de pod. O mecanismo de exclusão e o comportamento durante a indisponibilidade do diretório exigem revisão.
2. **Movimento, voz e texto.** O cliente envia intenção de movimento. O room valida a posição e recalcula a vizinhança. Movimento e texto trafegam pelo WebSocket. Voz e tela seguem via WebRTC. Corpos de mensagens, gravações e capturas ficam fora de Postgres, Kafka, logs e traces. Ao sair, o participante perde acesso às assinaturas. A recuperação após queda recompõe o estado durável e descarta a conversa anterior.
3. **Mural.** O visitante seleciona o mural pelo identificador. Para um meme, envia primeiro a imagem autorizada e validada. O house verifica permissão na gravação, associa o objeto ao post e grava publicação e outbox na mesma transação. A interface confirma a publicação depois do commit. Visitantes conectados recebem a atualização. Remoção e denúncia precisam de regras de visibilidade, retenção e descarte do objeto, inclusive quando o upload foi abandonado.
4. **Pagamento.** O provedor confirma o pagamento ao backend. O processamento deduplica notificações e a concessão é vinculada à compra e à casa. O house persiste os novos limites e publica a revisão. Um room ativo atualiza a capacidade sem desalojar visitantes. Definir como conciliar uma confirmação perdida e como tratar redução de plano com móveis ou ocupantes acima do novo limite.

## Entrega e consumo de eventos

A proposta usa outbox transacional e entrega pelo menos uma vez. Cada evento carrega identificador, tipo, versão do contrato, instante, identificador do agregado e revisão. Para alterações da casa, a chave Kafka é o identificador do apartamento. A ordem vale dentro de uma partição de um tópico. Consumidores precisam tolerar duplicatas, retomada após falha e lacunas entre revisões. O house continua sendo a fonte para recarregar um retrato consistente.

| Evento proposto | Origem | Efeito esperado |
|---|---|---|
| HouseLayoutChanged | House | Room atualiza a decoração da casa aberta. |
| MuralPostCreated / MuralPostRemoved | House | Room sinaliza a mudança aos visitantes. O evento referencia o post e o mural. A leitura de conteúdo passa pela autorização. |
| ApartmentCapacityChanged | House | Room atualiza os limites a partir da revisão confirmada. |

Com vários pods de room, um grupo consumidor Kafka pode entregar o evento a um pod diferente do que hospeda a casa. O roteamento até o dono e a recuperação de eventos durante a transferência de propriedade precisam ser definidos antes do rollout com réplicas. Monitorar atraso da outbox, falhas de consumo, admissões recusadas e erros de mídia usando métricas sem conteúdo das conversas.

## Fatias e critérios de aceite

| Fatia | Evidência para aceitar |
|---|---|
| Base local e visita | Um único `make up` inicia a stack. Dois perfis reais entram pelo Google, fazem convite, visitam a mesma casa e veem o movimento. Com uma vaga restante e duas tentativas simultâneas, uma é admitida. A validação de integração requer Postgres acessível. |
| Casa, mural e Kafka | O dono instala dois murais. Um visitante publica um meme no mural escolhido. Outro visitante vê a atualização. Após reinício, planta e post permanecem e a conversa anterior desaparece. Interromper e retomar o publicador preserva a atualização sem duplicar o post. |
| Voz e tela | Três pessoas demonstram a mudança de audibilidade ao se aproximar e afastar. Dois clientes em redes distintas conseguem assistir e encerrar uma transmissão. Ao sair da casa, o cliente perde a mídia. |
| Expansão | A confirmação de compra amplia os limites contratados na casa aberta. Repetir a confirmação preserva a mesma concessão. Uma compra pendente mantém os limites anteriores. |
| Kubernetes e desktop | Duas réplicas demonstram roteamento por casa, lotação e recuperação após queda do pod dono. No Tauri, validar login, microfone, captura e encerramento da transmissão nas plataformas escolhidas. |

## Pontos para a revisão inicial

- **Produto:** confirmar capacidade inicial, alcance do texto, visibilidade dos memes, papel do dono quando a casa está cheia e o que cada expansão compra.
- **Distribuição:** escolher como coordenar propriedade da casa, roteamento do WebSocket, entrega dos eventos ao ator e recuperação após falha. Identificar a menor implementação verificável na primeira fatia.
- **Privacidade e moderação:** definir denúncia de conteúdo persistente e tratamento de abuso em sessão efêmera sem criar histórico de chat. Validar autorização efetiva das assinaturas de mídia.
- **Coerência das decisões:** a [ADR 0012](adr/0012-backend-em-rust-na-main.md) registra a escolha histórica de Rust na main e a [ADR 0008](adr/0008-front-web-primeiro.md) prioriza a web. Revisar essas decisões à luz do backend poliglota e do alvo desktop Tauri. Conciliar a expansão paga com a descrição atual de projeto sem fins lucrativos e com a decisão anterior de monetização pendente.
- **Operação:** avaliar custo mínimo de Kafka, LiveKit e Postgres nas fatias locais e no cluster. Definir metas de latência, carga e recuperação a partir de medições.

Referências do repositório: [Kafka](adr/0002-microsservicos-por-eventos-com-kafka.md), [ator da casa](adr/0003-casa-como-ator-com-dono.md), [voz](adr/0004-voz-por-aproximacao-com-livekit.md), [chat efêmero](adr/0005-chat-efemero.md), [outbox](adr/0006-postgres-schema-por-servico-e-outbox.md) e [armazenamento de objetos](adr/0007-armazenamento-de-objetos-s3.md).
