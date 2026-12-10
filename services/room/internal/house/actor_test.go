package house

import (
	"errors"
	"fmt"
	"testing"
	"time"
)

func TestFindPathAvoidsObstacles(t *testing.T) {
	blocked := map[Point]bool{
		{X: 1, Y: 0}: true,
		{X: 1, Y: 1}: true,
	}
	path := FindPath(5, 5, blocked, Point{0, 0}, Point{2, 0})
	if len(path) == 0 {
		t.Fatalf("esperava caminho válido")
	}
	for _, p := range path {
		if blocked[p] {
			t.Fatalf("caminho passou por obstáculo %v", p)
		}
	}
	if last := path[len(path)-1]; last != (Point{2, 0}) {
		t.Fatalf("destino esperado (2,0), obtido %v", last)
	}
}

func TestHouseMaxGaleraLimit(t *testing.T) {
	h := NewHouse("joao", 10*time.Millisecond, nil)
	defer h.Stop()

	for i := 0; i < MaxGalera; i++ {
		ch := make(chan Event, 8)
		err := h.Join(Avatar{UserID: fmt.Sprintf("u-%d", i), Handle: fmt.Sprintf("user%d", i)}, ch)
		if err != nil {
			t.Fatalf("join %d falhou: %v", i, err)
		}
	}

	extra := make(chan Event, 8)
	err := h.Join(Avatar{UserID: "u-extra", Handle: "extra"}, extra)
	if !errors.Is(err, ErrHouseFull) {
		t.Fatalf("esperava ErrHouseFull, obtido %v", err)
	}
}

func TestHouseMoveAndEphemeralChat(t *testing.T) {
	h := NewHouse("joao", 5*time.Millisecond, nil)
	defer h.Stop()

	ch := make(chan Event, 32)
	if err := h.Join(Avatar{UserID: "u-1", Handle: "joao"}, ch); err != nil {
		t.Fatalf("join falhou: %v", err)
	}

	snap := <-ch
	if snap.Type != "snapshot" || len(snap.Avatars) != 1 {
		t.Fatalf("snapshot inesperado: %+v", snap)
	}

	target := Point{X: snap.Avatars[0].X + 1, Y: snap.Avatars[0].Y}
	h.Move("u-1", target)

	moved := false
	deadline := time.After(500 * time.Millisecond)
	for !moved {
		select {
		case ev := <-ch:
			if ev.Type == "avatar_moved" && ev.X == target.X && ev.Y == target.Y {
				moved = true
			}
		case <-deadline:
			t.Fatalf("timeout esperando avatar_moved para %v", target)
		}
	}

	h.Chat("u-1", "fala galera!")
	select {
	case ev := <-ch:
		if ev.Type != "chat" || ev.Text != "fala galera!" {
			t.Fatalf("evento de chat inesperado: %+v", ev)
		}
	case <-time.After(500 * time.Millisecond):
		t.Fatalf("timeout esperando evento de chat")
	}
}
