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
          ├─ 2. Rate limit: tamu per IP, User dan Owner per akun (429 + Retry-After)
          ├─ 3. Deteksi Client Label dari User-Agent (Gemini, Claude, ChatGPT, Cursor, dll.)
          ├─ 4. Cek Bearer Token (MCP_SECRET_TOKEN, Personal Access Token, atau OAuth Access Token)
          │     └─ /mcp/oauth atau ?oauth=1 wajib Bearer (401 + WWW-Authenticate)
          └─ 5. Catat metrik & durasi ke UsageTracker
```

### Transport yang Didukung
- **Streamable HTTP (`POST /mcp`, `GET /mcp`, `DELETE /mcp`, dan `/mcp/oauth`):**
  - `initialize` membuat `mcp-session-id` baru (UUID v4) dan mengembalikannya di header `mcp-session-id`.
  - Session kedaluwarsa atau tidak dikenal dipulihkan otomatis pada `POST` dan `GET`. `DELETE` untuk session tidak dikenal mengembalikan `404`.
  - Batas memori: 500 session (kedaluwarsa setelah 1 jam menganggur, tamu tidak bisa menggusur session akun login), ID session maksimal 128 karakter.
  - Stream terbuka (`GET /mcp` dan `GET /sse`): total 100, tamu maksimal 50, per akun 10. Kelebihannya dijawab `503`.
- **Legacy SSE (`GET /sse`, `POST /messages?sessionId=...`):**
  - Mengirim event `endpoint` saat koneksi dibuka dan meneruskan respons JSON-RPC melalui channel `mpsc` (antrean 32 pesan) ke stream SSE. Antrean penuh dijawab `503` sebelum tool dijalankan.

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
- `tools/list` dan `tools/call` memakai satu aturan per tool di `mcp/server.rs` (tingkat minimum dan integrasi yang wajib). `get_telegram_inbox` khusus Owner. Tool Telegram dan n8n baru terdaftar setelah vault akun terisi.
- Sesi dashboard melewati pemeriksaan Owner yang sama dengan token bearer.
- Server memakai service role yang melewati RLS, jadi filter `owner_id` di `services/db.rs` adalah batas utama.
- Sesi MCP tidak menyimpan hak akses: identitas selalu diambil dari token request. `POST /messages` harus memakai identitas yang sama dengan pembuka stream SSE.
- Kunci vault User tetap email (atau `client_id`). Semua login Owner memakai satu vault bersama `owner:shared`, yang tidak bisa dicapai principal lain.
- Selama vault bersama belum ada, Owner membaca baris lama milik email login-nya. Simpan pertama menulis gabungannya ke vault bersama tanpa mengubah baris lama. Hapus konfigurasi meninggalkan vault bersama kosong (dan menghapus baris lama email yang sedang login) agar secret lama tidak hidup lagi.
- Gagal baca atau gagal dekripsi menghentikan operasi, tidak dianggap vault kosong.
- Email Owner atau `admin@mcp.nour.web.id` tanpa bukti Owner tidak mendapat vault apa pun, dan ditolak pada login serta registrasi kata sandi.
- Token tidak valid dibatasi per IP sebelum diverifikasi.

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
| `mcp_memories` | Memori per akun (`UNIQUE (owner_id, memory_key)`) |
| `mcp_reminders` | Pengingat per akun beserta status, percobaan, dan lease |
| `mcp_usage_logs` | Skema log penggunaan historis (opsional) |

---

## 5. Pengingat dan Integrasi Developer

- Scheduler (`tools/personal/scheduler.rs`) berjalan di proses hub, memeriksa tiap menit. Tanpa cron.
- Klaim lewat `mcp_claim_due_reminder` (`FOR UPDATE SKIP LOCKED` dan lease 5 menit), satu baris per klaim, sehingga dua instance saat deploy tidak mengirim ganda dan proses yang mati tidak menghilangkan pengingat.
- Pengiriman minimal sekali. Telegram tidak punya kunci idempotensi: bila balasan hilang atau pencatatan gagal setelah terkirim, pesan bisa terkirim dua kali. Satu percobaan hanya satu `sendMessage`.
- Gagal sementara diulang setelah 1, 5, 15, 60, 240, 720, dan 1440 menit, lalu `failed` (pengulangan lompat ke jadwal berikutnya). HTTP 400, 401, 403, 404 langsung `failed`.
- Vault dibaca dengan resolusi yang sama seperti tool, dari `login_id` pembuat yang disimpan server. Bot hub tidak pernah dipakai sebagai cadangan.
- Klaim adalah satu-satunya query tanpa filter `owner_id`. Pencarian memori dan blueprint memakai fungsi SQL yang hanya bisa dijalankan service role.
- GitHub, Vercel, dan Trello memakai host tetap dan kredensial dari vault akun. Kartu dashboard menyediakan simpan, tes, dan putuskan.

