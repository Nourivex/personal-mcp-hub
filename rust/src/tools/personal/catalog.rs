//! Public catalog entries, listed in `services/public_catalog.rs`.

use crate::services::public_catalog::{PublicToolDoc, ToolAccess, ToolParamDoc};

const fn p(
    name: &'static str,
    param_type: &'static str,
    required: bool,
    description: &'static str,
) -> ToolParamDoc {
    ToolParamDoc {
        name,
        param_type,
        required,
        default_value: None,
        description,
    }
}

pub const SAVE_MEMORY: PublicToolDoc = PublicToolDoc {
    name: "save_memory",
    category: "Memory (Private)",
    access: ToolAccess::Authenticated,
    description: "Menyimpan atau memperbarui memori milik akun. Jangan menyimpan rahasia.",
    params: &[
        p("id", "number", false, "ID yang diperbarui"),
        p("key", "string", false, "Key unik"),
        p("title", "string", false, "Judul (wajib untuk baru)"),
        p("content", "string", false, "Isi (wajib untuk baru)"),
        p("tags", "string[]", false, "Tag"),
        p("project", "string", false, "Proyek"),
    ],
};

pub const SEARCH_MEMORY: PublicToolDoc = PublicToolDoc {
    name: "search_memory",
    category: "Memory (Private)",
    access: ToolAccess::Authenticated,
    description: "Mencari memori milik akun di judul, isi, dan tag.",
    params: &[
        p("query", "string", false, "Teks pencarian"),
        p("project", "string", false, "Filter proyek"),
        p("id", "number", false, "Satu memori lengkap"),
        p("key", "string", false, "Satu memori lengkap"),
        p("limit", "number (1..20)", false, "Jumlah hasil"),
    ],
};

pub const DELETE_MEMORY: PublicToolDoc = PublicToolDoc {
    name: "delete_memory",
    category: "Memory (Private)",
    access: ToolAccess::Authenticated,
    description: "Menghapus satu memori milik akun berdasarkan id.",
    params: &[p("id", "number", true, "ID memori")],
};

pub const SEARCH_BLUEPRINTS: PublicToolDoc = PublicToolDoc {
    name: "search_blueprints",
    category: "Storage (Private)",
    access: ToolAccess::Authenticated,
    description: "Mencari isi blueprint milik akun (versi terbaru tiap slug).",
    params: &[
        p("query", "string", true, "Teks pencarian"),
        p("limit", "number (1..20)", false, "Jumlah hasil"),
    ],
};

pub const CREATE_REMINDER: PublicToolDoc = PublicToolDoc {
    name: "create_reminder",
    category: "Reminders (Private)",
    access: ToolAccess::Authenticated,
    description: "Menjadwalkan pengingat ke Telegram milik akun.",
    params: &[
        p("message", "string", true, "Isi pengingat"),
        p("when", "string (ISO 8601)", true, "Waktu"),
        p("timezone", "string (IANA)", false, "Default Asia/Jakarta"),
        p(
            "repeat",
            "enum(\"daily\" | \"weekly\")",
            false,
            "Pengulangan",
        ),
    ],
};

pub const LIST_REMINDERS: PublicToolDoc = PublicToolDoc {
    name: "list_reminders",
    category: "Reminders (Private)",
    access: ToolAccess::Authenticated,
    description: "Menampilkan pengingat milik akun.",
    params: &[
        p("include_done", "boolean", false, "Sertakan yang selesai"),
        p("limit", "number (1..50)", false, "Jumlah hasil"),
    ],
};

pub const CANCEL_REMINDER: PublicToolDoc = PublicToolDoc {
    name: "cancel_reminder",
    category: "Reminders (Private)",
    access: ToolAccess::Authenticated,
    description: "Membatalkan pengingat aktif.",
    params: &[p("id", "number", true, "ID pengingat")],
};

pub const GITHUB_LIST_ACTIVITY: PublicToolDoc = PublicToolDoc {
    name: "github_list_activity",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Commit, issue, pull request, dan run Actions terbaru.",
    params: &[
        p("repo", "string (owner/repo)", true, "Repo"),
        p("limit", "number (1..15)", false, "Jumlah per bagian"),
    ],
};

pub const GITHUB_READ_FILE: PublicToolDoc = PublicToolDoc {
    name: "github_read_file",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Membaca file teks atau folder dari repo GitHub.",
    params: &[
        p("repo", "string (owner/repo)", true, "Repo"),
        p("path", "string", false, "Path"),
        p("ref", "string", false, "Branch, tag, SHA"),
        p("max_chars", "number", false, "Batas karakter"),
    ],
};

pub const GITHUB_CREATE_ISSUE: PublicToolDoc = PublicToolDoc {
    name: "github_create_issue",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Membuat satu issue GitHub.",
    params: &[
        p("repo", "string (owner/repo)", true, "Repo"),
        p("title", "string", true, "Judul"),
        p("body", "string", false, "Isi"),
        p("allow_mentions", "boolean", false, "Izinkan mention"),
    ],
};

pub const GET_DEPLOY_STATUS: PublicToolDoc = PublicToolDoc {
    name: "get_deploy_status",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Status deployment Vercel terbaru beserta log error.",
    params: &[
        p("project", "string", false, "Proyek"),
        p("limit", "number (1..10)", false, "Jumlah deployment"),
    ],
};

pub const LIST_TRELLO_CARDS: PublicToolDoc = PublicToolDoc {
    name: "list_trello_cards",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Menampilkan board, list, dan kartu Trello.",
    params: &[
        p("board_id", "string", false, "ID board"),
        p("list_id", "string", false, "ID list"),
        p("limit", "number (1..100)", false, "Jumlah kartu"),
    ],
};

pub const CREATE_TRELLO_CARD: PublicToolDoc = PublicToolDoc {
    name: "create_trello_card",
    category: "Developer (Private)",
    access: ToolAccess::Authenticated,
    description: "Membuat satu kartu Trello.",
    params: &[
        p("list_id", "string", true, "ID list"),
        p("name", "string", true, "Judul kartu"),
        p("description", "string", false, "Deskripsi"),
        p("due", "string (ISO 8601)", false, "Tenggat"),
    ],
};

/// (English title, Indonesian title, English text, Indonesian text) for the home page.
pub fn page_copy(name: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    Some(match name {
        "save_memory" => (
            "Save Memory",
            "Simpan Memori",
            "Save or update a note that every AI client on your account can read.",
            "Menyimpan atau memperbarui memori milik akun. Jangan menyimpan rahasia.",
        ),
        "search_memory" => (
            "Search Memory",
            "Cari Memori",
            "Search your own memories by title, content and tags.",
            "Mencari memori milik akun di judul, isi, dan tag.",
        ),
        "delete_memory" => (
            "Delete Memory",
            "Hapus Memori",
            "Delete one of your memories by ID.",
            "Menghapus satu memori milik akun berdasarkan id.",
        ),
        "search_blueprints" => (
            "Search Blueprints",
            "Cari Blueprint",
            "Search the latest version of your blueprints and get short snippets.",
            "Mencari isi blueprint milik akun (versi terbaru tiap slug).",
        ),
        "create_reminder" => (
            "Create Reminder",
            "Buat Pengingat",
            "Schedule a reminder sent to your own Telegram, optionally daily or weekly.",
            "Menjadwalkan pengingat ke Telegram milik akun.",
        ),
        "list_reminders" => (
            "List Reminders",
            "Daftar Pengingat",
            "List your reminders.",
            "Menampilkan pengingat milik akun.",
        ),
        "cancel_reminder" => (
            "Cancel Reminder",
            "Batalkan Pengingat",
            "Cancel a pending reminder.",
            "Membatalkan pengingat aktif.",
        ),
        "github_list_activity" => (
            "GitHub Activity",
            "Aktivitas GitHub",
            "Latest commits, issues, pull requests and Actions runs of a repository.",
            "Commit, issue, pull request, dan run Actions terbaru.",
        ),
        "github_read_file" => (
            "Read GitHub File",
            "Baca File GitHub",
            "Read a text file or folder listing from a repository.",
            "Membaca file teks atau folder dari repo GitHub.",
        ),
        "github_create_issue" => (
            "Create GitHub Issue",
            "Buat Issue GitHub",
            "Open one issue. Mentions are disabled unless you ask for them.",
            "Membuat satu issue GitHub.",
        ),
        "get_deploy_status" => (
            "Vercel Deploy Status",
            "Status Deploy Vercel",
            "Latest Vercel deployments with URL, commit and the build error tail.",
            "Status deployment Vercel terbaru beserta log error.",
        ),
        "list_trello_cards" => (
            "List Trello Cards",
            "Lihat Kartu Trello",
            "Browse your boards, lists and open cards.",
            "Menampilkan board, list, dan kartu Trello.",
        ),
        "create_trello_card" => (
            "Create Trello Card",
            "Buat Kartu Trello",
            "Add one card to a list.",
            "Membuat satu kartu Trello.",
        ),
        _ => return None,
    })
}
