# Changelog — Personal MCP Hub

## [Belum dirilis] Isolasi Data per Akun

### Keamanan
- Blueprint dan riwayat berita kini dimiliki per akun. Jalankan `supabase/migrations/` secara berurutan: expand, deploy, lalu contract.
- Akses Owner hanya lewat `MCP_SECRET_TOKEN` atau direct Google OAuth terverifikasi dengan email di `OWNER_EMAILS` (env baru, opsional). `get_telegram_inbox` khusus Owner.
- Login dan registrasi kata sandi ditolak untuk email owner. Login Google tanpa email terverifikasi ditolak.
- Sesi MCP dan SSE tidak bisa dipakai dengan identitas token lain.
- Vault yang gagal didekripsi tidak lagi ditimpa saat menyimpan konfigurasi.
- Semua tool yang menerima URL menolak alamat internal, termasuk pada redirect, dan hanya terhubung ke IP yang sudah diperiksa.
- Webhook n8n harus berada di origin base URL yang tersimpan. Alamat internal dan redirect tidak didukung.
- `check_services_health` menerima maksimal 20 target per panggilan. Error Telegram tidak lagi memuat token bot.
- Notifikasi blueprint pengguna memakai bot Telegram miliknya. Kegagalan notifikasi tidak menggagalkan penyimpanan.

### Dashboard Baru
- Dashboard dibagi menjadi Ringkasan, Integrasi, dan Aktivitas. Tiap layanan punya kotak yang seragam dan formulir sendiri, dengan konfirmasi sebelum memutuskan atau menghapus.
- Font Plus Jakarta Sans (lisensi OFL) disajikan dari server sendiri.
- Menyimpan satu formulir tidak lagi mengosongkan daftar URL pantauan, dan penyimpanan yang ditolak kini tampil sebagai error.

### Tampilan Seragam dan Hubungkan Sekali Klik
- Beranda, login, izin akses, dan halaman kebijakan memakai gaya yang sama dengan dashboard.
- Penyedia AI bisa dihubungkan lewat OpenRouter tanpa menyalin key (OAuth PKCE).
- GitHub dan Trello bisa dihubungkan sekali klik bila env opsional `GITHUB_OAUTH_CLIENT_ID`, `GITHUB_OAUTH_CLIENT_SECRET`, dan `TRELLO_API_KEY` diisi. Tanpa itu, isi token seperti biasa.

### Mesin Pencari
- `robots.txt`, `sitemap.xml`, canonical, data terstruktur, dan gambar pratinjau `og.png`.
- Beranda berbahasa Indonesia punya alamat sendiri di `/id`. Dashboard dan login tidak diindeks.

### Riset dan Zotero
- Tool publik baru: `search_papers`, `verify_doi`, `audit_seo_page`.
- Tool Zotero (library pribadi): cari, koleksi, detail item, daftar pustaka, tambah via DOI, dan catatan. Key disimpan terenkripsi per akun; tool tulis hanya untuk key berizin tulis.
- Env opsional baru: `OPENALEX_API_KEY`, `CROSSREF_MAILTO`. `dom_query` menjadi dependensi langsung (sudah ada lewat `dom_smoothie`).

### Akses Bertingkat
- Semua email di `OWNER_EMAILS` dan passkey memakai satu vault Owner bersama. Baris lama per email tetap dibaca sebagai cadangan sampai Owner menyimpan.
- Rate limit User dan Owner dihitung per akun. Token tidak valid dibatasi per IP.
- Session MCP dan stream SSE dibatasi jumlahnya.
- Tool Telegram dan n8n hanya terdaftar setelah integrasinya diisi. Pesan penolakan menjelaskan apakah perlu login atau khusus Owner.
- Halaman publik membandingkan akses Tamu dan Login. Dashboard menampilkan tingkat akses.

### n8n API dan Penyedia AI
- 7 tool n8n memakai instance dan API key milik akun. Buat dan ubah selalu menjadi draft. Workflow aktif hanya diubah jika instance terbukti mendukung `publishIfActive`.
- 3 tool AI (`ask_ai_model`, `summarize_url`, `analyze_image_url`) lewat Gemini, OpenAI, atau REST API kompatibel OpenAI dengan key milik pengguna.
- Key terikat ke origin instance n8n atau ke penyedia dan base URL. Dashboard menambah kartu simpan, tes koneksi, dan putuskan.

### Memori, Pengingat, dan Integrasi Developer
- Tool memori, `search_blueprints`, pengingat Telegram, GitHub, status deploy Vercel, dan Trello (13 tool).
- Kartu dashboard GitHub, Vercel, dan Trello dengan tes koneksi dan putuskan.
- Jalankan `supabase/migrations/20261229_03_memories_reminders.sql` sebelum deploy (aman dengan kode lama dan aman diulang).

### Perlu Tindakan
- Email Owner yang masuk tanpa bukti Owner (misalnya login Google lewat Supabase) tidak lagi mendapat vault. Gunakan direct Google OAuth atau passkey.
- Token lama berlaku sebagai User. Owner harus login ulang atau membuat token baru untuk mendapat akses Owner.

---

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
