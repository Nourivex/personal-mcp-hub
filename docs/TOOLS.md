# Referensi Lengkap MCP Tools (58 Tools)

Personal MCP Hub menyediakan **20 tool publik** (Tamu, tanpa login lewat `/mcp`) dan **38 tool login** (`Authorization: Bearer <token>` atau `/mcp/oauth`).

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

Tool Telegram (`send_telegram_digest`, `send_telegram_photo`, `send_telegram_document`, `get_telegram_inbox`) dan `trigger_n8n_webhook` baru muncul di `tools/list` setelah Telegram atau n8n milik akun dihubungkan di `/dashboard`. Sambungkan ulang klien MCP bila daftarnya belum berubah. `get_telegram_inbox` khusus Owner.

### 18. `check_news_history`
Mengecek riwayat berita yang sudah dikirim ke Telegram dalam `N` hari terakhir di Supabase (`mcp_sent_news_history`) untuk mencegah duplikasi.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `days` | `integer` (`1..30`) | Tidak | `7` | Rentang hari ke belakang |
| `keyword` | `string` | Tidak | - | Kata kunci filter opsional |

### 19. `trigger_n8n_webhook`
Mengirim payload JSON ke workflow n8n menggunakan `n8n_webhook_base_url` dan `n8n_webhook_secret` (`X-Webhook-Secret`) dari vault `/dashboard`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `webhook_path` | `string` | **Ya** | - | Path/ID webhook atau URL penuh |
| `payload` | `object` | **Ya** | - | Payload JSON yang dikirim |

### 20. `send_telegram_digest`
Mengirim pesan/ringkasan HTML ke Telegram pribadi pengguna (dari vault `/dashboard`) dengan sanitasi tag HTML Telegram, auto-chunking (`<= 4000` karakter), retry backoff, dan pencatatan `news_items` opsional ke `mcp_sent_news_history`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `title` | `string` | **Ya** | - | Judul pesan (diformat `<b>`) |
| `body_html` | `string` | **Ya** | - | Isi pesan HTML Telegram |
| `category` | `enum` (`news`, `alert`, `blueprint`, `chat`) | Tidak | `"chat"` | Kategori pesan |
| `disable_preview` | `boolean` | Tidak | `true` | Nonaktifkan preview tautan |
| `news_items` | `Array<{url, title}>` | Tidak | - | Daftar berita untuk deduplikasi |

### 21. `get_telegram_inbox`
**Khusus Owner.** Membaca pesan masuk dari pengguna di bot Telegram yang tersimpan di `mcp_telegram_inbox`.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `unread_only` | `boolean` | Tidak | `true` | Hanya ambil pesan belum dibaca |
| `limit` | `integer` (`1..50`) | Tidak | `10` | Jumlah maksimum pesan |
| `mark_as_read` | `boolean` | Tidak | `true` | Tandai pesan sebagai sudah dibaca |

### 22. `send_telegram_photo`
Mengirim gambar (via `photo_url` atau `base64_data`) ke Telegram pribadi pengguna.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `photo_url` | `string` (URI) | Salah satu | - | URL gambar publik |
| `base64_data` | `string` | Salah satu | - | Data gambar base64 / data URI |
| `caption` | `string` | Tidak | - | Caption HTML opsional |
| `disable_notification` | `boolean` | Tidak | `false` | Kirim tanpa suara notifikasi |

### 23. `send_telegram_document`
Mengirim file teks/kode/dokumen (via `content` atau `base64_data`) ke Telegram pribadi pengguna.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `filename` | `string` | **Ya** | - | Nama file beserta ekstensi |
| `content` | `string` | Salah satu | - | Isi file teks/kode |
| `base64_data` | `string` | Salah satu | - | Isi file dalam format base64 |
| `caption` | `string` | Tidak | - | Caption HTML opsional |

### 24. `save_project_blueprint`
Menyimpan dokumen blueprint Markdown ke Supabase (`mcp_project_blueprints`) dengan penomoran versi otomatis (`v1`, `v2`, ...) dan notifikasi Telegram opsional.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` (`^[a-z0-9-]+$`) | **Ya** | - | Identifier unik proyek |
| `title` | `string` | **Ya** | - | Judul blueprint |
| `markdown_content` | `string` | **Ya** | - | Konten Markdown |
| `notify_telegram` | `boolean` | Tidak | `true` | Kirim notifikasi ke Telegram |

### 25. `list_project_blueprints`
Menampilkan daftar blueprint/catatan proyek yang tersimpan di Supabase (`mcp_project_blueprints`).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` | Tidak | - | Filter opsional berdasarkan slug |
| `limit` | `integer` (`1..50`) | Tidak | `20` | Jumlah maksimum item |

### 26. `read_project_blueprint`
Membaca isi Markdown lengkap dari blueprint di Supabase berdasarkan `slug` (versi terbaru atau versi spesifik).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `slug` | `string` | **Ya** | - | Slug proyek |
| `version` | `integer` (`>= 1`) | Tidak | Terbaru | Versi spesifik yang ingin dibaca |

## C. Integrasi Milik Pengguna: n8n API dan Penyedia AI

Tool ini hanya muncul setelah akun mengisi kredensialnya sendiri di `/dashboard`. Workflow n8n selalu disimpan sebagai draft. Isi permintaan tool AI dikirim ke penyedia yang dipilih pengguna.

### 27. `list_n8n_workflows`
Mencari workflow di n8n milik pengguna. Mengembalikan id, status aktif, version_id, dan next_cursor. Panggil get_n8n_workflow sebelum mengubah.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `name` | `string` | Tidak | - | Filter nama |
| `active` | `boolean` | Tidak | - | Filter status aktif |
| `tags` | `string` | Tidak | - | Nama tag, pisahkan dengan koma |
| `limit` | `integer (1..50)` | Tidak | `20` | Jumlah per halaman |
| `cursor` | `string` | Tidak | - | next_cursor dari panggilan sebelumnya |

### 28. `get_n8n_workflow`
Membaca satu workflow n8n: node, connections, settings, dan version_id. Credential hanya berupa referensi id dan nama. Data pin dan static data tidak ditampilkan.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `workflow_id` | `string` | **Ya** | - | ID workflow |

### 29. `create_n8n_workflow`
Membuat workflow n8n baru sebagai draft (tidak aktif). Wajib name, nodes, connections. Tiap node berisi id, name, type, typeVersion, position [x,y], parameters. connections memakai nama node sumber sebagai key: {"Webhook":{"main":[[{"node":"Set","type":"main","index":0}]]}}. Jangan mengarang credential: pengguna memilihnya di n8n. Setelah dibuat, minta pengguna memeriksa, lalu aktifkan dengan set_n8n_workflow_status.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `name` | `string` | **Ya** | - | Nama workflow |
| `nodes` | `array` | **Ya** | - | Daftar node n8n |
| `connections` | `object` | **Ya** | - | Koneksi antar node |
| `settings` | `object` | Tidak | `{"executionOrder":"v1"}` | Pengaturan workflow |

### 30. `update_n8n_workflow`
Mengubah workflow n8n sebagai draft, tidak pernah mengaktifkan. Panggil get_n8n_workflow dulu, lalu kirim workflow_id, version_id, dan objek workflow berisi bagian yang diubah (name, nodes, connections, settings). Bagian yang tidak dikirim tetap. nodes dan connections diganti utuh, jadi kirim lengkap. settings digabung, null menghapus satu pengaturan. Workflow aktif ditolak jika versi n8n tidak terbukti bisa menyimpan draft.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `workflow_id` | `string` | **Ya** | - | ID workflow |
| `version_id` | `string` | Tidak | - | version_id dari get_n8n_workflow (wajib salah satu dengan updated_at) |
| `updated_at` | `string` | Tidak | - | updated_at, jika version_id tidak ada |
| `workflow` | `object` | **Ya** | - | Bagian yang diubah: name, nodes, connections, settings |

### 31. `set_n8n_workflow_status`
Mengaktifkan (menerbitkan draft terbaru, trigger mulai berjalan) atau menonaktifkan workflow n8n. Konfirmasi ke pengguna sebelum mengaktifkan.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `workflow_id` | `string` | **Ya** | - | ID workflow |
| `active` | `boolean` | **Ya** | - | true untuk aktif, false untuk nonaktif |

### 32. `list_n8n_executions`
Melihat riwayat eksekusi n8n. Secara default hanya status dan pesan error. Isi execution_id untuk satu eksekusi, dan include_details true hanya jika perlu data tiap node (bisa berisi data pribadi).

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `status` | `string` | Tidak | - | canceled, crashed, error, new, running, success, unknown, waiting |
| `workflow_id` | `string` | Tidak | - | Filter workflow |
| `limit` | `integer (1..50)` | Tidak | `10` | Jumlah per halaman |
| `cursor` | `string` | Tidak | - | next_cursor sebelumnya |
| `execution_id` | `string` | Tidak | - | Ambil satu eksekusi |
| `include_details` | `boolean` | Tidak | `false` | Sertakan data node (butuh execution_id) |

### 33. `retry_n8n_execution`
Mengulang eksekusi n8n yang gagal. PERINGATAN: email, pesan, pembayaran, atau penulisan data yang sudah terjadi bisa terulang. Konfirmasi ke pengguna dulu.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `execution_id` | `string` | **Ya** | - | ID eksekusi |
| `load_workflow` | `boolean` | Tidak | `false` | true memakai workflow tersimpan terbaru, false memakai versi saat eksekusi |

### 34. `ask_ai_model`
Mengirim pertanyaan ke model AI yang diatur pengguna di /dashboard (memakai API key dan kuotanya). Model itu tidak melihat percakapan ini, jadi sertakan konteks yang perlu di prompt.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `prompt` | `string` | **Ya** | - | Pertanyaan atau tugas (maks 32000 karakter) |
| `system` | `string` | Tidak | - | Instruksi sistem (maks 4000 karakter) |
| `max_output_tokens` | `integer (1..8192)` | Tidak | `2048` | Batas output |

### 35. `summarize_url`
Mengambil halaman web publik dan meringkasnya lewat penyedia AI pengguna, tanpa memenuhi konteks dengan isi halaman.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` | **Ya** | - | URL halaman |
| `instructions` | `string` | Tidak | - | Fokus atau bahasa ringkasan (maks 1000 karakter) |
| `max_output_tokens` | `integer (1..8192)` | Tidak | `2048` | Batas output |

### 36. `analyze_image_url`
Mengunduh gambar publik (PNG, JPEG, GIF, WebP, maks 4 MB) dan menganalisisnya dengan model AI pengguna. Model harus mendukung gambar.

| Parameter | Tipe | Wajib | Default | Deskripsi |
| :--- | :--- | :---: | :--- | :--- |
| `url` | `string` | **Ya** | - | URL gambar |
| `question` | `string` | Tidak | - | Pertanyaan tentang gambar |
| `max_output_tokens` | `integer (1..8192)` | Tidak | `2048` | Batas output |

---

## D. Memori, Pengingat, dan Integrasi Developer (Login)

### 37. `save_memory`
Menyimpan atau memperbarui memori milik akun. Perbarui dengan `id` atau `key`; key milik memori lain ditolak. Maks 500 memori, isi 10000 karakter. Jangan menyimpan rahasia.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `id` | integer | Tidak |
| `key` | string | Tidak |
| `title` | string | Tidak |
| `content` | string | Tidak |
| `tags` | string[] (maks 10) | Tidak |
| `project` | string | Tidak |

### 38. `search_memory`
Mencari judul, isi, dan tag (substring biasa). Tanpa `query` menampilkan yang terbaru. `id` atau `key` mengembalikan isi lengkap.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `query` | string | Tidak |
| `project` | string | Tidak |
| `id` | integer | Tidak |
| `key` | string | Tidak |
| `limit` | integer (1..20) | Tidak |

### 39. `delete_memory`
Menghapus satu memori milik akun.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `id` | integer | **Ya** |

### 40. `search_blueprints`
Mencari judul dan isi versi terbaru tiap slug, mengembalikan cuplikan.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `query` | string | **Ya** |
| `limit` | integer (1..20) | Tidak |

### 41. `create_reminder`
Butuh Telegram terhubung. `when` berupa ISO 8601 dengan offset, atau waktu lokal plus `timezone` (default Asia/Jakarta). Jam di celah DST dan waktu lewat ditolak, maksimal 366 hari ke depan dan 50 pengingat aktif. Pengiriman minimal sekali: duplikat jarang mungkin terjadi.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `message` | string (maks 1000) | **Ya** |
| `when` | string | **Ya** |
| `timezone` | string | Tidak |
| `repeat` | none, daily, weekly | Tidak |

### 42. `list_reminders`
Butuh Telegram terhubung.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `include_done` | boolean | Tidak |
| `limit` | integer (1..50) | Tidak |

### 43. `cancel_reminder`
Butuh Telegram terhubung. Membatalkan pengingat aktif.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `id` | integer | **Ya** |

### 44. `github_list_activity`
Butuh token GitHub. Commit, issue, PR, dan run Actions; bagian tanpa izin ditandai `unavailable`.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `repo` | owner/repo | **Ya** |
| `limit` | integer (1..15) | Tidak |

### 45. `github_read_file`
Butuh token GitHub. File teks maks 200 KB atau daftar folder.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `repo` | owner/repo | **Ya** |
| `path` | string | Tidak |
| `ref` | string | Tidak |
| `max_chars` | integer (maks 60000) | Tidak |

### 46. `github_create_issue`
Butuh token GitHub dengan Issues write. Satu request tanpa retry; mention dinonaktifkan secara default.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `repo` | owner/repo | **Ya** |
| `title` | string | **Ya** |
| `body` | string | Tidak |
| `allow_mentions` | boolean | Tidak |

### 47. `get_deploy_status`
Butuh token Vercel. Status, URL, commit, dan ekor log error deployment gagal terbaru.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `project` | string | Tidak |
| `limit` | integer (1..10) | Tidak |

### 48. `list_trello_cards`
Butuh Trello terhubung. Tanpa argumen: board dan list. Dengan ID: kartu terbuka.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `board_id` | string | Tidak |
| `list_id` | string | Tidak |
| `limit` | integer (1..100) | Tidak |

### 49. `create_trello_card`
Butuh Trello terhubung. Membuat satu kartu, tanpa retry.

| Parameter | Tipe | Wajib |
| :--- | :--- | :---: |
| `list_id` | string | **Ya** |
| `name` | string | **Ya** |
| `description` | string | Tidak |
| `due` | ISO 8601 | Tidak |


---

## E. Riset & Zotero

`search_papers`, `verify_doi`, dan `audit_seo_page` terbuka untuk Tamu. Tool Zotero muncul setelah API key disimpan di `/dashboard`; dua tool tulis hanya muncul bila key punya izin tulis. Hanya library pribadi.

### 50. `search_papers`
Cari paper di OpenAlex. Env opsional `OPENALEX_API_KEY`.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `query` | **Ya** | Kata kunci, maks. 300 karakter |
| `limit` | Tidak | 1..25, default 10 |
| `year_from`, `year_to` | Tidak | Rentang tahun |
| `open_access_only` | Tidak | Hanya akses terbuka |
| `sort` | Tidak | `relevance`, `cited`, `newest` |

### 51. `verify_doi`
Metadata, BibTeX, referensi gaya APA, dan catatan retraksi dari Crossref. `not_found` berbeda dengan layanan gagal. Env opsional `CROSSREF_MAILTO`.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `doi` | **Ya** | DOI atau URL doi.org |

### 52. `audit_seo_page`
Audit meta, Open Graph, Twitter, canonical, H1, JSON-LD, robots.txt, dan sitemap. Halaman dibaca maks. 1 MB.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `url` | **Ya** | URL publik |

### 53. `search_zotero`
Cari item di library.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `query` | Tidak | Kata kunci |
| `full_text` | Tidak | Cari isi full-text |
| `item_type`, `tag`, `collection_key` | Tidak | Filter |
| `limit`, `start` | Tidak | 1..50, offset |

### 54. `list_zotero_collections`
Daftar koleksi atau subkoleksi (100 per halaman).

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `parent_key` | Tidak | Koleksi induk |
| `start` | Tidak | Offset |

### 55. `get_zotero_item`
Metadata, catatan, dan daftar lampiran (tanpa unduhan berkas).

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `item_key` | **Ya** | Kunci item |

### 56. `export_zotero_bibliography`
Daftar pustaka CSL (default APA) atau ekspor BibTeX, RIS, CSL JSON.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `format` | Tidak | `bibliography`, `bibtex`, `ris`, `csljson` |
| `style` | Tidak | Nama gaya CSL, default `apa` |
| `item_keys`, `collection_key` | Tidak | Pilihan item |
| `limit`, `start` | Tidak | Untuk ekspor, maks. 100 |

### 57. `add_zotero_by_doi`
Verifikasi di Crossref, cek duplikat, lalu buat item. Butuh key dengan izin tulis.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `doi` | **Ya** | DOI |
| `collection_key` | Tidak | Koleksi tujuan |

### 58. `add_zotero_note`
Tambah catatan teks biasa (HTML di-escape). Butuh key dengan izin tulis.

| Parameter | Wajib | Deskripsi |
| :--- | :---: | :--- |
| `item_key` | **Ya** | Item induk |
| `note` | **Ya** | Maks. 20000 karakter |
