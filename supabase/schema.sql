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