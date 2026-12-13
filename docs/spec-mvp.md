# Frevo Chat — especificação do MVP

**Estado:** aprovada pelo dono do produto em 2026-12-13. Recorta a [especificação de produto e
arquitetura](spec-arquitetura.md), que continua valendo como visão de longo prazo. Onde as duas divergem sobre o que
entra agora, vale esta.

## O que é o MVP

Um chat de voz com transmissão de tela, dentro da casa isométrica, com uma interface excelente. A fatia "Base local e
visita" já entrega login, amizade, convite, visita e movimento. O MVP acrescenta voz, transmissão, acesso fechado por
convite e o acabamento da interface.

## O que a pessoa consegue fazer

1. Entrar pelo Google ou com e-mail e senha e chegar à própria casa sem atrito.
2. Receber um link de convite, criar a conta por ele e cair na casa de quem convidou.
3. Falar por voz por aproximação com a galera, com microfone, mudo e escolha de dispositivo.
4. Fazer uma transmissão da tela; quem está na casa escolhe assistir.
5. Ver quem está falando, quem está online e o estado da conexão (conectando, reconectando, erro).
6. Conversar por chat de texto, efêmero e para a casa toda, como hoje.

## Regras de produto

| Tema | Regra |
|---|---|
| Voz | Por aproximação: o `room` decide quem ouve quem pela posição dos avatares; o volume cai com a distância. Raio e curva de volume são ajustados em teste de experiência. |
| Transmissão | Uma por casa. Qualquer ocupante inicia e encerra a sua; o dono da casa pode encerrar a de outro. Assistir é escolha de cada um, e o som da transmissão não depende da distância. |
| Cenário | O cenário isométrico com avatares continua no centro da tela, com acabamento melhor. |
| Login | Dois modos: Google e e-mail com senha. O apelido continua sendo escolhido no primeiro acesso. |
| Cadastro | Fechado. Uma conta nova só nasce de um convite de cadastro válido, nos dois modos de login. Sem convite, a pessoa vê uma mensagem clara e nenhuma conta é criada. |
| Quem convida gente nova | Só o administrador, por enquanto. |
| Link de convite | Um link só. Emitido pelo administrador, cria a conta de quem não tem e leva para a casa dele. Emitido por qualquer outra pessoa, leva quem já tem conta para a casa de quem convidou e não cria conta. O convite por apelido continua existindo. |
| Senha | Sem recuperação por e-mail e sem confirmação de e-mail no MVP. Quem esquecer a senha recebe do administrador um link de redefinição de uso único. Quem entrou pelo Google pode definir uma senha depois. |
| Dono da casa | Pode expulsar um visitante: a conexão cai, o convite dele é revogado e a volta fica bloqueada por 5 minutos. |
| Lotação | Continua 7 pessoas, contando o dono. |
| Alcance | O MVP funciona pela internet, para amigos reais em redes diferentes, num servidor único e barato. |

## Critérios de aceite

- Três pessoas em redes diferentes entram na mesma casa e conversam por voz; ao se afastar e se aproximar, a
  audibilidade muda.
- Uma delas faz uma transmissão da tela, as outras escolhem assistir e veem; encerrar a captura encerra para todos.
- Sair da casa ou ser expulso corta voz e transmissão na hora.
- Uma pessoa nova vai do link de convite até estar falando em menos de 1 minuto, sem precisar de explicação.
- Um Google ou um e-mail sem convite não cria conta. Um convite de cadastro usado ou vencido é recusado.
- Uma conexão que some sem fechar libera a vaga dentro do prazo do keepalive.

## Interface

A interface é metade do MVP. Antes de codificar as telas, produzem-se duas ou três direções visuais como telas
navegáveis; o dono do produto escolhe uma e ela vira o guia de todas as telas. Entram no MVP: entrar e aceitar
convite, a casa com controles de voz e indicador de quem fala, o visualizador da transmissão, o painel de pessoas
refeito (amigos, presença, entrar com um clique, convidar por link) e os estados de erro e reconexão.

## O que entra por baixo

| Bloco | Conteúdo |
|---|---|
| Voz e transmissão | LiveKit conforme a [ADR 0004](adr/0004-voz-por-aproximacao-com-livekit.md). A credencial de mídia só é emitida depois da admissão na casa e perde a validade ao sair. |
| Acesso | Senha e cadastro por convite conforme a [ADR 0016](adr/0016-login-com-senha-e-cadastro-por-convite.md). |
| Sustentação | Keepalive do WebSocket, expulsão, renovação do cookie emitido antes do apelido, reconexão automática do cliente, limite de taxa e CI nos PRs. |
| Publicação | Servidor único com HTTPS e mídia alcançável de fora. O desenho vira ADR no plano. |

## Fora do MVP

Móveis e decoração, murais e recados, denúncia, serviço `house`, Kafka, Kubernetes com réplicas, aplicativo desktop,
expansão paga, sessão de assistir, jogos e espaços públicos. Voltam à fila quando o dono do produto reabrir.
