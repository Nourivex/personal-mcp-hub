# Changelog — Personal MCP Hub

## [1.2.0] — 2026-12-18 (Direct Google OAuth, Bento UI, & 17 Public Tools)

### Ditambahkan
- **Direct Google OAuth (`/dashboard/auth/google` & `/dashboard/auth/google/callback`):** Layar Google kini menampilkan domain sendiri (`nour.web.id`) tanpa `*.supabase.co`, dengan fallback otomatis ke Supabase OAuth jika env `GOOGLE_OAUTH_*` kosong, serta halaman `/privacy` dan `/terms`.
- **UI Modern & Bento Dashboard:** Sticky glass topbar, ambient gradient, endpoint switcher Public/OAuth, filter & search tools, 2-column Bento dashboard dengan 4 KPI cards dan telemetri live.
- **GitHub Private Repo Support:** `fetch_github_repo_info` kini mendukung repo private dengan menyimpan GitHub Personal Token terenkripsi di vault `/dashboard`.
- **12 Public Tools Baru Total di Rust:** `fetch_rss_feed`, `inspect_web_headers`, `fetch_github_repo_info`, `check_package_registry`, `fetch_wikipedia_summary`, `dns_lookup`, `convert_currency`, `get_weather_forecast`, `fetch_youtube_info`, `get_world_time`, `generate_qr_code`, `lookup_ip_info`, `expand_short_url`, dan `check_package_vulnerabilities` (total **17 tool publik + 9 tool privat = 26 tools**).
- **18 Integration & Unit Tests** lulus seluruhnya (`cargo test`).

---

## [1.1.0] — 2026-12-18 (Rust Migration & Feature Expansion)

### Ditambahkan
- **Migrasi ke Rust (`Axum` + `Tokio`)** di folder [`rust/`](./rust) untuk menekan pemakaian RAM dasar (~15–30 MB) agar leluasa di Render Free Tier (512 MB).
- **Cloud Storage Dua Arah:** Tool baru `list_project_blueprints` dan `read_project_blueprint` untuk membaca kembali blueprint/catatan dari Supabase.
- **In-Memory `TtlCache`:** Cache berbobot ringan (maks. 128 entri) untuk `query_curated_tech_feed` (5 menit), `fetch_clean_web` (10 menit), dan `fetch_rss_feed` (5 menit).
- **Live Tool Logs & Client Detection:** `/dashboard` kini mencatat label client (`Gemini`, `Claude`, `ChatGPT`, `Cursor`, `Antigravity`, `CLI/HTTP`), nama tool (`tools/call`), dan durasi eksekusi (`ms`).
- **Tool Publik Baru:**
  - `fetch_rss_feed` — Pembaca RSS 2.0 & Atom feed.
  - `inspect_web_headers` — Inspeksi status HTTP, redirect final URL, latensi, dan security headers.
- **Docker & Test:** [`rust/Dockerfile`](./rust/Dockerfile) multi-stage build, update [`render.yaml`](./render.yaml), dan 15 integration/unit tests di [`rust/tests/hub_test.rs`](./rust/tests/hub_test.rs).

### Diarsipkan
- Versi Node.js / TypeScript sebelumnya disimpan permanen pada branch **`node_backup`**.

---

## [1.0.0] — 2026-12-06 (Node.js / Hono Baseline)

- Gateway MCP publik zero-friction (`/mcp`), `/mcp/oauth`, dan Legacy SSE (`/sse`).
- OAuth 2.1 Discovery (RFC 9728 / RFC 8414), Dynamic Client Registration (RFC 7591), dan PKCE S256.
- Per-user AES-256-GCM encrypted vault & Personal Access Token management di `/dashboard`.
- UI dual-theme (Light/Dark) dengan toggle bahasa EN/ID dan halaman dokumentasi publik (`/`).
- 10 MCP tools awal (`query_curated_tech_feed`, `fetch_clean_web`, `check_services_health`, `check_news_history`, `trigger_n8n_webhook`, `send_telegram_digest`, `get_telegram_inbox`, `send_telegram_photo`, `send_telegram_document`, `save_project_blueprint`).
