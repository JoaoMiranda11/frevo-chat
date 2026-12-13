.PHONY: up down db-up db-down run-social run-room run-gateway run-web test test-integration test-web dev-session build

up:
	docker compose up --build -d --wait --wait-timeout 120

down:
	docker compose down

db-up:
	docker compose up -d postgres

db-down:
	docker compose stop postgres

run-social run-room run-gateway: export APP_ENV = dev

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

test-integration:
	cargo test --workspace -- --ignored

test-web:
	npm --prefix apps/web run test

# Semeia dois usuários de dev no Postgres do compose e imprime cookies de sessão (só APP_ENV=dev).
dev-session: export APP_ENV = dev
dev-session: export DATABASE_URL = postgres://frevo:frevo@127.0.0.1:5432/frevo?sslmode=disable
dev-session: export JWT_SECRET := $(or $(JWT_SECRET),frevo-local-dev)
dev-session:
	@cargo run -q -p frevo-social --example seed_dev_session

build:
	cargo build --workspace
	npm --prefix apps/web run build
