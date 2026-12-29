-- Isolasi data per akun, tahap 1 dari 2 (expand).
--
-- Urutan wajib:
--   1. Backup mcp_project_blueprints dan mcp_sent_news_history.
--   2. Jalankan file INI (kode lama tetap bisa berjalan).
--   3. Deploy kode yang menulis dan memfilter owner_id.
--   4. Segera jalankan 20261229_02_owner_id_contract.sql.
--      Sebelum itu, unique lama masih berlaku: akun lain yang memakai slug/versi
--      atau URL berita yang sudah ada akan mendapat error saat menyimpan.
-- Jangan deploy kode baru sebelum file ini: query owner_id akan gagal.

BEGIN;

ALTER TABLE mcp_project_blueprints ADD COLUMN IF NOT EXISTS owner_id text;
ALTER TABLE mcp_sent_news_history ADD COLUMN IF NOT EXISTS owner_id text;

-- Data lama menjadi milik owner hub.
UPDATE mcp_project_blueprints SET owner_id = 'owner' WHERE owner_id IS NULL;
UPDATE mcp_sent_news_history SET owner_id = 'owner' WHERE owner_id IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_mcp_project_blueprints_owner_slug_version
    ON mcp_project_blueprints (owner_id, slug, version);
-- Dipakai oleh PostgREST on_conflict=owner_id,url_hash.
CREATE UNIQUE INDEX IF NOT EXISTS uq_mcp_sent_news_owner_url_hash
    ON mcp_sent_news_history (owner_id, url_hash);

COMMIT;
