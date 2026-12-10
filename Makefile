.PHONY: db-up db-down run-social run-room run-gateway run-web test build

db-up:
	docker compose up -d postgres

db-down:
	docker compose down

run-social:
	go run ./services/social/cmd/social

run-room:
	go run ./services/room/cmd/room

run-gateway:
	go run ./services/gateway/cmd/gateway

run-web:
	npm --prefix apps/web run dev

test:
	go test ./...

build:
	go build ./services/social/cmd/social
	go build ./services/room/cmd/room
	go build ./services/gateway/cmd/gateway
	npm --prefix apps/web run build
