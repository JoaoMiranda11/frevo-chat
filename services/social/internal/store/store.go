package store

import (
	"context"
	_ "embed"
	"errors"
	"strings"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"github.com/jackc/pgx/v5/pgxpool"
)

//go:embed migrations/001_init.sql
var initMigrationSQL string

var (
	ErrHandleTaken = errors.New("apelido já está em uso")
	ErrNotFound    = errors.New("usuário não encontrado")
)

type User struct {
	ID          string `json:"id"`
	GoogleSub   string `json:"-"`
	Email       string `json:"email"`
	Handle      string `json:"handle"`
	DisplayName string `json:"display_name"`
	AvatarURL   string `json:"avatar_url"`
}

type Store struct {
	pool *pgxpool.Pool
}

func New(pool *pgxpool.Pool) *Store {
	return &Store{pool: pool}
}

func (s *Store) Migrate(ctx context.Context) error {
	_, err := s.pool.Exec(ctx, initMigrationSQL)
	return err
}

func (s *Store) UpsertGoogleUser(ctx context.Context, sub, email, displayName, avatarURL string) (User, error) {
	var u User
	var handle *string
	err := s.pool.QueryRow(ctx, `
		INSERT INTO social.users (google_sub, email, display_name, avatar_url)
		VALUES ($1, $2, $3, $4)
		ON CONFLICT (google_sub) DO UPDATE
		  SET email = EXCLUDED.email,
		      avatar_url = CASE WHEN social.users.avatar_url = '' THEN EXCLUDED.avatar_url ELSE social.users.avatar_url END
		RETURNING id::text, google_sub, email, handle, display_name, avatar_url
	`, sub, email, displayName, avatarURL).Scan(
		&u.ID, &u.GoogleSub, &u.Email, &handle, &u.DisplayName, &u.AvatarURL,
	)
	if handle != nil {
		u.Handle = *handle
	}
	return u, err
}

func (s *Store) GetUserByID(ctx context.Context, id string) (User, error) {
	var u User
	var handle *string
	err := s.pool.QueryRow(ctx, `
		SELECT id::text, google_sub, email, handle, display_name, avatar_url
		FROM social.users
		WHERE id = $1::uuid
	`, id).Scan(&u.ID, &u.GoogleSub, &u.Email, &handle, &u.DisplayName, &u.AvatarURL)
	if errors.Is(err, pgx.ErrNoRows) {
		return User{}, ErrNotFound
	}
	if handle != nil {
		u.Handle = *handle
	}
	return u, err
}

func (s *Store) SetHandle(ctx context.Context, userID, handle, displayName string) (User, error) {
	handle = strings.ToLower(strings.TrimSpace(handle))
	var u User
	var h *string
	err := s.pool.QueryRow(ctx, `
		UPDATE social.users
		SET handle = $2,
		    display_name = CASE WHEN $3 <> '' THEN $3 ELSE display_name END
		WHERE id = $1::uuid
		RETURNING id::text, google_sub, email, handle, display_name, avatar_url
	`, userID, handle, strings.TrimSpace(displayName)).Scan(
		&u.ID, &u.GoogleSub, &u.Email, &h, &u.DisplayName, &u.AvatarURL,
	)
	if err != nil {
		var pgErr *pgconn.PgError
		if errors.As(err, &pgErr) && pgErr.Code == "23505" {
			return User{}, ErrHandleTaken
		}
		if errors.Is(err, pgx.ErrNoRows) {
			return User{}, ErrNotFound
		}
		return User{}, err
	}
	if h != nil {
		u.Handle = *h
	}
	return u, nil
}

type HouseAccess struct {
	Allowed bool   `json:"allowed"`
	IsOwner bool   `json:"is_owner"`
	Reason  string `json:"reason,omitempty"`
}

func (s *Store) CheckHouseAccess(ctx context.Context, userID, houseHandle string) (HouseAccess, error) {
	var ownerID string
	err := s.pool.QueryRow(ctx, `
		SELECT id::text FROM social.users WHERE handle = $1
	`, strings.ToLower(strings.TrimSpace(houseHandle))).Scan(&ownerID)
	if errors.Is(err, pgx.ErrNoRows) {
		return HouseAccess{Allowed: false, Reason: "casa não encontrada"}, nil
	}
	if err != nil {
		return HouseAccess{}, err
	}

	if ownerID == userID {
		return HouseAccess{Allowed: true, IsOwner: true}, nil
	}

	var isFriend bool
	err = s.pool.QueryRow(ctx, `
		SELECT EXISTS (
			SELECT 1 FROM social.friendships
			WHERE status = 'accepted'
			  AND ((user_a = $1::uuid AND user_b = $2::uuid) OR (user_a = $2::uuid AND user_b = $1::uuid))
		)
	`, ownerID, userID).Scan(&isFriend)
	if err != nil {
		return HouseAccess{}, err
	}
	if isFriend {
		return HouseAccess{Allowed: true, IsOwner: false}, nil
	}

	var isInvited bool
	err = s.pool.QueryRow(ctx, `
		SELECT EXISTS (
			SELECT 1 FROM social.house_invites
			WHERE house_owner_id = $1::uuid
			  AND invited_user_id = $2::uuid
			  AND expires_at > now()
		)
	`, ownerID, userID).Scan(&isInvited)
	if err != nil {
		return HouseAccess{}, err
	}
	if isInvited {
		return HouseAccess{Allowed: true, IsOwner: false}, nil
	}

	return HouseAccess{Allowed: false, Reason: "apenas amigos ou convidados podem entrar nesta casa"}, nil
}
