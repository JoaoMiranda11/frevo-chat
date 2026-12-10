package main

import (
	"log"
	"net/http"
	"os"
	"time"

	"github.com/JoaoMiranda11/frevo-chat/services/room/internal/house"
	"github.com/JoaoMiranda11/frevo-chat/services/room/internal/ws"
)

func main() {
	addr := envOr("ROOM_ADDR", "127.0.0.1:8082") // em contêiner ou produção: ROOM_ADDR=:8082
	manager := house.NewManager()

	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"ok"}`))
	})
	mux.Handle("GET /ws/houses/{handle}", ws.NewHandler(manager))

	srv := &http.Server{
		Addr:              addr,
		Handler:           mux,
		ReadHeaderTimeout: 5 * time.Second,
	}

	log.Printf("room ouvindo em %s", addr)
	if err := srv.ListenAndServe(); err != nil {
		log.Fatal(err)
	}
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
