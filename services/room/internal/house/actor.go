package house

import (
	"errors"
	"strings"
	"sync"
	"time"
)

const (
	MaxGalera         = 7
	DefaultWidth      = 12
	DefaultHeight     = 12
	DefaultTickPeriod = 50 * time.Millisecond // 20 Hz
	stepEveryTicks    = 4                     // ~5 tiles/s
	maxChatLen        = 280
)

var (
	ErrHouseFull  = errors.New("casa lotada (limite de 7 pessoas)")
	ErrNotInHouse = errors.New("avatar não está na casa")
)

type Avatar struct {
	UserID      string `json:"user_id"`
	Handle      string `json:"handle"`
	DisplayName string `json:"display_name"`
	AvatarURL   string `json:"avatar_url"`
	X           int    `json:"x"`
	Y           int    `json:"y"`
}

type Event struct {
	Type        string    `json:"type"`
	HouseHandle string    `json:"house_handle,omitempty"`
	Width       int       `json:"width,omitempty"`
	Height      int       `json:"height,omitempty"`
	MaxGalera   int       `json:"max_galera,omitempty"`
	Avatars     []Avatar  `json:"avatars,omitempty"`
	Avatar      *Avatar   `json:"avatar,omitempty"`
	UserID      string    `json:"user_id,omitempty"`
	Handle      string    `json:"handle,omitempty"`
	X           int       `json:"x,omitempty"`
	Y           int       `json:"y,omitempty"`
	Text        string    `json:"text,omitempty"`
	SentAtMs    int64     `json:"sent_at_unix_ms,omitempty"`
	Code        string    `json:"code,omitempty"`
	Message     string    `json:"message,omitempty"`
}

type member struct {
	avatar Avatar
	path   []Point
	send   chan Event
}

type command interface{}

type cmdJoin struct {
	avatar Avatar
	send   chan Event
	reply  chan error
}

type cmdLeave struct {
	userID string
	done   chan struct{}
}

type cmdMove struct {
	userID string
	target Point
}

type cmdChat struct {
	userID string
	text   string
}

type House struct {
	handle     string
	width      int
	height     int
	tickPeriod time.Duration
	blocked    map[Point]bool
	members    map[string]*member
	cmds       chan command
	stopCh     chan struct{}
	onEmpty    func(handle string)
	tickCount  int
}

func NewHouse(handle string, tickPeriod time.Duration, onEmpty func(string)) *House {
	if tickPeriod <= 0 {
		tickPeriod = DefaultTickPeriod
	}
	h := &House{
		handle:     handle,
		width:      DefaultWidth,
		height:     DefaultHeight,
		tickPeriod: tickPeriod,
		blocked:    map[Point]bool{},
		members:    map[string]*member{},
		cmds:       make(chan command, 64),
		stopCh:     make(chan struct{}),
		onEmpty:    onEmpty,
	}
	go h.loop()
	return h
}

func (h *House) Join(avatar Avatar, send chan Event) error {
	reply := make(chan error, 1)
	select {
	case h.cmds <- cmdJoin{avatar: avatar, send: send, reply: reply}:
		return <-reply
	case <-h.stopCh:
		return errors.New("casa encerrada")
	}
}

func (h *House) Leave(userID string) {
	done := make(chan struct{})
	select {
	case h.cmds <- cmdLeave{userID: userID, done: done}:
		<-done
	case <-h.stopCh:
	}
}

func (h *House) Move(userID string, target Point) {
	select {
	case h.cmds <- cmdMove{userID: userID, target: target}:
	case <-h.stopCh:
	}
}

func (h *House) Chat(userID, text string) {
	select {
	case h.cmds <- cmdChat{userID: userID, text: text}:
	case <-h.stopCh:
	}
}

func (h *House) Stop() {
	select {
	case <-h.stopCh:
	default:
		close(h.stopCh)
	}
}

func (h *House) loop() {
	ticker := time.NewTicker(h.tickPeriod)
	defer ticker.Stop()

	for {
		select {
		case <-h.stopCh:
			return
		case raw := <-h.cmds:
			switch c := raw.(type) {
			case cmdJoin:
				h.handleJoin(c)
			case cmdLeave:
				h.handleLeave(c)
			case cmdMove:
				h.handleMove(c)
			case cmdChat:
				h.handleChat(c)
			}
		case <-ticker.C:
			h.tick()
		}
	}
}

func (h *House) handleJoin(c cmdJoin) {
	if _, exists := h.members[c.avatar.UserID]; !exists && len(h.members) >= MaxGalera {
		c.reply <- ErrHouseFull
		return
	}

	spawn := h.pickSpawn()
	c.avatar.X = spawn.X
	c.avatar.Y = spawn.Y

	m := &member{avatar: c.avatar, send: c.send}
	h.members[c.avatar.UserID] = m

	avatars := make([]Avatar, 0, len(h.members))
	for _, other := range h.members {
		avatars = append(avatars, other.avatar)
	}
	sendNonBlocking(c.send, Event{
		Type:        "snapshot",
		HouseHandle: h.handle,
		Width:       h.width,
		Height:      h.height,
		MaxGalera:   MaxGalera,
		Avatars:     avatars,
	})

	avCopy := c.avatar
	h.broadcastExcept(c.avatar.UserID, Event{
		Type:   "avatar_joined",
		Avatar: &avCopy,
	})
	c.reply <- nil
}

func (h *House) handleLeave(c cmdLeave) {
	if _, ok := h.members[c.userID]; ok {
		delete(h.members, c.userID)
		h.broadcast(Event{
			Type:   "avatar_left",
			UserID: c.userID,
		})
	}
	close(c.done)
	if len(h.members) == 0 && h.onEmpty != nil {
		go h.onEmpty(h.handle)
	}
}

func (h *House) handleMove(c cmdMove) {
	m, ok := h.members[c.userID]
	if !ok {
		return
	}
	start := Point{X: m.avatar.X, Y: m.avatar.Y}
	m.path = FindPath(h.width, h.height, h.blocked, start, c.target)
}

func (h *House) handleChat(c cmdChat) {
	m, ok := h.members[c.userID]
	if !ok {
		return
	}
	text := strings.TrimSpace(c.text)
	if text == "" {
		return
	}
	if len(text) > maxChatLen {
		text = text[:maxChatLen]
	}
	h.broadcast(Event{
		Type:     "chat",
		UserID:   m.avatar.UserID,
		Handle:   m.avatar.Handle,
		Text:     text,
		SentAtMs: time.Now().UnixMilli(),
	})
}

func (h *House) tick() {
	h.tickCount++
	if h.tickCount%stepEveryTicks != 0 {
		return
	}
	for _, m := range h.members {
		if len(m.path) == 0 {
			continue
		}
		next := m.path[0]
		m.path = m.path[1:]
		m.avatar.X = next.X
		m.avatar.Y = next.Y
		h.broadcast(Event{
			Type:   "avatar_moved",
			UserID: m.avatar.UserID,
			X:      next.X,
			Y:      next.Y,
		})
	}
}

func (h *House) pickSpawn() Point {
	occupied := map[Point]bool{}
	for _, m := range h.members {
		occupied[Point{X: m.avatar.X, Y: m.avatar.Y}] = true
	}
	cx, cy := h.width/2, h.height/2
	for r := 0; r < h.width; r++ {
		for dx := -r; dx <= r; dx++ {
			for dy := -r; dy <= r; dy++ {
				p := Point{X: cx + dx, Y: cy + dy}
				if p.X >= 0 && p.X < h.width && p.Y >= 0 && p.Y < h.height && !h.blocked[p] && !occupied[p] {
					return p
				}
			}
		}
	}
	return Point{X: 0, Y: 0}
}

func (h *House) broadcast(ev Event) {
	for _, m := range h.members {
		sendNonBlocking(m.send, ev)
	}
}

func (h *House) broadcastExcept(skipUserID string, ev Event) {
	for id, m := range h.members {
		if id == skipUserID {
			continue
		}
		sendNonBlocking(m.send, ev)
	}
}

func sendNonBlocking(ch chan Event, ev Event) {
	select {
	case ch <- ev:
	default:
	}
}

// Manager mantém os atores de casas ativas na memória deste pod.
type Manager struct {
	mu     sync.Mutex
	houses map[string]*House
}

func NewManager() *Manager {
	return &Manager{houses: map[string]*House{}}
}

func (m *Manager) GetOrCreate(handle string) *House {
	handle = strings.ToLower(strings.TrimSpace(handle))
	m.mu.Lock()
	defer m.mu.Unlock()
	if h, ok := m.houses[handle]; ok {
		return h
	}
	h := NewHouse(handle, DefaultTickPeriod, m.removeIfEmpty)
	m.houses[handle] = h
	return h
}

func (m *Manager) removeIfEmpty(handle string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if h, ok := m.houses[handle]; ok {
		h.Stop()
		delete(m.houses, handle)
	}
}
