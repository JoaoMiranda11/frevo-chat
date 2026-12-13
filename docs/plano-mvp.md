# Frevo Chat — plano de execução do MVP

**Estado:** plano montado em 2026-12-13, aguardando aprovação do dono do produto. Nada foi executado. Implementa a
[especificação do MVP](spec-mvp.md). As tarefas estão no board (épico "MVP"), uma por PR, com o mesmo código usado
aqui (`W2-3`, por exemplo).

## Onde paramos

- A fatia "Base local e visita" está validada com dois perfis reais e aberta nos PRs #1 a #6, à espera de merge.
  Ordem: #1, #2, #3, #4, #6; o #5 é independente.
- A spec do MVP e este plano estão no PR #7.
- Os serviços locais estão parados; o volume do banco foi mantido. `make up` sobe tudo de novo depois do merge do #1.
- **Próximo passo:** o dono do produto aprova (ou ajusta) este plano e faz o merge dos PRs #1 a #7. Depois disso a
  execução começa pela onda 0.
- `make continue` reabre a sessão do gestor que montou este plano. Sem ela, abre uma sessão nova apontada para este
  arquivo.

## Como o trabalho é conduzido

Um gestor (Claude Code) orquestra agentes: escolhe modelo e esforço, parte as tarefas, revisa todo diff e roda os
testes antes de abrir PR. Cada PR passa por revisão adversarial de um agente diferente do que escreveu. O gestor abre
os PRs; o merge é sempre do dono do produto. Pontos de parada: aprovação de spec e de plano, escolha da direção visual
e tudo o que depende de conta, domínio ou credencial.

## Frentes

| Frente | O que entrega |
|---|---|
| W1 Acesso | Login com senha, cadastro fechado por convite, administrador, link único de convite, redefinição de senha |
| W2 Voz | LiveKit no `make up`, credencial de mídia depois da admissão, voz por aproximação, controles de microfone |
| W3 Transmissão | Uma por casa, iniciar e encerrar, assistir por escolha, o dono encerra a de outro |
| W4 Interface | Direção visual escolhida pelo dono, componentes, telas de entrada, casa e painel de pessoas |
| W5 Sustentação | CI, keepalive, expulsão, cookie sem apelido, reconexão, verificação de origem e limite de taxa |
| W6 Publicação | Servidor único com HTTPS, mídia alcançável de fora, backup do banco |

## PRs

Tamanho: P é menos de meio dia de trabalho de agente, M é cerca de um dia, G é mais que isso.

### W5 Sustentação

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W5-1 | CI nos PRs | P | — | `cargo fmt`, `clippy -D warnings`, testes, testes de integração com Postgres, build e testes do front, `docker compose config`. Testes de navegador ficam fora do caminho obrigatório no início. |
| W5-2 | Renovar cookie sem apelido (FREVO-17) | P | W5-1 | `GET /api/me` reemite o cookie quando apelido, nome ou foto do token diferem do banco. |
| W5-3 | Origem do WebSocket e limite de taxa no gateway | M | W5-1, ADR 0021 | Recusa upgrade com `Origin` diferente de `WEB_ORIGIN`. Balde de fichas por IP, mais rígido em `/auth/*`. Só confia em `X-Forwarded-For` vindo de `TRUSTED_PROXY_CIDR`. |
| W5-4 | Keepalive do WebSocket (FREVO-18) | P | W5-1 | O `room` manda ping a cada 15 s e fecha sem resposta em 30 s. O gateway repassa ping e pong e tem prazo de leitura de 45 s. Intervalos configuráveis para teste rápido. |
| W5-5 | Expulsar visitante | M | W1-1, W2-2, ADR 0019 | `POST /api/houses/{apelido}/kick` no gateway, que chama o `social` (confere dono, revoga convite, grava bloqueio de 5 min) e o `room` (fecha a conexão e corta a mídia). Um único caminho de limpeza para sair, expulsar e cair. |
| W5-6 | Sessão da casa fora do `App.tsx` e reconexão automática | M | W5-4 | Hook `useHouseSession` com estados explícitos e espera crescente até 10 s. Não reconecta em expulsão, sessão substituída ou casa cheia. |

### W1 Acesso

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W1-1 | Migrações versionadas, schema de acesso e administrador | M | W5-1, ADR 0015 aceita, ADR 0018 | `sqlx::migrate!` com ledger no schema `social`. Colunas de senha, tabelas de link de convite e de redefinição (códigos guardados como hash). `ADMIN_EMAILS` validado no boot; `is_admin` em `/api/me`. |
| W1-2 | Login com e-mail e senha | M | W1-1 | Argon2id fora das threads do Tokio, com concorrência limitada. Erro genérico que não revela se o e-mail existe. Limite de tentativas por conta. Quem entrou pelo Google pode definir senha. |
| W1-3 | Cadastro fechado e link único de convite | M | W1-2 | Link do administrador cria conta e é de uso único; link dos demais só leva quem já tem conta para a casa. Consumo do convite e criação da conta na mesma transação. O callback do Google deixa de criar perfil sem convite. |
| W1-4 | Link de redefinição de senha | P | W1-2 | Só o administrador emite. Uso único, prazo de 2 h. Sessões emitidas antes da troca de senha deixam de valer. |
| W1-5 | Primeiro administrador e `make dev-session` | P | W1-3 | Comando que gera o primeiro convite de cadastro num banco vazio, sem abrir exceção nas rotas HTTP. |

Cuidado de segurança no W1-3: ligar um login do Google a uma conta de senha pelo e-mail é seguro só enquanto as contas
nascem de convite do administrador, porque o e-mail da conta de senha não é confirmado. A ADR 0018 registra isso.

### W2 Voz

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W2-0 | Prova: o servidor impede ouvir quem está longe | P | W2-1 | Teste descartável com um cliente adulterado tentando assinar o áudio de alguém distante. Decide o mecanismo do W2-3. |
| W2-1 | LiveKit no Compose e configuração de mídia | P | W5-1 | Imagem com versão fixa. `LIVEKIT_URL`, `LIVEKIT_PUBLIC_URL`, chave e segredo validados no boot. |
| W2-2 | Credencial de mídia depois da admissão | M | W2-1, W5-4, ADR 0017 | O `room` envia a credencial pelo WebSocket só depois de admitir. Só microfone, validade curta (2 a 5 min) com renovação. Ao sair, remove o participante do LiveKit. Chamadas ao LiveKit nunca bloqueiam o ator da casa. |
| W2-3 | Vizinhança e assinaturas de áudio | M | W2-0, W2-2 | Distância com raio configurável e folga para não oscilar na borda. Só dispara chamada quando alguém cruza a borda. Só faixas de microfone. |
| W2-4 | Voz no navegador | G | W2-3, W5-6 | Entra sem assinar nada por conta própria. Volume pela distância com Web Audio. Mudo, escolha de microfone, aviso de permissão, "ativar áudio" quando o navegador bloqueia, indicador de quem fala. |

### W3 Transmissão

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W3-1 | Estado da transmissão no `room` | M | W2-3 | Uma vaga de transmissão por casa. Permissão de publicar tela dada ao vivo. Assistir liga a assinatura sem depender da distância. O dono encerra a de outro. Vaga liberada se a captura não começar em 20 s. |
| W3-2 | Transmissão no navegador | M | W2-4, W3-1 | Captura com áudio quando o navegador oferece. Botão "Assistir". Parar pelo navegador encerra para todos. |

### W4 Interface

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W4-1 | Cenário sem redesenho total | M | W5-1 | Avatares mantidos por id, movimento suave, ordem de profundidade, anel de quem fala, paleta vinda de tema. |
| W4-2 | Presença de amigos e rotas do front | M | W5-6 | `GET /api/presence` sem revelar casas de desconhecidos. Rotas `/invite/<código>` e `/reset-password/<código>`. |
| W4-3 | Três direções visuais navegáveis | M | W5-1 | Quatro telas por direção: entrada, casa com voz, transmissão, painel de pessoas. **O dono escolhe uma.** |
| W4-4 | Tokens e componentes | M | W4-3 escolhida | Cores, tipografia e componentes base; nenhuma cor solta fora dos tokens. |
| W4-5 | Telas de entrada, convite, primeiro acesso e redefinição | M | W1-3, W1-4, W4-2, W4-4 | A casa de destino sobrevive ao redirecionamento do Google. Mensagem clara para quem não tem convite. |
| W4-6 | Casa com voz, transmissão e estados de conexão | M | W2-4, W3-2, W4-1, W4-4 | Barra de voz, visualizador da transmissão, chat, avisos de conexão, expulsão e casa cheia. |
| W4-7 | Painel de pessoas refeito | M | W1-3, W1-4, W4-2, W4-4, W5-5 | Quem está na casa, amigos com presença, entrar com um clique, copiar link de convite, expulsar, ferramentas do administrador. |

### W6 Publicação

| PR | Título | Tam. | Depende de | Pontos de desenho |
|---|---|---|---|---|
| W6-1 | Imagem de produção do front | P | W5-1 | Build estático com retorno para `index.html`, para os links de convite funcionarem ao recarregar. |
| W6-2 | Servidor único com HTTPS e TURN | M | W2-1, W5-3, W6-1, ADR 0020 | Compose de produção com `APP_ENV=prod`, Caddy com certificado automático, LiveKit com IP externo e TURN embutido. Roteiro de publicação. |
| W6-3 | Backup do Postgres | P | W6-2 | Dump diário, cópia fora do servidor e teste de restauração como condição para convidar gente. |

## Ondas

Quatro trilhas correm em paralelo sem tocar os mesmos arquivos. Dentro de cada trilha a ordem é fixa.

| Onda | `social` | `room` e LiveKit | gateway e infra | front |
|---|---|---|---|---|
| 0 | W5-1 e as ADRs | — | — | — |
| 1 | W5-2, W1-1 | W2-1, W5-4, W2-0 | W5-3, W6-1 | W4-3, W4-1 |
| 2 | W1-2 | W2-2 | W6-2 | W5-6 |
| 3 | W1-3, W1-4 | W2-3 | W6-3 | W4-2, W4-4 |
| 4 | W1-5 | W3-1, W5-5 | — | W2-4, W3-2 |
| 5 | — | — | — | W4-5, W4-6, W4-7 |

Arquivos disputados, sempre em série: `services/room/src/house.rs` e `ws.rs` (W5-4, W2-2, W2-3, W3-1, W5-5);
`services/social/src/http.rs` e `store.rs` (W5-2, W1-1, W1-2, W1-3); `apps/web/src/App.tsx` e `wsProtocol.ts` (o
W5-6 entra antes de tudo que mexe neles).

## ADRs a escrever antes do código

| ADR | Decisão | Recomendação |
|---|---|---|
| 0015 | Migrações de banco (hoje proposta no PR #2) | Aceitar como está |
| 0017 | Quem emite a credencial de mídia, como o `room` fala com o LiveKit, o que acontece se o LiveKit cair | O `room` emite pelo WebSocket; se o LiveKit cair, a casa segue com movimento e chat e avisa que a voz está fora |
| 0018 | De onde vem o administrador, primeiro acesso, regras do link de convite | `ADMIN_EMAILS` na configuração; comando de primeiro convite; link dos demais vale várias vezes dentro do prazo |
| 0019 | Caminho da expulsão | Gateway orquestra `social` e `room`, que seguem sem falar entre si |
| 0020 | Topologia de publicação e TURN | Um servidor com Compose e Caddy; TURN embutido do LiveKit |
| 0021 | Limite de taxa e confiança no IP do proxy | Em memória no gateway, sem Redis |

A escolha entre a biblioteca oficial `livekit-api` (versão fixa) e um cliente HTTP fino fica para a ADR 0017, depois
do W2-0.

## O que a pesquisa do LiveKit mostrou

Consulta à documentação oficial em 2026-12-13:

- A documentação não garante que o servidor impeça um cliente adulterado de assinar o áudio de quem está longe. Por
  isso existe o W2-0. Se a prova falhar, a alternativa é combinar as assinaturas com permissões por faixa, e em último
  caso uma sala de mídia por grupo de vizinhos.
- No LiveKit hospedado por nós, remover um participante não invalida a credencial dele. Daí a validade curta e a
  checagem de reentrada.
- A permissão de transmitir a tela pode ser dada ao vivo, sem reconectar.
- Existe gerador oficial de configuração para um servidor único com Caddy e TURN na porta 443, que pede um subdomínio
  próprio para o TURN.
- Entregas de webhook não são garantidas: servem de complemento ao estado do `room`, nunca de fonte única.

Nomes de API do cliente, flags do Chrome para mídia falsa e dimensionamento do servidor vieram sem confirmação na
documentação e precisam ser conferidos na implementação.

## Plano de testes

| Critério da spec | Automático | Com pessoas |
|---|---|---|
| Voz muda ao se aproximar e afastar | Testes da vizinhança; teste com LiveKit real conferindo assinaturas; três abas do Chrome com microfone falso medindo áudio recebido | Três pessoas em três redes, uma delas celular; ajuste do raio de ouvido |
| Transmissão por escolha, encerra para todos | Testes do estado no `room`; abas do Chrome com captura falsa | Seletor de tela real em pelo menos dois sistemas |
| Sair ou ser expulso corta a mídia | Teste de integração e teste de navegador conferindo que o áudio para | Conferência durante a chamada de três |
| Do convite a falar em menos de 1 minuto | Roteiro cronometrado de navegador | Uma pessoa que nunca viu o produto, sem ajuda |
| Sem convite não nasce conta | Testes de integração, incluindo corrida no mesmo convite | Uma conta Google sem convite no servidor publicado |
| Conexão morta libera a vaga | Teste com intervalos curtos | Modo avião no celular |

## Riscos

1. **Mídia entre redes reais.** O servidor publicado (W6-2) sobe na onda 2, antes do acabamento visual, e a primeira
   chamada entre redes acontece logo depois do W2-4.
2. **Cliente adulterado ouvindo de longe.** Resolvido ou redesenhado no W2-0, antes do W2-3.
3. **LiveKit lento travando a casa.** As chamadas saem do ator desde o W2-2.
4. **Conflitos nos arquivos disputados.** Ordem fixa por trilha e o W5-6 cedo.
5. **Escolha visual segurando o front.** O W4-3 começa na onda 1 e o trabalho sem dependência visual segue em paralelo.

## O que depende do dono do produto

- Merge dos PRs #1 a #7.
- Escolher a direção visual quando o W4-3 ficar pronto.
- Para publicar: um domínio com controle de DNS, uma conta num provedor de servidor, o orçamento mensal, o cliente
  OAuth do Google de produção e o e-mail do administrador.
- Três pessoas em redes diferentes para o teste final.

## Estimativa

Números aproximados, a refinar por tarefa na execução.

| Medida | Valor |
|---|---|
| PRs | 27 (9 P, 17 M, 1 G) |
| Trabalho de agente somado | cerca de 30 horas |
| Calendário, com quatro trilhas e as paradas de aprovação | 6 a 9 dias |
| Tokens, somando escrita, revisão e testes | 25 a 35 milhões |
| Servidor | de 5 a 24 dólares por mês, conforme o provedor |
