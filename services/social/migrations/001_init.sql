CREATE SCHEMA IF NOT EXISTS social;

CREATE TABLE IF NOT EXISTS social.users (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    google_sub TEXT UNIQUE NOT NULL,
    email TEXT NOT NULL,
    handle TEXT UNIQUE,
    display_name TEXT NOT NULL,
    avatar_url TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS social.friendships (
    user_a UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    user_b UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('pending', 'accepted')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_a, user_b)
);

CREATE TABLE IF NOT EXISTS social.house_invites (
    house_owner_id UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    invited_user_id UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (house_owner_id, invited_user_id)
);
