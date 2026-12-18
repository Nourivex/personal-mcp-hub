# Panduan Setup & Deployment — Personal MCP Hub

Panduan ini mencakup setup database Supabase, konfigurasi environment variables, deploy ke **Render.com (Docker Free Tier)**, serta registrasi webhook Telegram.

---

## 1. Setup Supabase

1. Buka SQL Editor di project Supabase Anda.
2. Jalankan seluruh isi file [`supabase/schema.sql`](../supabase/schema.sql) untuk membuat 6 tabel (`mcp_sent_news_history`, `mcp_telegram_inbox`, `mcp_project_blueprints`, `mcp_personal_tokens`, `mcp_usage_logs`, `mcp_user_configs`) beserta index dan RLS.
3. Ambil kredensial berikut dari **Project Settings → API**:
   - `SUPABASE_URL`
   - `SUPABASE_ANON_KEY` (untuk login Google/Email di `/dashboard`)
   - `SUPABASE_SERVICE_ROLE_KEY` (dipakai server untuk akses database)
4. *(Opsional)* Untuk mengaktifkan tombol **Continue with Google** di `/dashboard`:
   - Aktifkan provider Google di **Supabase → Authentication → Providers**.
   - Tambahkan `https://<domain-render-anda>/dashboard/auth/callback` ke **Redirect URLs**.

---

## 2. Environment Variables

| Variabel | Wajib | Default | Keterangan |
| :--- | :---: | :--- | :--- |
| `PORT` | Tidak | `3000` | Port HTTP server |
| `NODE_ENV` | Tidak | `production` | Mode runtime (`development` / `production` / `test`) |
| `PUBLIC_BASE_URL` | Tidak | `http://localhost:3000` | URL publik HTTPS tanpa trailing slash |
| `MCP_SECRET_TOKEN` | **Ya** | - | Secret minimal 16 karakter (signing HMAC & owner passkey) |
| `CONFIG_ENCRYPTION_KEY` | Disarankan | `vault:<MCP_SECRET_TOKEN>` | Master key enkripsi AES-256-GCM vault user |
| `MCP_OAUTH_CLIENT_ID` | Tidak | `""` | Client ID OAuth statis opsional |
| `MCP_OAUTH_CLIENT_SECRET` | Tidak | `""` | Client Secret OAuth statis opsional |
| `GOOGLE_OAUTH_CLIENT_ID` | Tidak | `""` | Direct Google OAuth Client ID (agar layar Google tampilkan domain sendiri) |
| `GOOGLE_OAUTH_CLIENT_SECRET` | Tidak | `""` | Direct Google OAuth Client Secret |
| `GOOGLE_OAUTH_REDIRECT_URI` | Tidak | `<PUBLIC_BASE_URL>/dashboard/auth/google/callback` | Redirect URI Direct Google OAuth |
| `TELEGRAM_BOT_TOKEN` | **Ya** | - | Token Bot Telegram default dari `@BotFather` |
| `TELEGRAM_ALLOWED_CHAT_ID` | **Ya** | - | Chat ID Telegram yang diizinkan untuk webhook |
| `TELEGRAM_WEBHOOK_SECRET` | **Ya** | - | Secret minimal 8 karakter untuk validasi webhook |
| `SUPABASE_URL` | **Ya** | - | URL project Supabase |
| `SUPABASE_ANON_KEY` | Tidak | `""` | Supabase anon key (untuk auth `/dashboard`) |
| `SUPABASE_SERVICE_ROLE_KEY` | **Ya** | - | Supabase service role key |
| `MCP_RATE_LIMIT_MAX` | Tidak | `60` | Maksimum request per IP per window |
| `MCP_RATE_LIMIT_WINDOW_MS` | Tidak | `60000` | Durasi window rate limit (ms) |
| `N8N_BASE_URL` | Tidak | `http://n8n:5678` | Default URL n8n |
| `MONITORED_URLS` | Tidak | `""` | Daftar URL dipisahkan koma |

---

## 3. Deploy ke Render.com (Docker)

File [`render.yaml`](../render.yaml) sudah dikonfigurasi untuk membangun versi Rust:

```yaml
services:
  - type: web
    name: personal-mcp-hub
    runtime: docker
    dockerfilePath: ./rust/Dockerfile
    dockerContext: .
    plan: free
    region: singapore
    healthCheckPath: /health
```

### Jika Deploy via Render Blueprint
Cukup hubungkan repositori GitHub (`Nourivex/personal-mcp-hub`, branch `main`), lalu isi seluruh environment variables yang ditandai `sync: false`.

### Jika Service Dibuat Manual di Dashboard Render
Pastikan pengaturan berikut di **Settings → Build & Deploy**:
- **Branch:** `main`
- **Dockerfile Path:** `./rust/Dockerfile`
- **Docker Build Context Directory:** `.`
- **Health Check Path:** `/health`

### Uji Build Docker Secara Lokal
Jalankan dari root folder `personal-mcp-hub/`:

```bash
docker build -f rust/Dockerfile -t personal-mcp-hub-rs .
docker run --rm -p 3000:3000 --env-file .env personal-mcp-hub-rs
```

---

## 4. Registrasi Webhook Telegram

Agar tool `get_telegram_inbox` dapat menerima pesan yang Anda kirim ke bot Telegram, daftarkan webhook sekali saja:

```bash
curl -X POST "https://api.telegram.org/bot<TELEGRAM_BOT_TOKEN>/setWebhook" \
  -H "Content-Type: application/json" \
  -d '{
    "url": "https://<domain-render-anda>/webhook/telegram/<TELEGRAM_WEBHOOK_SECRET>",
    "secret_token": "<TELEGRAM_WEBHOOK_SECRET>"
  }'
```

---

## 5. Rollback ke Versi Node.js (Jika Diperlukan)

Versi Node.js/TypeScript tersimpan utuh di branch `node_backup`. Untuk kembali ke versi tersebut di Render, ubah branch deploy menjadi `node_backup` (atau arahkan kembali Dockerfile Path ke `./Dockerfile`).
