---
status: accepted
---

# Login com senha e cadastro por convite

Altera a [0011](0011-autenticacao-google-oauth-e-jwt.md), que previa entrada só pelo Google e sem senha própria. A
decisão de produto está na [especificação do MVP](../spec-mvp.md).

## Decisão

- **Dois modos de login.** Google OAuth e e-mail com senha, os dois no `social`, emitindo a mesma sessão em cookie.
  Uma conta pode ter os dois; o e-mail é o que liga um modo ao outro.
- **Senha.** Guardada só como hash Argon2id, nunca em log. Tentativas de login têm limite por conta e por IP, e a
  resposta de erro não revela se o e-mail existe.
- **Cadastro fechado.** Uma conta nova só é criada consumindo um convite de cadastro: código aleatório de uso único,
  com prazo, guardado como hash. Vale para os dois modos; o callback do Google deixa de criar perfil sozinho.
- **Administrador.** Só o administrador emite convite de cadastro e link de redefinição de senha. Quem é
  administrador vem da configuração do serviço, validada no boot ([0014](0014-configuracao-e-segredos-dos-servicos.md)).
- **Sem e-mail transacional no MVP.** Não há confirmação de e-mail nem recuperação por e-mail. A redefinição é um
  link de uso único entregue pelo administrador.

## Consequências

- O `social` passa a guardar credenciais; vazamento do banco expõe hashes, não senhas.
- Sem confirmação de e-mail, o convite é a única barreira de entrada. Abrir o cadastro exige rever esta ADR.
- O link de convite para a casa e o convite de cadastro compartilham o formato do link, mas só o emitido pelo
  administrador cria conta.
