-- Isolasi data per akun, tahap 2 dari 2 (contract).
--
-- Jalankan HANYA setelah 20261229_01_owner_id_expand.sql DAN setelah kode baru
-- ter-deploy. Sesudah file ini, kode lama gagal menyimpan. Rollback kode harus
-- disertai rollback constraint, dan tool privat harus dimatikan karena kode lama
-- membuka kembali akses lintas akun.

BEGIN;

-- Baris yang ditulis kode lama di sela rilis.
UPDATE mcp_project_blueprints SET owner_id = 'owner' WHERE owner_id IS NULL;
UPDATE mcp_sent_news_history SET owner_id = 'owner' WHERE owner_id IS NULL;

ALTER TABLE mcp_project_blueprints ALTER COLUMN owner_id SET NOT NULL;
ALTER TABLE mcp_sent_news_history ALTER COLUMN owner_id SET NOT NULL;

ALTER TABLE mcp_project_blueprints
    DROP CONSTRAINT IF EXISTS mcp_project_blueprints_slug_version_key;
ALTER TABLE mcp_sent_news_history
    DROP CONSTRAINT IF EXISTS mcp_sent_news_history_url_hash_key;

COMMIT;
