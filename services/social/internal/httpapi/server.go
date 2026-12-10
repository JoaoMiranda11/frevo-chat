package httpapi

import (
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"net/http"
	"regexp"
	"time"

	"golang.org/x/oauth2"
	"golang.org/x/oauth2/google"

	"github.com/JoaoMiranda11/frevo-chat/pkg/auth"
	"github.com/JoaoMiranda11/frevo-chat/services/social/internal/store"
)

const (
	oauthStateCookie = "frevo_oauth_state"
	sessionTTL       = 7 * 24 * time.Hour
)

var handleRegexp = regexp.MustCompile(`^[a-z0-9_]{3,20}$`)

type Config struct {
	GoogleClientID     string
	GoogleClientSecret string
	GoogleRedirectURL  string
	JWTSecret          []byte
	CookieSecure       bool
	WebOrigin          string
}

type Server struct {
	store  *store.Store
	cfg    Config
	oauth2 *oauth2.Config
}

func New(st *store.Store, cfg Config) *Server {
	return &Server{
		store: st,
		cfg:   cfg,
		oauth2: &oauth2.Config{
			ClientID:     cfg.GoogleClientID,
			ClientSecret: cfg.GoogleClientSecret,
			RedirectURL:  cfg.GoogleRedirectURL,
			Scopes:       []string{"openid", "email", "profile"},
			Endpoint:     google.Endpoint,
		},
	}
}

func (s *Server) Routes() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, http.StatusOK, map[string]string{"status": "ok"})
	})
	mux.HandleFunc("GET /auth/google/login", s.handleGoogleLogin)
	mux.HandleFunc("GET /auth/google/callback", s.handleGoogleCallback)
	mux.HandleFunc("POST /auth/logout", s.handleLogout)
	mux.HandleFunc("GET /api/me", s.handleMe)
	mux.HandleFunc("POST /api/onboarding", s.handleOnboarding)
	mux.HandleFunc("GET /internal/house-access", s.handleHouseAccess)
	return mux
}

func (s *Server) handleGoogleLogin(w http.ResponseWriter, r *http.Request) {
	if s.cfg.GoogleClientID == "" || s.cfg.GoogleClientSecret == "" {
		http.Error(w, "GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET não configurados", http.StatusServiceUnavailable)
		return
	}
	state, err := randomState()
	if err != nil {
		http.Error(w, "erro interno", http.StatusInternalServerError)
		return
	}
	http.SetCookie(w, &http.Cookie{
		Name:     oauthStateCookie,
		Value:    state,
		Path:     "/",
		HttpOnly: true,
		Secure:   s.cfg.CookieSecure,
		SameSite: http.SameSiteLaxMode,
		MaxAge:   300,
	})
	http.Redirect(w, r, s.oauth2.AuthCodeURL(state, oauth2.AccessTypeOnline), http.StatusFound)
}

func (s *Server) handleGoogleCallback(w http.ResponseWriter, r *http.Request) {
	stateCookie, err := r.Cookie(oauthStateCookie)
	if err != nil || stateCookie.Value == "" || stateCookie.Value != r.URL.Query().Get("state") {
		http.Error(w, "estado OAuth inválido", http.StatusBadRequest)
		return
	}
	http.SetCookie(w, &http.Cookie{
		Name:     oauthStateCookie,
		Value:    "",
		Path:     "/",
		HttpOnly: true,
		Secure:   s.cfg.CookieSecure,
		MaxAge:   -1,
	})

	code := r.URL.Query().Get("code")
	if code == "" {
		http.Error(w, "código OAuth ausente", http.StatusBadRequest)
		return
	}

	tok, err := s.oauth2.Exchange(r.Context(), code)
	if err != nil {
		http.Error(w, "falha ao trocar código no Google", http.StatusBadGateway)
		return
	}

	client := s.oauth2.Client(r.Context(), tok)
	resp, err := client.Get("https://www.googleapis.com/oauth2/v2/userinfo")
	if err != nil {
		http.Error(w, "falha ao consultar perfil Google", http.StatusBadGateway)
		return
	}
	defer resp.Body.Close()

	var info struct {
		ID      string `json:"id"`
		Email   string `json:"email"`
		Name    string `json:"name"`
		Picture string `json:"picture"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&info); err != nil || info.ID == "" {
		http.Error(w, "perfil Google inválido", http.StatusBadGateway)
		return
	}

	user, err := s.store.UpsertGoogleUser(r.Context(), info.ID, info.Email, info.Name, info.Picture)
	if err != nil {
		http.Error(w, "erro ao salvar usuário", http.StatusInternalServerError)
		return
	}

	jwtToken, err := auth.IssueToken(s.cfg.JWTSecret, auth.Claims{
		UserID:      user.ID,
		Handle:      user.Handle,
		DisplayName: user.DisplayName,
		AvatarURL:   user.AvatarURL,
	}, sessionTTL)
	if err != nil {
		http.Error(w, "erro ao emitir token", http.StatusInternalServerError)
		return
	}

	auth.SetSessionCookie(w, jwtToken, sessionTTL, s.cfg.CookieSecure)
	http.Redirect(w, r, s.cfg.WebOrigin, http.StatusFound)
}

func (s *Server) handleLogout(w http.ResponseWriter, r *http.Request) {
	auth.ClearSessionCookie(w, s.cfg.CookieSecure)
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleMe(w http.ResponseWriter, r *http.Request) {
	claims, ok := s.authenticate(r)
	if !ok {
		writeJSON(w, http.StatusUnauthorized, map[string]string{"error": "não autenticado"})
		return
	}
	user, err := s.store.GetUserByID(r.Context(), claims.UserID)
	if err != nil {
		writeJSON(w, http.StatusUnauthorized, map[string]string{"error": "usuário não encontrado"})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"user":             user,
		"needs_onboarding": user.Handle == "",
	})
}

func (s *Server) handleOnboarding(w http.ResponseWriter, r *http.Request) {
	claims, ok := s.authenticate(r)
	if !ok {
		writeJSON(w, http.StatusUnauthorized, map[string]string{"error": "não autenticado"})
		return
	}
	var body struct {
		Handle      string `json:"handle"`
		DisplayName string `json:"display_name"`
	}
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		writeJSON(w, http.StatusBadRequest, map[string]string{"error": "json inválido"})
		return
	}
	if !handleRegexp.MatchString(body.Handle) {
		writeJSON(w, http.StatusBadRequest, map[string]string{
			"error": "apelido deve ter 3 a 20 caracteres (letras minúsculas, números ou _)",
		})
		return
	}
	user, err := s.store.SetHandle(r.Context(), claims.UserID, body.Handle, body.DisplayName)
	if errors.Is(err, store.ErrHandleTaken) {
		writeJSON(w, http.StatusConflict, map[string]string{"error": err.Error()})
		return
	}
	if err != nil {
		writeJSON(w, http.StatusInternalServerError, map[string]string{"error": "erro ao salvar apelido"})
		return
	}

	jwtToken, err := auth.IssueToken(s.cfg.JWTSecret, auth.Claims{
		UserID:      user.ID,
		Handle:      user.Handle,
		DisplayName: user.DisplayName,
		AvatarURL:   user.AvatarURL,
	}, sessionTTL)
	if err == nil {
		auth.SetSessionCookie(w, jwtToken, sessionTTL, s.cfg.CookieSecure)
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"user":             user,
		"needs_onboarding": false,
	})
}

func (s *Server) handleHouseAccess(w http.ResponseWriter, r *http.Request) {
	userID := r.URL.Query().Get("user_id")
	houseHandle := r.URL.Query().Get("house_handle")
	if userID == "" || houseHandle == "" {
		writeJSON(w, http.StatusBadRequest, map[string]string{"error": "parâmetros obrigatórios"})
		return
	}
	access, err := s.store.CheckHouseAccess(r.Context(), userID, houseHandle)
	if err != nil {
		writeJSON(w, http.StatusInternalServerError, map[string]string{"error": "erro ao checar acesso"})
		return
	}
	writeJSON(w, http.StatusOK, access)
}

func (s *Server) authenticate(r *http.Request) (*auth.Claims, bool) {
	c, err := r.Cookie(auth.CookieName)
	if err != nil || c.Value == "" {
		return nil, false
	}
	claims, err := auth.VerifyToken(s.cfg.JWTSecret, c.Value)
	if err != nil {
		return nil, false
	}
	return claims, true
}

func randomState() (string, error) {
	b := make([]byte, 24)
	if _, err := rand.Read(b); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(b), nil
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}
