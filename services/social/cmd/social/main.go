package main

import (
	"context"
	"log"
	"net/http"
	"os"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/JoaoMiranda11/frevo-chat/services/social/internal/httpapi"
	"github.com/JoaoMiranda11/frevo-chat/services/social/internal/store"
)

func main() {
	ctx := context.Background()
	dbURL := envOr("DATABASE_URL", "postgres://frevo:frevo@localhost:5432/frevo?sslmode=disable")
	addr := envOr("SOCIAL_ADDR", "127.0.0.1:8081") // em contêiner ou produção: SOCIAL_ADDR=:8081

	pool, err := pgxpool.New(ctx, dbURL)
	if err != nil {
		log.Fatalf("social: erro ao conectar ao postgres: %v", err)
	}
	defer pool.Close()

	st := store.New(pool)
	if err := st.Migrate(ctx); err != nil {
		log.Fatalf("social: erro ao rodar migrations: %v", err)
	}

	srv := httpapi.New(st, httpapi.Config{
		GoogleClientID:     os.Getenv("GOOGLE_CLIENT_ID"),
		GoogleClientSecret: os.Getenv("GOOGLE_CLIENT_SECRET"),
		GoogleRedirectURL:  envOr("GOOGLE_REDIRECT_URL", "http://localhost:8080/auth/google/callback"),
		JWTSecret:          []byte(envOr("JWT_SECRET", "troque-este-segredo-em-producao")),
		CookieSecure:       os.Getenv("COOKIE_SECURE") == "true",
		WebOrigin:          envOr("WEB_ORIGIN", "http://localhost:5173"),
	})

	httpServer := &http.Server{
		Addr:              addr,
		Handler:           srv.Routes(),
		ReadHeaderTimeout: 5 * time.Second,
	}

	log.Printf("social ouvindo em %s", addr)
	if err := httpServer.ListenAndServe(); err != nil {
		log.Fatal(err)
	}
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
