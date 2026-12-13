.PHONY: db-up db-down run-social run-room run-gateway run-web test build
.PHONY: continue

db-up:
	docker compose up -d postgres

db-down:
	docker compose down

run-social:
	cargo run -p frevo-social

run-room:
	cargo run -p frevo-room

run-gateway:
	cargo run -p frevo-gateway

run-web:
	npm --prefix apps/web run dev

test:
	cargo test --workspace

build:
	cargo build --workspace
	npm --prefix apps/web run build

# Reabre a sessão do gestor (Claude Code) de onde o trabalho parou. O id fica em .gestor-session, fora do git.
# Sem esse arquivo, abre uma sessão nova apontada para o plano. `make continue NOVA=1` força a sessão nova.
continue:
	@id=$$(cat .gestor-session 2>/dev/null); \
	if [ -n "$$id" ] && [ -z "$(NOVA)" ]; then \
		claude --resume "$$id"; \
	else \
		claude "Você é o gestor do frevo-chat. Leia docs/plano-mvp.md, comece pela seção 'Onde paramos' e continue de lá."; \
	fi
