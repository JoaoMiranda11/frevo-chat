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

DO $$
BEGIN
    IF to_regclass('social.friendships_pair_unique') IS NOT NULL AND EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'social.friendships'::regclass
          AND conname = 'friendships_distinct_users'
    ) THEN
        RETURN;
    END IF;

    -- Impede novas linhas inválidas entre a limpeza e a criação das restrições.
    -- Se a tabela estiver ocupada, o boot falha rápido em vez de travar as leituras na fila do lock.
    SET LOCAL lock_timeout = '5s';
    LOCK TABLE social.friendships IN ACCESS EXCLUSIVE MODE;

    IF to_regclass('social.friendships_pair_unique') IS NULL THEN
        DELETE FROM social.friendships AS discarded
        USING social.friendships AS kept
        WHERE discarded.user_a = kept.user_b
          AND discarded.user_b = kept.user_a
          AND (kept.status <> 'accepted', kept.created_at, kept.user_a)
            < (discarded.status <> 'accepted', discarded.created_at, discarded.user_a);

        CREATE UNIQUE INDEX IF NOT EXISTS friendships_pair_unique ON social.friendships
            (LEAST(user_a, user_b), GREATEST(user_a, user_b));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'social.friendships'::regclass
          AND conname = 'friendships_distinct_users'
    ) THEN
        DELETE FROM social.friendships WHERE user_a = user_b;
        ALTER TABLE social.friendships ADD CONSTRAINT friendships_distinct_users
            CHECK (user_a <> user_b);
    END IF;
END;
$$;

CREATE TABLE IF NOT EXISTS social.house_invites (
    house_owner_id UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    invited_user_id UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (house_owner_id, invited_user_id)
);
