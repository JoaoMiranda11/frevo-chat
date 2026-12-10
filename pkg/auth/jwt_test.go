package auth

import (
	"testing"
	"time"
)

func TestIssueAndVerifyToken(t *testing.T) {
	secret := []byte("test-secret")
	raw, err := IssueToken(secret, Claims{
		UserID:      "u-123",
		Handle:      "joao",
		DisplayName: "João",
	}, time.Hour)
	if err != nil {
		t.Fatalf("IssueToken error: %v", err)
	}

	got, err := VerifyToken(secret, raw)
	if err != nil {
		t.Fatalf("VerifyToken error: %v", err)
	}
	if got.UserID != "u-123" || got.Handle != "joao" {
		t.Fatalf("unexpected claims: %+v", got)
	}

	if _, err := VerifyToken([]byte("wrong-secret"), raw); err == nil {
		t.Fatalf("expected error with wrong secret")
	}
}
