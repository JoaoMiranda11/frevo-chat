.PHONY: db-up db-down run-social run-room run-gateway run-web test build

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
