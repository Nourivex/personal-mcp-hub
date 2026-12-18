# Personal MCP Hub

Server **Model Context Protocol (MCP)** stateless berbasis **Rust (`Axum` + `Tokio`)** yang dirancang untuk berjalan ringan di **Render.com Free Tier (512 MB RAM)** dengan dukungan **Supabase (PostgreSQL)**, **OAuth 2.1 + PKCE S256**, **AES-256-GCM Per-User Vault**, dan **Telegram Bot**.

> **Catatan Branch:**
> - **`main`** — Implementasi aktif berbasis **Rust** di folder [`rust/`](./rust) (~15–30 MB RAM idle, dengan ruang lega untuk ekspansi fitur di 512 MB).
> - **`node_backup`** — Arsip lengkap versi **Node.js / TypeScript** sebelumnya.

---

## Fitur Utama

- **Hybrid Access Mode:**
  - **Public Zero-Friction (`/mcp`):** Langsung bisa dipakai tanpa login untuk 5 tool publik (riset berita teknologi, ekstrak artikel web, RSS/Atom reader, cek kesehatan HTTP/SSL, dan inspeksi security headers).
  - **Authenticated Personal Tools (`/mcp` dengan `Bearer` atau `/mcp/oauth`):** Membuka 9 tool privat tambahan (Telegram digest/inbox/photo/document, riwayat berita, webhook n8n, serta cloud blueprint storage dua arah).
- **OAuth 2.1 & Web AI Connector Ready:**
  - Discovery metadata **RFC 9728** (`/.well-known/oauth-protected-resource`) & **RFC 8414** (`/.well-known/oauth-authorization-server`).
  - **Dynamic Client Registration (RFC 7591)** di `/oauth/register` dan **PKCE S256** di `/oauth/authorize` & `/oauth/token`.
- **Per-User Encrypted Vault (AES-256-GCM):**
  - Setiap pengguna di `/dashboard` dapat menyimpan kredensial Telegram Bot, n8n Webhook, dan URL pemantauan secara terenkripsi (`v1:<iv>:<tag>:<ciphertext>`).
- **Performa & Observability Ringan:**
  - **In-Memory `TtlCache`** (maks. 128 entri) untuk `query_curated_tech_feed`, `fetch_clean_web`, dan `fetch_rss_feed`.
  - **Live Tool Logs** di `/dashboard` lengkap dengan deteksi client (`Gemini`, `Claude`, `ChatGPT`, `Cursor`, `Antigravity`), nama tool, dan durasi eksekusi (`ms`).
  - **Per-IP Rate Limiting** dengan header standar `X-RateLimit-*` dan `Retry-After`.

---

## Struktur Repositori

```text
personal-mcp-hub/
├── rust/                      # Implementasi Rust aktif (Axum + Tokio)
│   ├── src/
│   │   ├── config/env.rs      # Validasi environment variables
│   │   ├── mcp/               # Streamable HTTP, Legacy SSE, & JSON-RPC router
│   │   ├── services/          # Supabase PostgREST, AES-256-GCM Vault, Cache, Rate Limit, Telegram
│   │   ├── tools/             # 14 MCP tools (news, infra, telegram, storage)
│   │   ├── oauth.rs           # OAuth 2.1, DCR, PKCE S256, PAT
│   │   ├── dashboard.rs       # UI & API Dashboard (Login, Vault, Tokens, Live Logs)
│   │   └── public_page.rs     # Halaman dokumentasi publik (/)
│   ├── tests/hub_test.rs      # 15 integration & unit tests
│   ├── Cargo.toml
│   └── Dockerfile             # Multi-stage build untuk Render.com
├── public/                    # Aset ikon (/icon.png, /icon.svg, /favicon.ico)
├── supabase/schema.sql        # Skema tabel PostgreSQL + RLS
├── docs/                      # Dokumentasi teknis lanjutan
├── render.yaml                # Konfigurasi Render Blueprint (./rust/Dockerfile)
└── CHANGELOG.md               # Riwayat perubahan
```

---

## Quick Start (Lokal)

### Prasyarat
- **Rust** toolchain (`cargo` & `rustc`, disarankan `1.85+` / edisi 2024)
- Project **Supabase** yang sudah menjalankan [`supabase/schema.sql`](./supabase/schema.sql)

### Menjalankan Server & Test

```bash
cd rust

# Salin dan lengkapi environment variables
cp ../.env.example ../.env  # atau buat .env di folder rust/

# Jalankan seluruh test (15 tests)
cargo test

# Jalankan server development
cargo run
```

Server akan berjalan di `http://0.0.0.0:3000` (atau sesuai `PORT` di `.env`).

---

## Menghubungkan ke Klien AI

### 1. Web AI (Gemini Connected Apps / Claude Web)
- **Public (tanpa login):** Gunakan URL `https://<domain-anda>/mcp`
- **OAuth (dengan akun & tool privat):** Gunakan URL `https://<domain-anda>/mcp/oauth`

### 2. CLI & IDE

- **Gemini CLI (`~/.gemini/settings.json`):**
  ```json
  {
    "mcpServers": {
      "personal-mcp-hub": {
        "httpUrl": "https://<domain-anda>/mcp"
      }
    }
  }
  ```
- **Claude Code:**
  ```bash
  claude mcp add --transport http personal-mcp-hub https://<domain-anda>/mcp
  ```
- **Cursor (`.cursor/mcp.json`):**
  ```json
  {
    "mcpServers": {
      "personal-mcp-hub": {
        "url": "https://<domain-anda>/mcp"
      }
    }
  }
  ```

---

## Dokumentasi Lanjutan

- [Arsitektur & Keamanan](./docs/ARCHITECTURE.md)
- [Referensi Lengkap 14 MCP Tools](./docs/TOOLS.md)
- [Panduan Setup Supabase & Deploy Render](./docs/DEPLOYMENT.md)
- [Changelog](./CHANGELOG.md)
