package ws

import (
	"context"
	"encoding/json"
	"log"
	"net/http"
	"time"

	"github.com/coder/websocket"

	"github.com/JoaoMiranda11/frevo-chat/services/room/internal/house"
)

type Handler struct {
	manager *house.Manager
}

func NewHandler(manager *house.Manager) *Handler {
	return &Handler{manager: manager}
}

type clientMsg struct {
	Type string `json:"type"`
	X    int    `json:"x"`
	Y    int    `json:"y"`
	Text string `json:"text"`
}

func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	houseHandle := r.PathValue("handle")
	userID := r.Header.Get("X-Frevo-User-ID")
	handle := r.Header.Get("X-Frevo-Handle")
	displayName := r.Header.Get("X-Frevo-Display-Name")
	avatarURL := r.Header.Get("X-Frevo-Avatar-URL")

	if houseHandle == "" || userID == "" || handle == "" {
		http.Error(w, "cabeçalhos de autenticação ausentes", http.StatusUnauthorized)
		return
	}

	conn, err := websocket.Accept(w, r, &websocket.AcceptOptions{
		InsecureSkipVerify: true, // gateway já valida origem
	})
	if err != nil {
		log.Printf("room: erro no accept ws: %v", err)
		return
	}
	defer conn.CloseNow()

	actor := h.manager.GetOrCreate(houseHandle)
	sendCh := make(chan house.Event, 32)
	err = actor.Join(house.Avatar{
		UserID:      userID,
		Handle:      handle,
		DisplayName: displayName,
		AvatarURL:   avatarURL,
	}, sendCh)
	if err != nil {
		_ = writeEvent(r.Context(), conn, house.Event{
			Type:    "error",
			Code:    "house_full",
			Message: err.Error(),
		})
		_ = conn.Close(websocket.StatusPolicyViolation, err.Error())
		return
	}
	defer actor.Leave(userID)

	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()

	// Writer goroutine
	go func() {
		defer cancel()
		for {
			select {
			case <-ctx.Done():
				return
			case ev := <-sendCh:
				if err := writeEvent(ctx, conn, ev); err != nil {
					return
				}
			}
		}
	}()

	// Reader loop
	for {
		_, data, err := conn.Read(ctx)
		if err != nil {
			return
		}
		var msg clientMsg
		if err := json.Unmarshal(data, &msg); err != nil {
			continue
		}
		switch msg.Type {
		case "move":
			actor.Move(userID, house.Point{X: msg.X, Y: msg.Y})
		case "chat":
			actor.Chat(userID, msg.Text)
		}
	}
}

func writeEvent(ctx context.Context, conn *websocket.Conn, ev house.Event) error {
	wctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	data, err := json.Marshal(ev)
	if err != nil {
		return err
	}
	return conn.Write(wctx, websocket.MessageText, data)
}
