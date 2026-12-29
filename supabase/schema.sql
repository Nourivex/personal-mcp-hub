-- Personal MCP Hub — Supabase (PostgreSQL) Schema
-- Prefix tabel: mcp_ (aman digabung dengan project Supabase existing)
-- File ini untuk instalasi baru. Database yang sudah ada memakai supabase/migrations/
-- (expand, deploy, lalu contract).

CREATE TABLE IF NOT EXISTS mcp_sent_news_history (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id text NOT NULL,
    url_hash text NOT NULL,
    url text NOT NULL,
    title text NOT NULL,
    category text,
    sent_at timestamptz DEFAULT now(),
    UNIQUE (owner_id, url_hash)
);

CREATE INDEX IF NOT EXISTS idx_mcp_sent_news_sent_at
    ON mcp_sent_news_history (sent_at DESC);

CREATE TABLE IF NOT EXISTS mcp_telegram_inbox (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    telegram_msg_id bigint UNIQUE NOT NULL,
    text text NOT NULL,
    is_processed boolean DEFAULT false,
    received_at timestamptz DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mcp_telegram_inbox_processed
    ON mcp_telegram_inbox (is_processed, received_at DESC);

CREATE TABLE IF NOT EXISTS mcp_project_blueprints (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id text NOT NULL,
    slug text NOT NULL,
    version int NOT NULL DEFAULT 1,
    title text NOT NULL,
    markdown_content text NOT NULL,
    created_at timestamptz DEFAULT now(),
    UNIQUE (owner_id, slug, version)
);

CREATE INDEX IF NOT EXISTS idx_mcp_project_blueprints_slug
    ON mcp_project_blueprints (slug, version DESC);

CREATE TABLE IF NOT EXISTS mcp_personal_tokens (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_email text NOT NULL,
    label text NOT NULL,
    token_hash text UNIQUE NOT NULL,
    token_prefix text NOT NULL,
    is_revoked boolean DEFAULT false,
    created_at timestamptz DEFAULT now(),
    last_used_at timestamptz
);

CREATE INDEX IF NOT EXISTS idx_mcp_personal_tokens_user
    ON mcp_personal_tokens (user_email, created_at DESC);

CREATE TABLE IF NOT EXISTS mcp_usage_logs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    method text NOT NULL,
    auth_mode text NOT NULL,
    ip_hash text NOT NULL,
    status_code int NOT NULL,
    created_at timestamptz DEFAULT now()
);

CREATE TABLE IF NOT EXISTS mcp_user_configs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id text UNIQUE NOT NULL,
    encrypted_payload text NOT NULL,
    updated_at timestamptz DEFAULT now()
);

-- Aktifkan RLS tanpa policy anon agar tertutup dari akses publik web portofolio
ALTER TABLE mcp_sent_news_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_telegram_inbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_project_blueprints ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_personal_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_usage_logs ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_user_configs ENABLE ROW LEVEL SECURITY;

-- Memori dan pengingat (sama dengan migrations/20261229_03_memories_reminders.sql)
BEGIN;

CREATE TABLE IF NOT EXISTS mcp_memories (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id text NOT NULL CHECK (char_length(owner_id) > 0),
    memory_key text CHECK (char_length(memory_key) BETWEEN 1 AND 100),
    title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    content text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 10000),
    tags text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 10),
    project text CHECK (char_length(project) BETWEEN 1 AND 100),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- NULL dianggap berbeda, jadi memori tanpa key tidak saling bentrok.
CREATE UNIQUE INDEX IF NOT EXISTS uq_mcp_memories_owner_key
    ON mcp_memories (owner_id, memory_key);
CREATE INDEX IF NOT EXISTS idx_mcp_memories_owner_updated
    ON mcp_memories (owner_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS mcp_reminders (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id text NOT NULL CHECK (char_length(owner_id) > 0),
    -- Login pembuat, untuk membaca vault yang sama persis dengan tool.
    login_id text NOT NULL,
    message text NOT NULL CHECK (char_length(message) BETWEEN 1 AND 1000),
    timezone text NOT NULL,
    -- Jam dinding lokal kejadian pertama; pengulangan dihitung dari sini.
    anchor_local text NOT NULL,
    repeat_every text CHECK (repeat_every IN ('daily', 'weekly')),
    due_at timestamptz NOT NULL,
    next_attempt_at timestamptz NOT NULL,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'sent', 'failed', 'cancelled')),
    attempts int NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    lease_until timestamptz,
    lease_token text,
    last_error text,
    last_sent_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mcp_reminders_due
    ON mcp_reminders (next_attempt_at) WHERE status = 'pending';
CREATE INDEX IF NOT EXISTS idx_mcp_reminders_owner
    ON mcp_reminders (owner_id, status, due_at);

ALTER TABLE mcp_memories ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_reminders ENABLE ROW LEVEL SECURITY;

-- Pencocokan substring biasa: teks pengguna tidak pernah menjadi pola atau sintaks filter.
CREATE OR REPLACE FUNCTION mcp_search_memories(
    p_owner text, p_query text, p_project text, p_limit int
) RETURNS SETOF mcp_memories
LANGUAGE sql STABLE SET search_path = public AS $$
    SELECT * FROM mcp_memories m
    WHERE m.owner_id = p_owner
      AND (p_project IS NULL OR lower(m.project) = lower(p_project))
      AND (p_query = ''
           OR strpos(lower(m.title), lower(p_query)) > 0
           OR strpos(lower(m.content), lower(p_query)) > 0
           OR strpos(lower(array_to_string(m.tags, ' ')), lower(p_query)) > 0)
    ORDER BY m.updated_at DESC, m.id DESC
    LIMIT least(greatest(p_limit, 1), 20)
$$;

-- Hanya versi terbaru tiap slug yang dicari.
CREATE OR REPLACE FUNCTION mcp_search_blueprints(
    p_owner text, p_query text, p_limit int
) RETURNS TABLE (slug text, version int, title text, snippet text, created_at timestamptz)
LANGUAGE sql STABLE SET search_path = public AS $$
    WITH latest AS (
        SELECT DISTINCT ON (b.slug) b.slug, b.version, b.title, b.markdown_content, b.created_at
        FROM mcp_project_blueprints b
        WHERE b.owner_id = p_owner
        ORDER BY b.slug, b.version DESC
    )
    SELECT l.slug, l.version, l.title,
           substr(l.markdown_content,
                  greatest(strpos(lower(l.markdown_content), lower(p_query)) - 80, 1),
                  240),
           l.created_at
    FROM latest l
    WHERE strpos(lower(l.title), lower(p_query)) > 0
       OR strpos(lower(l.markdown_content), lower(p_query)) > 0
    ORDER BY l.created_at DESC
    LIMIT least(greatest(p_limit, 1), 20)
$$;

-- Klaim satu pengingat jatuh tempo. SKIP LOCKED membuat dua proses tidak mengambil
-- baris yang sama; lease mengembalikannya bila proses mati di tengah jalan.
CREATE OR REPLACE FUNCTION mcp_claim_due_reminder(
    p_now timestamptz, p_lease_seconds int, p_token text
) RETURNS SETOF mcp_reminders
LANGUAGE sql VOLATILE SET search_path = public AS $$
    UPDATE mcp_reminders
    SET lease_until = p_now + make_interval(secs => p_lease_seconds),
        lease_token = p_token
    WHERE id = (
        SELECT r.id FROM mcp_reminders r
        WHERE r.status = 'pending'
          AND r.next_attempt_at <= p_now
          AND (r.lease_until IS NULL OR r.lease_until < p_now)
        ORDER BY r.next_attempt_at
        LIMIT 1
        FOR UPDATE SKIP LOCKED
    )
    RETURNING *
$$;

REVOKE ALL ON FUNCTION mcp_search_memories(text, text, text, int) FROM PUBLIC;
REVOKE ALL ON FUNCTION mcp_search_blueprints(text, text, int) FROM PUBLIC;
REVOKE ALL ON FUNCTION mcp_claim_due_reminder(timestamptz, int, text) FROM PUBLIC;

-- Role Supabase. Dicek dulu agar file ini juga jalan di PostgreSQL biasa.
DO $$
DECLARE
    fn text;
    r text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'mcp_search_memories(text, text, text, int)',
        'mcp_search_blueprints(text, text, int)',
        'mcp_claim_due_reminder(timestamptz, int, text)'
    ] LOOP
        FOREACH r IN ARRAY ARRAY['anon', 'authenticated'] LOOP
            IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) THEN
                EXECUTE format('REVOKE ALL ON FUNCTION %s FROM %I', fn, r);
            END IF;
        END LOOP;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'service_role') THEN
            EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', fn);
        END IF;
    END LOOP;
END $$;

COMMIT;

-- Minta PostgREST membaca ulang skema.
NOTIFY pgrst, 'reload schema';
