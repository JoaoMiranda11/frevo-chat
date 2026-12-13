.PHONY: up down db-up db-down run-social run-room run-gateway run-web test test-integration build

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

build:
	cargo build --workspace
	npm --prefix apps/web run build
