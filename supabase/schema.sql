-- Personal MCP Hub — Supabase (PostgreSQL) Schema
-- Prefix tabel: mcp_ (aman digabung dengan project Supabase existing)

CREATE TABLE IF NOT EXISTS mcp_sent_news_history (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    url_hash text UNIQUE NOT NULL,
    url text NOT NULL,
    title text NOT NULL,
    category text,
    sent_at timestamptz DEFAULT now()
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
    slug text NOT NULL,
    version int NOT NULL DEFAULT 1,
    title text NOT NULL,
    markdown_content text NOT NULL,
    created_at timestamptz DEFAULT now(),
    UNIQUE (slug, version)
);

CREATE INDEX IF NOT EXISTS idx_mcp_project_blueprints_slug
    ON mcp_project_blueprints (slug, version DESC);

-- Aktifkan RLS tanpa policy anon agar tertutup dari akses publik web portofolio
ALTER TABLE mcp_sent_news_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_telegram_inbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE mcp_project_blueprints ENABLE ROW LEVEL SECURITY;