# Arsitektur & Keamanan — Personal MCP Hub

Dokumen ini menjelaskan desain internal **Personal MCP Hub** versi Rust (`rust/src/`) yang berjalan secara stateless di Render.com.

---

## 1. Alur Request & Transport MCP

```text
Client (Gemini / Claude / ChatGPT / Cursor)
   │
   ├── GET /                    ──▶ Halaman profil & dokumentasi publik (public_page.rs)
   ├── GET /health              ──▶ Healthcheck stateless JSON
   ├── GET /dashboard           ──▶ UI Login (Google / Email / Owner Passkey) & Vault
   ├── /.well-known/* & /oauth/*──▶ OAuth 2.1 Discovery, DCR (RFC 7591), PKCE S256
   ├── POST /webhook/telegram/* ──▶ Webhook bot Telegram (verifikasi secret path + header)
   │
   └── /mcp, /mcp/oauth, /sse, /messages
          │
          ▼ [mcp_guard_middleware — app.rs]
          ├─ 1. Ekstrak IP (cf-connecting-ip / x-forwarded-for / x-real-ip)
          ├─ 2. Cek IpRateLimiter (429 + Retry-After jika melebihi kuota)
          ├─ 3. Deteksi Client Label dari User-Agent (Gemini, Claude, ChatGPT, Cursor, dll.)
          ├─ 4. Cek Bearer Token (MCP_SECRET_TOKEN, Personal Access Token, atau OAuth Access Token)
          │     └─ /mcp/oauth atau ?oauth=1 wajib Bearer (401 + WWW-Authenticate)
          └─ 5. Catat metrik & durasi ke UsageTracker
```

### Transport yang Didukung
- **Streamable HTTP (`POST /mcp`, `GET /mcp`, `DELETE /mcp`, dan `/mcp/oauth`):**
  - `initialize` membuat `mcp-session-id` baru (UUID v4) dan mengembalikannya di header `mcp-session-id`.
  - Session kedaluwarsa atau tidak dikenal mengembalikan **HTTP `404`** agar klien MCP otomatis melakukan `initialize` ulang.
- **Legacy SSE (`GET /sse`, `POST /messages?sessionId=...`):**
  - Mengirim event `endpoint` saat koneksi dibuka dan meneruskan respons JSON-RPC melalui channel `mpsc` ke stream SSE.

---

## 2. Keamanan & Autentikasi

### Token Stateless HMAC-SHA256 (`oauth.rs`)
Seluruh token internal (Auth Code, OAuth Access Token, Refresh Token, Personal Access Token, dan Dashboard Session Cookie) ditandatangani dengan **HMAC-SHA256** menggunakan `MCP_SECRET_TOKEN` dalam format:

```text
base64url(json_payload).base64url(hmac_sha256)
```

- **Personal Access Token (PAT):** Berlaku 90 hari. Hash SHA-256 token disimpan di tabel `mcp_personal_tokens` sehingga mendukung pencabutan (*revocation*) instan lewat `/dashboard/tokens/:id/revoke` dan di-cache di memori.
- **Perbandingan Timing-Safe:** Semua verifikasi secret (`MCP_SECRET_TOKEN`, `TELEGRAM_WEBHOOK_SECRET`, signature HMAC) memakai `subtle::ConstantTimeEq`.

### AES-256-GCM Per-User Vault (`services/vault.rs`)
Kredensial sensitif pengguna (`telegram_bot_token`, `telegram_chat_id`, `n8n_webhook_base_url`, `n8n_webhook_secret`, `monitored_urls`) dienkripsi sebelum masuk ke Supabase (`mcp_user_configs`):

- **Key Derivation:** `SHA-256(CONFIG_ENCRYPTION_KEY)` (fallback ke `SHA-256("vault:" + MCP_SECRET_TOKEN)` jika `CONFIG_ENCRYPTION_KEY` kosong).
- **Format Payload:** `v1:<iv_base64url>:<auth_tag_base64url>:<ciphertext_base64url>` (12-byte random IV, 16-byte GCM tag) — **100% kompatibel** dengan format vault versi Node.js sebelumnya.
- **Masking UI:** Secret tidak pernah dikirim ulang dalam bentuk plaintext ke browser; dashboard hanya menampilkan 4 karakter terakhir (`••••••••1234`).

---

### Tingkat Akses & Isolasi Data (`principal.rs`)

| Tingkat | Cara masuk | Pemilik data (`owner_id`) |
| :--- | :--- | :--- |
| Guest | Tanpa token | Tidak ada |
| User | OAuth, personal token, atau login dashboard | `user:<email huruf kecil>` |
| Owner | `MCP_SECRET_TOKEN` (bearer atau passkey), atau direct Google OAuth dengan `email_verified` dan email di `OWNER_EMAILS` | `owner` |

- Status owner dibawa sebagai penanda bertanda tangan (`secret` atau `email`) di sesi dashboard, auth code, access token, refresh token, dan personal token. Penanda `email` diperiksa ulang terhadap `OWNER_EMAILS` pada setiap request. Token tanpa penanda diperlakukan sebagai User.
- `tools/list` dan `tools/call` memakai satu pemeriksaan izin. `get_telegram_inbox` khusus Owner.
- Server memakai service role yang melewati RLS, jadi filter `owner_id` di `services/db.rs` adalah batas utama.
- Sesi MCP tidak menyimpan hak akses: identitas selalu diambil dari token request. `POST /messages` harus memakai identitas yang sama dengan pembuka stream SSE.
- Kunci vault tetap email. Karena itu email di `OWNER_EMAILS` dan `admin@mcp.nour.web.id` ditolak pada login dan registrasi kata sandi.

---

## 3. Caching & Efisiensi Memori (Target 512 MB)

- **In-Memory `TtlCache` (`services/cache.rs`):**
  - Kapasitas dibatasi maksimal **128 entri** dengan pembersihan otomatis entri kedaluwarsa saat penuh.
  - Digunakan pada `query_curated_tech_feed` (TTL 5 menit), `fetch_clean_web` (TTL 10 menit), dan `fetch_rss_feed` (TTL 5 menit).
- **HTML Readability tanpa Browser/JSDOM:**
  - `fetch_clean_web` memakai `dom_smoothie` + `htmd` (native Rust) sehingga konsumsi RAM jauh lebih rendah dibanding `jsdom` di Node.js, dengan fallback ke Jina Reader (`https://r.jina.ai/...`) jika ekstraksi lokal gagal.
- **TLS Ringan:**
  - `reqwest` dan `tokio-rustls` memakai `rustls` + `webpki-roots` tanpa dependensi OpenSSL sistem.

---

## 4. Skema Database Supabase (`supabase/schema.sql`)

Semua tabel memakai prefix `mcp_` dan mengaktifkan **Row Level Security (RLS)** tanpa policy `anon` agar hanya bisa diakses oleh server menggunakan `SUPABASE_SERVICE_ROLE_KEY`:

| Tabel | Fungsi |
| :--- | :--- |
| `mcp_sent_news_history` | Riwayat URL berita terkirim per akun (`UNIQUE (owner_id, url_hash)`) |
| `mcp_telegram_inbox` | Pesan masuk dari Telegram webhook (`telegram_msg_id` unik, status `is_processed`) |
| `mcp_project_blueprints` | Arsip dokumen Markdown berversi per akun (`UNIQUE (owner_id, slug, version)`) |
| `mcp_personal_tokens` | Metadata & status revokasi Personal Access Token |
| `mcp_user_configs` | Payload konfigurasi integrasi per-user terenkripsi AES-256-GCM |
| `mcp_usage_logs` | Skema log penggunaan historis (opsional) |
