# frevo-chat

Hotel social de voz em que cada pessoa tem uma casa e recebe nela um grupo pequeno de amigos.

## Lugares

**Casa**:
O espaço isométrico de uma pessoa, onde ela recebe amigos ou quem recebeu convite (até 7 pessoas). Persiste
entre visitas.
_Avoid_: quarto, sala, room (no domínio; `room` é só o nome do serviço)

**Dono da casa**:
A pessoa a quem a casa pertence. Pode expulsar visitantes e apagar recados do próprio mural.
_Avoid_: host, admin

**Móvel**:
Um objeto posicionado no grid da casa que compõe o layout e pode bloquear passagem.
_Avoid_: mobi, furni, item

**Espaço público**:
Um lugar aberto que não pertence a ninguém. Fora do foco atual.
_Avoid_: lobby, praça

## Pessoas

**Galera**:
As pessoas presentes numa casa ao mesmo tempo (até 7 pessoas). Um grupo pequeno, não uma multidão.
_Avoid_: party, grupo, sala

**Avatar**:
A representação visual de uma pessoa andando no grid da casa.
_Avoid_: boneco, personagem, player

**Visitante**:
Quem está numa casa que não é a sua (seja amigo ou alguém que entrou por convite).
_Avoid_: guest

**Amigo**:
Alguém com quem existe uma amizade aceita pelos dois lados.
_Avoid_: contato, seguidor

**Convite**:
Permissão explícita dada para alguém (mesmo não sendo amigo) entrar numa casa.
_Avoid_: invite, link de sala

**Convite de cadastro**:
Convite emitido pelo administrador que também permite criar a conta. Uso único, com prazo.
_Avoid_: código de acesso, signup

**Administrador**:
Quem emite convite de cadastro e link de redefinição de senha. Hoje, só o criador do projeto.
_Avoid_: admin, moderador

**Presença**:
Indicação de que alguém está online ou dentro de uma casa no momento.
_Avoid_: status, online/offline (como substantivo)

## Conversa

**Voz por aproximação**:
A voz que se ouve mais alto quanto mais perto o avatar está, e que some com a distância.
_Avoid_: proximity chat, voz espacial

**Chat**:
Mensagens de texto trocadas na casa durante a visita. Efêmero: some quando a galera se desfaz.
_Avoid_: mensagem direta, DM

## Mural e moderação

**Mural**:
O espaço da casa onde amigos deixam recados que permanecem.
_Avoid_: parede, feed, timeline

**Recado**:
O que um amigo deixa no mural: meme, vídeo, mensagem ou parecido.
_Avoid_: post, scrap

**Denúncia**:
Registro enviado por um usuário reportando comportamento abusivo ou conteúdo inadequado (como um recado).
_Avoid_: report, flag

## Atividades

**Sessão de assistir**:
Um vídeo que a galera assiste junto, sincronizado.
_Avoid_: live, transmissão (reservado para compartilhar a tela)

**Transmissão**:
O compartilhamento da tela ou da câmera de alguém para a galera.
_Avoid_: stream, live

**Jogo**:
Uma atividade interativa simples que a galera joga dentro da casa.
_Avoid_: minigame, partida
