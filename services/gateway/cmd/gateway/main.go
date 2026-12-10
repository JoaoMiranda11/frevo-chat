package main

import (
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"net/http/httputil"
	"net/url"
	"os"
	"time"

	"github.com/JoaoMiranda11/frevo-chat/pkg/auth"
)

func main() {
	addr := envOr("GATEWAY_ADDR", "127.0.0.1:8080") // em contêiner ou produção: GATEWAY_ADDR=:8080
	socialURL := mustParseURL(envOr("SOCIAL_URL", "http://localhost:8081"))
	roomURL := mustParseURL(envOr("ROOM_URL", "http://localhost:8082"))
	jwtSecret := []byte(envOr("JWT_SECRET", "troque-este-segredo-em-producao"))

	socialProxy := httputil.NewSingleHostReverseProxy(socialURL)
	roomProxy := httputil.NewSingleHostReverseProxy(roomURL)
	httpClient := &http.Client{Timeout: 5 * time.Second}

	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"ok"}`))
	})

	// Autenticação e perfil -> social
	mux.Handle("/auth/", socialProxy)
	mux.Handle("/api/", socialProxy)

	// WebSocket da casa -> valida JWT, checa permissão no social e encaminha para room
	mux.HandleFunc("GET /ws/houses/{handle}", func(w http.ResponseWriter, r *http.Request) {
		c, err := r.Cookie(auth.CookieName)
		if err != nil || c.Value == "" {
			http.Error(w, "não autenticado", http.StatusUnauthorized)
			return
		}
		claims, err := auth.VerifyToken(jwtSecret, c.Value)
		if err != nil {
			http.Error(w, "sessão inválida", http.StatusUnauthorized)
			return
		}
		if claims.Handle == "" {
			http.Error(w, "finalize o primeiro acesso antes de entrar numa casa", http.StatusForbidden)
			return
		}

		houseHandle := r.PathValue("handle")
		allowed, isOwner, reason, err := checkHouseAccess(httpClient, socialURL.String(), claims.UserID, houseHandle)
		if err != nil {
			log.Printf("gateway: erro ao checar acesso no social: %v", err)
			http.Error(w, "erro ao validar acesso à casa", http.StatusBadGateway)
			return
		}
		if !allowed {
			http.Error(w, reason, http.StatusForbidden)
			return
		}

		// Garante que o cliente não falsifique cabeçalhos internos
		r.Header.Del("X-Frevo-User-ID")
		r.Header.Del("X-Frevo-Handle")
		r.Header.Del("X-Frevo-Display-Name")
		r.Header.Del("X-Frevo-Avatar-URL")
		r.Header.Del("X-Frevo-Is-Owner")

		r.Header.Set("X-Frevo-User-ID", claims.UserID)
		r.Header.Set("X-Frevo-Handle", claims.Handle)
		r.Header.Set("X-Frevo-Display-Name", claims.DisplayName)
		r.Header.Set("X-Frevo-Avatar-URL", claims.AvatarURL)
		if isOwner {
			r.Header.Set("X-Frevo-Is-Owner", "true")
		}

		roomProxy.ServeHTTP(w, r)
	})

	srv := &http.Server{
		Addr:              addr,
		Handler:           mux,
		ReadHeaderTimeout: 5 * time.Second,
	}

	log.Printf("gateway ouvindo em %s (social=%s, room=%s)", addr, socialURL, roomURL)
	if err := srv.ListenAndServe(); err != nil {
		log.Fatal(err)
	}
}

func checkHouseAccess(client *http.Client, socialBase, userID, houseHandle string) (bool, bool, string, error) {
	u := fmt.Sprintf("%s/internal/house-access?user_id=%s&house_handle=%s",
		socialBase, url.QueryEscape(userID), url.QueryEscape(houseHandle))
	resp, err := client.Get(u)
	if err != nil {
		return false, false, "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return false, false, "acesso negado", nil
	}
	var out struct {
		Allowed bool   `json:"allowed"`
		IsOwner bool   `json:"is_owner"`
		Reason  string `json:"reason"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		return false, false, "", err
	}
	return out.Allowed, out.IsOwner, out.Reason, nil
}

func mustParseURL(raw string) *url.URL {
	u, err := url.Parse(raw)
	if err != nil {
		log.Fatalf("URL inválida %q: %v", raw, err)
	}
	return u
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
