//! Public catalog entries and homepage copy of the research tools.

use crate::public_page::LocalizedToolCopy;
use crate::services::public_catalog::{PublicToolDoc, ToolAccess, ToolParamDoc};

pub const SEARCH_PAPERS: PublicToolDoc = PublicToolDoc {
    name: "search_papers",
    category: "Research",
    access: ToolAccess::Public,
    description: "Mencari paper ilmiah lewat OpenAlex.",
    params: &[
        ToolParamDoc {
            name: "query",
            param_type: "string",
            required: true,
            default_value: None,
            description: "Topik atau kata kunci",
        },
        ToolParamDoc {
            name: "limit",
            param_type: "number (1..25)",
            required: false,
            default_value: Some("10"),
            description: "Jumlah hasil",
        },
        ToolParamDoc {
            name: "year_from",
            param_type: "number",
            required: false,
            default_value: None,
            description: "Tahun awal",
        },
        ToolParamDoc {
            name: "year_to",
            param_type: "number",
            required: false,
            default_value: None,
            description: "Tahun akhir",
        },
        ToolParamDoc {
            name: "open_access_only",
            param_type: "boolean",
            required: false,
            default_value: Some("false"),
            description: "Hanya akses terbuka",
        },
        ToolParamDoc {
            name: "sort",
            param_type: "enum(\"relevance\" | \"cited\" | \"newest\")",
            required: false,
            default_value: Some("\"relevance\""),
            description: "Urutan",
        },
    ],
};

pub const VERIFY_DOI: PublicToolDoc = PublicToolDoc {
    name: "verify_doi",
    category: "Research",
    access: ToolAccess::Public,
    description: "Memeriksa DOI di Crossref dan menghasilkan metadata, BibTeX, dan referensi APA.",
    params: &[ToolParamDoc {
        name: "doi",
        param_type: "string",
        required: true,
        default_value: None,
        description: "DOI atau URL doi.org",
    }],
};

pub const AUDIT_SEO_PAGE: PublicToolDoc = PublicToolDoc {
    name: "audit_seo_page",
    category: "Web Extractor",
    access: ToolAccess::Public,
    description: "Mengaudit meta, Open Graph, canonical, JSON-LD, robots.txt, dan sitemap sebuah halaman.",
    params: &[ToolParamDoc {
        name: "url",
        param_type: "string (URL)",
        required: true,
        default_value: None,
        description: "URL halaman publik",
    }],
};

pub const SEARCH_ZOTERO: PublicToolDoc = PublicToolDoc {
    name: "search_zotero",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Mencari item di library Zotero pribadi.",
    params: &[
        ToolParamDoc {
            name: "query",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Kata kunci",
        },
        ToolParamDoc {
            name: "full_text",
            param_type: "boolean",
            required: false,
            default_value: Some("false"),
            description: "Cari isi full-text",
        },
        ToolParamDoc {
            name: "item_type",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Jenis item",
        },
        ToolParamDoc {
            name: "tag",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Tag",
        },
        ToolParamDoc {
            name: "collection_key",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Kunci koleksi",
        },
        ToolParamDoc {
            name: "limit",
            param_type: "number (1..50)",
            required: false,
            default_value: Some("20"),
            description: "Jumlah hasil",
        },
        ToolParamDoc {
            name: "start",
            param_type: "number",
            required: false,
            default_value: Some("0"),
            description: "Offset",
        },
    ],
};

pub const LIST_ZOTERO_COLLECTIONS: PublicToolDoc = PublicToolDoc {
    name: "list_zotero_collections",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Menampilkan koleksi dan subkoleksi Zotero.",
    params: &[
        ToolParamDoc {
            name: "parent_key",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Kunci koleksi induk",
        },
        ToolParamDoc {
            name: "start",
            param_type: "number",
            required: false,
            default_value: Some("0"),
            description: "Offset",
        },
    ],
};

pub const GET_ZOTERO_ITEM: PublicToolDoc = PublicToolDoc {
    name: "get_zotero_item",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Mengambil metadata, catatan, dan lampiran item Zotero.",
    params: &[ToolParamDoc {
        name: "item_key",
        param_type: "string",
        required: true,
        default_value: None,
        description: "Kunci item",
    }],
};

pub const EXPORT_ZOTERO_BIBLIOGRAPHY: PublicToolDoc = PublicToolDoc {
    name: "export_zotero_bibliography",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Membuat daftar pustaka atau ekspor BibTeX, RIS, CSL JSON.",
    params: &[
        ToolParamDoc {
            name: "format",
            param_type: "enum(\"bibliography\" | \"bibtex\" | \"ris\" | \"csljson\")",
            required: false,
            default_value: Some("\"bibliography\""),
            description: "Format keluaran",
        },
        ToolParamDoc {
            name: "style",
            param_type: "string",
            required: false,
            default_value: Some("\"apa\""),
            description: "Gaya CSL",
        },
        ToolParamDoc {
            name: "item_keys",
            param_type: "array<string>",
            required: false,
            default_value: None,
            description: "Maksimal 50 kunci",
        },
        ToolParamDoc {
            name: "collection_key",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Kunci koleksi",
        },
        ToolParamDoc {
            name: "limit",
            param_type: "number (1..100)",
            required: false,
            default_value: Some("50"),
            description: "Untuk format ekspor",
        },
        ToolParamDoc {
            name: "start",
            param_type: "number",
            required: false,
            default_value: Some("0"),
            description: "Offset",
        },
    ],
};

pub const ADD_ZOTERO_BY_DOI: PublicToolDoc = PublicToolDoc {
    name: "add_zotero_by_doi",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Menambahkan item Zotero dari DOI yang terverifikasi, tanpa duplikat.",
    params: &[
        ToolParamDoc {
            name: "doi",
            param_type: "string",
            required: true,
            default_value: None,
            description: "DOI",
        },
        ToolParamDoc {
            name: "collection_key",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Koleksi tujuan",
        },
    ],
};

pub const ADD_ZOTERO_NOTE: PublicToolDoc = PublicToolDoc {
    name: "add_zotero_note",
    category: "Zotero",
    access: ToolAccess::Authenticated,
    description: "Menambahkan catatan ke item Zotero.",
    params: &[
        ToolParamDoc {
            name: "item_key",
            param_type: "string",
            required: true,
            default_value: None,
            description: "Kunci item",
        },
        ToolParamDoc {
            name: "note",
            param_type: "string",
            required: true,
            default_value: None,
            description: "Isi catatan",
        },
    ],
};

pub const ALL: &[PublicToolDoc] = &[
    SEARCH_PAPERS,
    VERIFY_DOI,
    AUDIT_SEO_PAGE,
    SEARCH_ZOTERO,
    LIST_ZOTERO_COLLECTIONS,
    GET_ZOTERO_ITEM,
    EXPORT_ZOTERO_BIBLIOGRAPHY,
    ADD_ZOTERO_BY_DOI,
    ADD_ZOTERO_NOTE,
];

pub(crate) fn tool_copy(name: &str) -> Option<LocalizedToolCopy> {
    let (en_title, id_title, en_desc) = match name {
        "search_papers" => (
            "Academic Paper Search",
            "Cari Paper Ilmiah",
            "Search scholarly papers on OpenAlex with authors, DOI, citations and open access links.",
        ),
        "verify_doi" => (
            "DOI Verifier",
            "Verifikasi DOI",
            "Check a DOI on Crossref and get metadata, BibTeX, an APA reference and retraction notices.",
        ),
        "audit_seo_page" => (
            "Page SEO Audit",
            "Audit SEO Halaman",
            "Audit title, meta tags, Open Graph, canonical, JSON-LD, robots.txt and sitemap.",
        ),
        "search_zotero" => (
            "Search Zotero Library",
            "Cari di Library Zotero",
            "Search your own Zotero library, optionally including full text.",
        ),
        "list_zotero_collections" => (
            "Zotero Collections",
            "Koleksi Zotero",
            "List your Zotero collections and subcollections.",
        ),
        "get_zotero_item" => (
            "Zotero Item Details",
            "Detail Item Zotero",
            "Read one item with its metadata, notes and attachment list.",
        ),
        "export_zotero_bibliography" => (
            "Zotero Bibliography Export",
            "Ekspor Daftar Pustaka",
            "Build a bibliography (APA and other CSL styles) or export BibTeX, RIS and CSL JSON.",
        ),
        "add_zotero_by_doi" => (
            "Add to Zotero by DOI",
            "Tambah ke Zotero via DOI",
            "Verify a DOI, check for duplicates and add it to your library. Needs a write-capable key.",
        ),
        "add_zotero_note" => (
            "Add Zotero Note",
            "Tambah Catatan Zotero",
            "Attach a note to an item. Needs a write-capable key.",
        ),
        _ => return None,
    };
    let id_desc = ALL.iter().find(|t| t.name == name)?.description;
    Some(LocalizedToolCopy {
        en_title,
        id_title,
        en_desc,
        id_desc,
    })
}
