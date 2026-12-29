<div align="center">

# Personal MCP Hub

**Stateless Rust Model Context Protocol (MCP) Gateway — Public Zero-Friction + Per-User Encrypted Vault**

[![Rust](https://img.shields.io/badge/Rust-Axum%20%2B%20Tokio-000000?logo=rust)](./rust)
[![Tools](https://img.shields.io/badge/MCP%20Tools-17%20Public%20%7C%209%20Private-0284C7)](./docs/TOOLS.md)
[![OAuth 2.1](https://img.shields.io/badge/OAuth%202.1-DCR%20%2B%20PKCE%20S256-10B981)](./docs/ARCHITECTURE.md)
[![Render](https://img.shields.io/badge/Deploy-Render%20512MB%20Docker-46E3B7?logo=render)](./render.yaml)

Dibuat oleh **Muhammad Affif | NOURIVEX** &bull; Website utama: **[nour.web.id](https://nour.web.id)** &bull; Live Gateway: **[mcp.nour.web.id](https://mcp.nour.web.id)**

</div>

---

## Ringkasan

**Personal MCP Hub** adalah server **Model Context Protocol (MCP)** stateless berbasis **Rust (`Axum` + `Tokio`)** yang dirancang agar berjalan ultra-hemat RAM (~15–30 MB idle) di **Render.com Free Tier (512 MB RAM)** dengan dukungan **Supabase (PostgreSQL)**, **OAuth 2.1 + PKCE S256**, **Direct Google OAuth**, **AES-256-GCM Per-User Vault**, dan **Telegram Bot**.

> **Manajemen Branch:**
> - **`main`** — Implementasi aktif berbasis **Rust** di [`rust/`](./rust) (58 MCP tools, UI modern, `TtlCache`).
> - **`node_backup`** — Arsip lengkap versi **Node.js / TypeScript** sebelumnya.

---

## Fitur Utama

- **17 Public Tools (Zero-Friction di `/mcp`):**
  - **Riset & Pengetahuan:** `query_curated_tech_feed`, `fetch_clean_web`, `fetch_rss_feed`, `fetch_github_repo_info` *(mendukung repo private via Vault)*, `check_package_registry`, `fetch_wikipedia_summary`, `fetch_youtube_info`, `check_package_vulnerabilities` (OSV.dev).
  - **Infrastruktur & Jaringan:** `check_services_health` (HTTP + SSL), `inspect_web_headers`, `dns_lookup` (Cloudflare DoH), `lookup_ip_info`, `expand_short_url`.
  - **Utilitas Harian:** `convert_currency`, `get_weather_forecast` (Open-Meteo), `get_world_time`, `generate_qr_code`.
- **9 Authenticated Personal Tools (`/mcp` dengan `Bearer` atau `/mcp/oauth`):**
  - Telegram (`send_telegram_digest`, `get_telegram_inbox`, `send_telegram_photo`, `send_telegram_document`), `check_news_history`, `trigger_n8n_webhook`, dan Cloud Blueprint Storage dua arah (`save_project_blueprint`, `list_project_blueprints`, `read_project_blueprint`).
- **OAuth 2.1 & Direct Google Login:**
  - Discovery **RFC 9728** & **RFC 8414**, **Dynamic Client Registration (RFC 7591)**, dan **PKCE S256**.
  - **Direct Google OAuth** (`/dashboard/auth/google`) agar layar Google menampilkan domain sendiri (`nour.web.id`), lengkap dengan halaman `/privacy` dan `/terms`.
- **Per-User Encrypted Vault (AES-256-GCM):**
  - Setiap pengguna di `/dashboard` menyimpan kredensial Telegram, n8n, **GitHub Personal Token** (untuk repo private), dan URL pantauan secara terenkripsi (`v1:<iv>:<tag>:<ciphertext>`).
- **UI Modern & Live Telemetry:**
  - Sticky glass topbar, 2-column Bento dashboard, filter & search 58 tools, in-memory `TtlCache`, dan live tool logs (`Client`, `Tool`, `Duration ms`).

---

## Struktur Repositori

```text
personal-mcp-hub/
├── rust/                      # Implementasi Rust aktif (Axum + Tokio)
│   ├── src/
│   │   ├── config/env.rs      # Validasi environment variables
│   │   ├── mcp/               # Streamable HTTP, Legacy SSE, & JSON-RPC router
│   │   ├── services/          # Supabase PostgREST, Vault AES-256-GCM, TtlCache, Rate Limit, Telegram
│   │   ├── tools/             # 58 MCP tools (news, infra, utility, telegram, storage, n8n, ai, personal)
│   │   ├── oauth.rs           # OAuth 2.1, DCR, PKCE S256, PAT
│   │   ├── dashboard.rs       # Bento Dashboard, Direct Google OAuth, Vault, Tokens, Live Logs
│   │   └── public_page.rs     # Halaman publik (/), /privacy, /terms
│   ├── tests/hub_test.rs      # 18 integration & unit tests
│   ├── Cargo.toml
│   └── Dockerfile             # Multi-stage build untuk Render.com
├── public/                    # Aset ikon (/icon.png, /icon.svg, /favicon.ico)
├── supabase/schema.sql        # Skema tabel PostgreSQL + RLS
├── docs/                      # Dokumentasi teknis lengkap
├── render.yaml                # Render Blueprint (./rust/Dockerfile)
└── CHANGELOG.md               # Riwayat versi
```

---

## Quick Start (Lokal)

```bash
cd rust
cp ../.env.example ../.env   # lalu lengkapi kredensial Supabase, Telegram, & Google OAuth
cargo test                   # jalankan 18 tests
cargo run                    # jalankan server di http://0.0.0.0:3000
```

---

## Menghubungkan ke Klien AI

- **Web AI (Gemini Connected Apps / Claude Web):**
  - Public (tanpa login): `https://mcp.nour.web.id/mcp`
  - OAuth (dengan akun & tool privat): `https://mcp.nour.web.id/mcp/oauth`
- **Gemini CLI (`~/.gemini/settings.json`):**
  ```json
  { "mcpServers": { "personal-mcp-hub": { "httpUrl": "https://mcp.nour.web.id/mcp" } } }
  ```
- **Claude Code:**
  ```bash
  claude mcp add --transport http personal-mcp-hub https://mcp.nour.web.id/mcp
  ```
- **Cursor (`.cursor/mcp.json`):**
  ```json
  { "mcpServers": { "personal-mcp-hub": { "url": "https://mcp.nour.web.id/mcp" } } }
  ```

---

## Dokumentasi Lanjutan

- [Arsitektur & Keamanan](./docs/ARCHITECTURE.md)
- [Referensi Lengkap 58 MCP Tools](./docs/TOOLS.md)
- [Panduan Setup Supabase & Deploy Render](./docs/DEPLOYMENT.md)
- [Changelog](./CHANGELOG.md)

---

<div align="center">
Dibuat oleh <strong>Muhammad Affif | NOURIVEX</strong> &bull; <a href="https://nour.web.id">nour.web.id</a>
</div>
