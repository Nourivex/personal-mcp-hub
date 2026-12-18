# Referensi Lengkap MCP Tools (26 Tools)

Personal MCP Hub menyediakan **17 tool publik** (dapat diakses tanpa autentikasi melalui `/mcp`) dan **9 tool privat** (aktif saat menyertakan `Authorization: Bearer <token>` atau melalui `/mcp/oauth`).

---

## A. Public Tools (Zero-Friction)

### 1. `query_curated_tech_feed`
Mengambil berita dan rilis terbaru dari Hacker News (Algolia), GitHub Trending (7 hari terakhir), dan ArXiv (`cs.AI`/`cs.CL`). Hasil di-cache selama **5 menit**.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `topic` | `enum` (`ai-llm`, `comfyui-genai`, `golang-laravel`, `cybersec`, `linux-infra`, `all`) | Tidak | `"all"` | Topik riset teknologi |
| `limit` | `integer` (`1..25`) | Tidak | `10` | Jumlah maksimum item feed |

### 2. `fetch_clean_web`
Mengekstrak konten utama artikel atau dokumentasi web menjadi Markdown bersih menggunakan `dom_smoothie` (Readability) + `htmd`, dengan fallback otomatis ke **Jina Reader** (`r.jina.ai`). Hasil di-cache selama **10 menit**.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` (URI) | **Ya** | - | URL halaman web target |
| `max_chars` | `integer` (`>= 1`) | Tidak | `15000` | Batas maksimum karakter Markdown |

### 3. `fetch_rss_feed`
Mengambil dan mem-parsing daftar artikel terbaru dari URL **RSS 2.0** atau **Atom** feed. Hasil di-cache selama **5 menit**.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` (URI) | **Ya** | - | URL RSS atau Atom feed |
| `limit` | `integer` (`1..30`) | Tidak | `10` | Jumlah maksimum item feed |

### 4. `check_services_health`
Memeriksa status HTTP, waktu respons (`latency_ms`), dan validitas/sisa hari sertifikat SSL (via `tokio-rustls` + `x509-parser`). Jika `targets` kosong dan user terautentikasi, daftar URL diambil dari `MONITORED_URLS` di vault `/dashboard`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `targets` | `string[]` (URI) | Tidak | `[]` | Daftar URL target |

### 5. `inspect_web_headers`
Memeriksa status HTTP, `final_url` setelah redirect, latensi (`ms`), seluruh response headers, dan ringkasan ketersediaan security headers (`HSTS`, `CSP`, `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`, `Permissions-Policy`).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` (URI) | **Ya** | - | URL target yang diperiksa |

### 6. `fetch_github_repo_info`
Mengambil metadata repo GitHub, release terbaru, dan ringkasan `README.md`. Untuk repo publik dapat diakses gratis (di-cache 10 menit); untuk **repo private**, user cukup login via `/mcp/oauth` (atau Bearer PAT) dan menyimpan **GitHub Personal Token** di `/dashboard` (respon repo private tidak pernah di-cache bersama).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `repo` | `string` (`owner/repo` atau URL) | **Ya** | - | Slug atau URL repositori GitHub |
| `include_readme` | `boolean` | Tidak | `true` | Sertakan isi `README.md` (maks. 6000 karakter) |

### 7. `check_package_registry`
Mengecek versi terbaru dan metadata paket di registry **npm**, **crates.io** (Rust), atau **PyPI** (Python) dengan cache 10 menit.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `ecosystem` | `enum` (`npm`, `crates`, `pypi`) | **Ya** | - | Registry target |
| `package` | `string` | **Ya** | - | Nama paket |

### 8. `fetch_wikipedia_summary`
Mengambil ringkasan artikel Wikipedia dalam bahasa Inggris (`en`) atau Indonesia (`id`) dengan cache 10 menit.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `title` | `string` | **Ya** | - | Judul artikel Wikipedia |
| `lang` | `enum` (`en`, `id`) | Tidak | `"en"` | Bahasa Wikipedia |

### 9. `dns_lookup`
Mengecek DNS record (`A`, `AAAA`, `CNAME`, `MX`, `TXT`, `NS`) suatu domain melalui Cloudflare DNS-over-HTTPS.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `domain` | `string` | **Ya** | - | Nama domain target |
| `record_type` | `enum` (`A`, `AAAA`, `CNAME`, `MX`, `TXT`, `NS`) | Tidak | `"A"` | Tipe DNS record |

### 10. `convert_currency`
Konversi mata uang *real-time* (USD, IDR, EUR, JPY, dll.) melalui API kurs publik dengan cache 15 menit.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `amount` | `number` | Tidak | `1.0` | Nominal yang dikonversi |
| `from` | `string` (3 huruf ISO) | Tidak | `"USD"` | Kode mata uang asal |
| `to` | `string` (3 huruf ISO) | Tidak | `"IDR"` | Kode mata uang tujuan |

### 11. `get_weather_forecast`
Mengambil kondisi cuaca terkini dan prakiraan 3 hari untuk kota mana saja via Open-Meteo (cache 15 menit).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `city` | `string` | **Ya** | - | Nama kota |

### 12. `fetch_youtube_info`
Mengambil metadata video YouTube (`title`, `author_name`, `thumbnail_url`, `video_id`) dari URL atau Video ID.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` | **Ya** | - | URL YouTube atau Video ID |

### 13. `get_world_time`
Mengambil waktu saat ini, format tanggal, dan Unix timestamp pada zona waktu IANA tertentu.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `timezone` | `string` (IANA) | Tidak | `"Asia/Jakarta"` | Nama zona waktu IANA |

### 14. `generate_qr_code`
Membuat URL gambar QR Code dan embed Markdown untuk teks atau URL apa saja.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `data` | `string` | **Ya** | - | Teks atau URL untuk QR |
| `size` | `integer` (`64..1000`) | Tidak | `256` | Ukuran piksel |

### 15. `lookup_ip_info`
Mengecek geolokasi, negara, kota, ISP, ASN, dan zona waktu dari alamat IP publik via `ipwho.is`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `ip` | `string` | **Ya** | - | Alamat IPv4 atau IPv6 |

### 16. `expand_short_url`
Menelusuri rantai redirect URL singkat (`bit.ly`, `t.co`, `s.id`, dll.) hingga URL tujuan akhir secara aman.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` (URI) | **Ya** | - | URL singkat yang diperiksa |

### 17. `check_package_vulnerabilities`
Mengecek kerentanan keamanan (CVE/GHSA) pada paket `npm`, `PyPI`, `crates.io`, `Go`, `Packagist`, atau detail `cve_id` via OSV.dev.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `cve_id` | `string` | Opsional | - | ID CVE/GHSA spesifik |
| `ecosystem` | `string` | Opsional | - | Ekosistem paket |
| `package` | `string` | Opsional | - | Nama paket |
| `version` | `string` | Opsional | - | Versi paket opsional |

---

## B. Authenticated Personal Tools (Bearer / OAuth)

### 6. `check_news_history`
Mengecek riwayat berita yang sudah dikirim ke Telegram dalam `N` hari terakhir di Supabase (`mcp_sent_news_history`) untuk mencegah duplikasi.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `days` | `integer` (`1..30`) | Tidak | `7` | Rentang hari ke belakang |
| `keyword` | `string` | Tidak | - | Kata kunci filter opsional |

### 7. `trigger_n8n_webhook`
Mengirim payload JSON ke workflow n8n menggunakan `n8n_webhook_base_url` dan `n8n_webhook_secret` (`X-Webhook-Secret`) dari vault `/dashboard`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `webhook_path` | `string` | **Ya** | - | Path/ID webhook atau URL penuh |
| `payload` | `object` | **Ya** | - | Payload JSON yang dikirim |

### 8. `send_telegram_digest`
Mengirim pesan/ringkasan HTML ke Telegram pribadi pengguna (dari vault `/dashboard`) dengan sanitasi tag HTML Telegram, auto-chunking (`<= 4000` karakter), retry backoff, dan pencatatan `news_items` opsional ke `mcp_sent_news_history`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `title` | `string` | **Ya** | - | Judul pesan (diformat `<b>`) |
| `body_html` | `string` | **Ya** | - | Isi pesan HTML Telegram |
| `category` | `enum` (`news`, `alert`, `blueprint`, `chat`) | Tidak | `"chat"` | Kategori pesan |
| `disable_preview` | `boolean` | Tidak | `true` | Nonaktifkan preview tautan |
| `news_items` | `Array<{url, title}>` | Tidak | - | Daftar berita untuk deduplikasi |

### 9. `get_telegram_inbox`
Membaca pesan masuk dari pengguna di bot Telegram yang tersimpan di `mcp_telegram_inbox`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `unread_only` | `boolean` | Tidak | `true` | Hanya ambil pesan belum dibaca |
| `limit` | `integer` (`1..50`) | Tidak | `10` | Jumlah maksimum pesan |
| `mark_as_read` | `boolean` | Tidak | `true` | Tandai pesan sebagai sudah dibaca |

### 10. `send_telegram_photo`
Mengirim gambar (via `photo_url` atau `base64_data`) ke Telegram pribadi pengguna.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `photo_url` | `string` (URI) | Salah satu | - | URL gambar publik |
| `base64_data` | `string` | Salah satu | - | Data gambar base64 / data URI |
| `caption` | `string` | Tidak | - | Caption HTML opsional |
| `disable_notification` | `boolean` | Tidak | `false` | Kirim tanpa suara notifikasi |

### 11. `send_telegram_document`
Mengirim file teks/kode/dokumen (via `content` atau `base64_data`) ke Telegram pribadi pengguna.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `filename` | `string` | **Ya** | - | Nama file beserta ekstensi |
| `content` | `string` | Salah satu | - | Isi file teks/kode |
| `base64_data` | `string` | Salah satu | - | Isi file dalam format base64 |
| `caption` | `string` | Tidak | - | Caption HTML opsional |

### 12. `save_project_blueprint`
Menyimpan dokumen blueprint Markdown ke Supabase (`mcp_project_blueprints`) dengan penomoran versi otomatis (`v1`, `v2`, ...) dan notifikasi Telegram opsional.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` (`^[a-z0-9-]+$`) | **Ya** | - | Identifier unik proyek |
| `title` | `string` | **Ya** | - | Judul blueprint |
| `markdown_content` | `string` | **Ya** | - | Konten Markdown |
| `notify_telegram` | `boolean` | Tidak | `true` | Kirim notifikasi ke Telegram |

### 13. `list_project_blueprints`
Menampilkan daftar blueprint/catatan proyek yang tersimpan di Supabase (`mcp_project_blueprints`).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` | Tidak | - | Filter opsional berdasarkan slug |
| `limit` | `integer` (`1..50`) | Tidak | `20` | Jumlah maksimum item |

### 14. `read_project_blueprint`
Membaca isi Markdown lengkap dari blueprint di Supabase berdasarkan `slug` (versi terbaru atau versi spesifik).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` | **Ya** | - | Slug proyek |
| `version` | `integer` (`>= 1`) | Tidak | Terbaru | Versi spesifik yang ingin dibaca |
