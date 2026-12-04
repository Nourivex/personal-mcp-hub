# AGENTS.md — Panduan Agent (Personal MCP Hub)

> **Pemilik / Peneliti:** Muhammad Affif ([@nourivex](https://github.com/nourivex)) | NIM `24225046`  
> **Program Studi:** S1 Teknik Informatika, Fakultas Sains dan Teknologi, Universitas Harkat Negeri Tegal  
> **Mode Workspace:** `software` | **Dibuat:** 2026-12-04  
> **Aturan Komunikasi:** Sapa pemilik workspace sebagai **Mas Affif**. Berkomunikasi secara langsung, hormat, objektif, teknis, dan ringkas dalam bahasa Indonesia (kecuali diminta bahasa lain). Jangan mengubah substansi yang sudah divalidasi tanpa konfirmasi.

---
## 1. Standar Rekayasa Perangkat Lunak
- Ikuti arsitektur, struktur direktori, dan konvensi kode yang sudah ada di repositori; jangan menambah dependensi baru tanpa persetujuan Mas Affif.
- Jaga keamanan secara default: validasi input, otorisasi berbasis peran (RBAC/Policy), pencegahan IDOR/XSS/SQLi, dan jangan pernah membocorkan secret/kredensial ke git.
- Verifikasi setiap perubahan kode dengan pengujian otomatis (unit/feature test, linter/formatter, dan build aset) sebelum melapor selesai.
- Jika proyek berjalan di container/DDEV/Docker, jalankan perintah runtime di dalam lingkungan tersebut agar konsisten dengan konfigurasi proyek.
