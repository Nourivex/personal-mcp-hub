//! MCP `tools/list` definitions of the research tools.

use serde_json::{Value, json};

fn tool(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "required": required, "properties": properties },
    })
}

pub fn tool_definitions() -> Vec<Value> {
    let key = |description: &str| json!({ "type": "string", "pattern": "^[A-Z0-9]{8}$", "description": description });
    let start =
        json!({ "type": "integer", "minimum": 0, "default": 0, "description": "Offset halaman" });
    vec![
        tool(
            "search_papers",
            "Mencari paper ilmiah lewat OpenAlex: judul, penulis, tahun, DOI, sitasi, akses terbuka, dan abstrak singkat.",
            &["query"],
            json!({
                "query": { "type": "string", "minLength": 1, "maxLength": 300, "description": "Topik atau kata kunci" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 25, "default": 10 },
                "year_from": { "type": "integer", "description": "Tahun terbit paling awal" },
                "year_to": { "type": "integer", "description": "Tahun terbit paling akhir" },
                "open_access_only": { "type": "boolean", "default": false },
                "sort": { "type": "string", "enum": ["relevance", "cited", "newest"], "default": "relevance" },
            }),
        ),
        tool(
            "verify_doi",
            "Memeriksa DOI di Crossref: metadata, BibTeX, referensi gaya APA, dan catatan retraksi. Membedakan DOI tidak terdaftar dengan layanan yang sedang gagal.",
            &["doi"],
            json!({ "doi": { "type": "string", "description": "DOI atau URL doi.org" } }),
        ),
        tool(
            "audit_seo_page",
            "Mengaudit SEO satu halaman publik: title, description, canonical, Open Graph, Twitter, lang, H1, viewport, robots, JSON-LD, robots.txt, dan sitemap.",
            &["url"],
            json!({ "url": { "type": "string", "format": "uri", "description": "URL halaman" } }),
        ),
        tool(
            "search_zotero",
            "Mencari item di library Zotero pribadi Anda.",
            &[],
            json!({
                "query": { "type": "string", "description": "Kata kunci" },
                "full_text": { "type": "boolean", "default": false, "description": "Cari juga isi full-text" },
                "item_type": { "type": "string", "description": "Contoh: journalArticle, book" },
                "tag": { "type": "string" },
                "collection_key": key("Batasi ke satu koleksi"),
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 },
                "start": start.clone(),
            }),
        ),
        tool(
            "list_zotero_collections",
            "Menampilkan koleksi Zotero Anda, atau subkoleksi dari satu koleksi.",
            &[],
            json!({ "parent_key": key("Kunci koleksi induk"), "start": start.clone() }),
        ),
        tool(
            "get_zotero_item",
            "Mengambil metadata, catatan, dan daftar lampiran satu item Zotero.",
            &["item_key"],
            json!({ "item_key": key("Kunci item") }),
        ),
        tool(
            "export_zotero_bibliography",
            "Membuat daftar pustaka (APA atau gaya CSL lain) atau ekspor BibTeX, RIS, CSL JSON dari library Zotero Anda.",
            &[],
            json!({
                "format": { "type": "string", "enum": ["bibliography", "bibtex", "ris", "csljson"], "default": "bibliography" },
                "style": { "type": "string", "default": "apa", "description": "Gaya CSL untuk format bibliography" },
                "item_keys": { "type": "array", "maxItems": 50, "items": { "type": "string" } },
                "collection_key": key("Batasi ke satu koleksi"),
                "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 50, "description": "Untuk format ekspor" },
                "start": start,
            }),
        ),
        tool(
            "add_zotero_by_doi",
            "Memverifikasi DOI di Crossref, memeriksa duplikat, lalu menambahkan item ke library Zotero Anda.",
            &["doi"],
            json!({ "doi": { "type": "string" }, "collection_key": key("Koleksi tujuan") }),
        ),
        tool(
            "add_zotero_note",
            "Menambahkan catatan teks ke sebuah item Zotero.",
            &["item_key", "note"],
            json!({
                "item_key": key("Kunci item"),
                "note": { "type": "string", "minLength": 1, "maxLength": 20000, "description": "Teks biasa, baris kosong memisahkan paragraf" },
            }),
        ),
    ]
}
