//! Registration of the n8n API and AI provider tools: definitions, catalog and dispatch.

use serde_json::{Value, json};

use crate::principal::Principal;
use crate::services::public_catalog::{PublicToolDoc, ToolAccess, ToolParamDoc};
use crate::services::security::SafeFetcher;
use crate::services::vault::load_vault;
use crate::state::AppState;
use crate::tools::{ToolCallResult, ai, n8n};

pub fn is_n8n_tool(name: &str) -> bool {
    matches!(
        name,
        "list_n8n_workflows"
            | "get_n8n_workflow"
            | "create_n8n_workflow"
            | "update_n8n_workflow"
            | "set_n8n_workflow_status"
            | "list_n8n_executions"
            | "retry_n8n_execution"
    )
}

pub fn is_ai_tool(name: &str) -> bool {
    matches!(name, "ask_ai_model" | "summarize_url" | "analyze_image_url")
}

/// Tools for the signed-in user's own integrations. `server.rs` decides who sees them.
pub async fn call_with(
    fetcher: &SafeFetcher,
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> ToolCallResult {
    // Only this account's vault: never another account's or a hub credential.
    let cfg = match load_vault(state.db.as_ref(), principal, &state.env).await {
        Ok(cfg) => cfg.unwrap_or_default(),
        Err(e) => return ToolCallResult::error(e),
    };
    if is_n8n_tool(name) {
        n8n::call(fetcher, &cfg, name, args).await
    } else {
        ai::call(fetcher, state, &cfg, name, args).await
    }
}

pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "list_n8n_workflows",
            "description": "Mencari workflow di n8n milik pengguna. Mengembalikan id, status aktif, version_id, dan next_cursor. Panggil get_n8n_workflow sebelum mengubah.",
            "inputSchema": {
                "type": "object",
                "required": [],
                "properties": {
                    "name": {"type": "string", "description": "Filter nama"},
                    "active": {"type": "boolean", "description": "Filter status aktif"},
                    "tags": {"type": "string", "description": "Nama tag, pisahkan dengan koma"},
                    "limit": {"type": "integer", "description": "Jumlah per halaman", "minimum": 1, "maximum": 50},
                    "cursor": {"type": "string", "description": "next_cursor dari panggilan sebelumnya"}
                }
            }
        }),
        json!({
            "name": "get_n8n_workflow",
            "description": "Membaca satu workflow n8n: node, connections, settings, dan version_id. Credential hanya berupa referensi id dan nama. Data pin dan static data tidak ditampilkan.",
            "inputSchema": {
                "type": "object",
                "required": ["workflow_id"],
                "properties": {
                    "workflow_id": {"type": "string", "description": "ID workflow"}
                }
            }
        }),
        json!({
            "name": "create_n8n_workflow",
            "description": "Membuat workflow n8n baru sebagai draft (tidak aktif). Wajib name, nodes, connections. Tiap node berisi id, name, type, typeVersion, position [x,y], parameters. connections memakai nama node sumber sebagai key: {\"Webhook\":{\"main\":[[{\"node\":\"Set\",\"type\":\"main\",\"index\":0}]]}}. Jangan mengarang credential: pengguna memilihnya di n8n. Setelah dibuat, minta pengguna memeriksa, lalu aktifkan dengan set_n8n_workflow_status.",
            "inputSchema": {
                "type": "object",
                "required": ["name", "nodes", "connections"],
                "properties": {
                    "name": {"type": "string", "description": "Nama workflow"},
                    "nodes": {"type": "array", "description": "Daftar node n8n", "items": {"type": "object"}},
                    "connections": {"type": "object", "description": "Koneksi antar node"},
                    "settings": {"type": "object", "description": "Pengaturan workflow"}
                }
            }
        }),
        json!({
            "name": "update_n8n_workflow",
            "description": "Mengubah workflow n8n sebagai draft, tidak pernah mengaktifkan. Panggil get_n8n_workflow dulu, lalu kirim workflow_id, version_id, dan objek workflow berisi bagian yang diubah (name, nodes, connections, settings). Bagian yang tidak dikirim tetap. nodes dan connections diganti utuh, jadi kirim lengkap. settings digabung, null menghapus satu pengaturan. Workflow aktif ditolak jika versi n8n tidak terbukti bisa menyimpan draft.",
            "inputSchema": {
                "type": "object",
                "required": ["workflow_id", "workflow"],
                "properties": {
                    "workflow_id": {"type": "string", "description": "ID workflow"},
                    "version_id": {"type": "string", "description": "version_id dari get_n8n_workflow (wajib salah satu dengan updated_at)"},
                    "updated_at": {"type": "string", "description": "updated_at, jika version_id tidak ada"},
                    "workflow": {"type": "object", "description": "Bagian yang diubah: name, nodes, connections, settings"}
                }
            }
        }),
        json!({
            "name": "set_n8n_workflow_status",
            "description": "Mengaktifkan (menerbitkan draft terbaru, trigger mulai berjalan) atau menonaktifkan workflow n8n. Konfirmasi ke pengguna sebelum mengaktifkan.",
            "inputSchema": {
                "type": "object",
                "required": ["workflow_id", "active"],
                "properties": {
                    "workflow_id": {"type": "string", "description": "ID workflow"},
                    "active": {"type": "boolean", "description": "true untuk aktif, false untuk nonaktif"}
                }
            }
        }),
        json!({
            "name": "list_n8n_executions",
            "description": "Melihat riwayat eksekusi n8n. Secara default hanya status dan pesan error. Isi execution_id untuk satu eksekusi, dan include_details true hanya jika perlu data tiap node (bisa berisi data pribadi).",
            "inputSchema": {
                "type": "object",
                "required": [],
                "properties": {
                    "status": {"type": "string", "description": "canceled, crashed, error, new, running, success, unknown, waiting", "enum": ["canceled", "crashed", "error", "new", "running", "success", "unknown", "waiting"]},
                    "workflow_id": {"type": "string", "description": "Filter workflow"},
                    "limit": {"type": "integer", "description": "Jumlah per halaman", "minimum": 1, "maximum": 50},
                    "cursor": {"type": "string", "description": "next_cursor sebelumnya"},
                    "execution_id": {"type": ["string", "integer"], "description": "Ambil satu eksekusi"},
                    "include_details": {"type": "boolean", "description": "Sertakan data node (butuh execution_id)"}
                }
            }
        }),
        json!({
            "name": "retry_n8n_execution",
            "description": "Mengulang eksekusi n8n yang gagal. PERINGATAN: email, pesan, pembayaran, atau penulisan data yang sudah terjadi bisa terulang. Konfirmasi ke pengguna dulu.",
            "inputSchema": {
                "type": "object",
                "required": ["execution_id"],
                "properties": {
                    "execution_id": {"type": ["string", "integer"], "description": "ID eksekusi"},
                    "load_workflow": {"type": "boolean", "description": "true memakai workflow tersimpan terbaru, false memakai versi saat eksekusi"}
                }
            }
        }),
        json!({
            "name": "ask_ai_model",
            "description": "Mengirim pertanyaan ke model AI yang diatur pengguna di /dashboard (memakai API key dan kuotanya). Model itu tidak melihat percakapan ini, jadi sertakan konteks yang perlu di prompt.",
            "inputSchema": {
                "type": "object",
                "required": ["prompt"],
                "properties": {
                    "prompt": {"type": "string", "description": "Pertanyaan atau tugas (maks 32000 karakter)"},
                    "system": {"type": "string", "description": "Instruksi sistem (maks 4000 karakter)"},
                    "max_output_tokens": {"type": "integer", "description": "Batas output", "minimum": 1, "maximum": 8192}
                }
            }
        }),
        json!({
            "name": "summarize_url",
            "description": "Mengambil halaman web publik dan meringkasnya lewat penyedia AI pengguna, tanpa memenuhi konteks dengan isi halaman.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {"type": "string", "description": "URL halaman"},
                    "instructions": {"type": "string", "description": "Fokus atau bahasa ringkasan (maks 1000 karakter)"},
                    "max_output_tokens": {"type": "integer", "description": "Batas output", "minimum": 1, "maximum": 8192}
                }
            }
        }),
        json!({
            "name": "analyze_image_url",
            "description": "Mengunduh gambar publik (PNG, JPEG, GIF, WebP, maks 4 MB) dan menganalisisnya dengan model AI pengguna. Model harus mendukung gambar.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {"type": "string", "description": "URL gambar"},
                    "question": {"type": "string", "description": "Pertanyaan tentang gambar"},
                    "max_output_tokens": {"type": "integer", "description": "Batas output", "minimum": 1, "maximum": 8192}
                }
            }
        }),
    ]
}

pub const LIST_N8N_WORKFLOWS: PublicToolDoc = PublicToolDoc {
    name: "list_n8n_workflows",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Cari workflow di instance n8n milik Anda beserta status aktifnya.",
    params: &[
        ToolParamDoc {
            name: "name",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Filter nama",
        },
        ToolParamDoc {
            name: "active",
            param_type: "boolean",
            required: false,
            default_value: None,
            description: "Filter status aktif",
        },
        ToolParamDoc {
            name: "tags",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Nama tag, pisahkan dengan koma",
        },
        ToolParamDoc {
            name: "limit",
            param_type: "integer (1..50)",
            required: false,
            default_value: Some("20"),
            description: "Jumlah per halaman",
        },
        ToolParamDoc {
            name: "cursor",
            param_type: "string",
            required: false,
            default_value: None,
            description: "next_cursor dari panggilan sebelumnya",
        },
    ],
};

pub const GET_N8N_WORKFLOW: PublicToolDoc = PublicToolDoc {
    name: "get_n8n_workflow",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Baca node, koneksi, dan pengaturan satu workflow.",
    params: &[ToolParamDoc {
        name: "workflow_id",
        param_type: "string",
        required: true,
        default_value: None,
        description: "ID workflow",
    }],
};

pub const CREATE_N8N_WORKFLOW: PublicToolDoc = PublicToolDoc {
    name: "create_n8n_workflow",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Buat workflow baru. Disimpan sebagai draft dan tidak diaktifkan.",
    params: &[
        ToolParamDoc {
            name: "name",
            param_type: "string",
            required: true,
            default_value: None,
            description: "Nama workflow",
        },
        ToolParamDoc {
            name: "nodes",
            param_type: "array",
            required: true,
            default_value: None,
            description: "Daftar node n8n",
        },
        ToolParamDoc {
            name: "connections",
            param_type: "object",
            required: true,
            default_value: None,
            description: "Koneksi antar node",
        },
        ToolParamDoc {
            name: "settings",
            param_type: "object",
            required: false,
            default_value: Some("{\"executionOrder\":\"v1\"}"),
            description: "Pengaturan workflow",
        },
    ],
};

pub const UPDATE_N8N_WORKFLOW: PublicToolDoc = PublicToolDoc {
    name: "update_n8n_workflow",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Ubah workflow sebagai draft, menolak perubahan usang atau berisiko.",
    params: &[
        ToolParamDoc {
            name: "workflow_id",
            param_type: "string",
            required: true,
            default_value: None,
            description: "ID workflow",
        },
        ToolParamDoc {
            name: "version_id",
            param_type: "string",
            required: false,
            default_value: None,
            description: "version_id dari get_n8n_workflow (wajib salah satu dengan updated_at)",
        },
        ToolParamDoc {
            name: "updated_at",
            param_type: "string",
            required: false,
            default_value: None,
            description: "updated_at, jika version_id tidak ada",
        },
        ToolParamDoc {
            name: "workflow",
            param_type: "object",
            required: true,
            default_value: None,
            description: "Bagian yang diubah: name, nodes, connections, settings",
        },
    ],
};

pub const SET_N8N_WORKFLOW_STATUS: PublicToolDoc = PublicToolDoc {
    name: "set_n8n_workflow_status",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Terbitkan draft terbaru atau matikan workflow.",
    params: &[
        ToolParamDoc {
            name: "workflow_id",
            param_type: "string",
            required: true,
            default_value: None,
            description: "ID workflow",
        },
        ToolParamDoc {
            name: "active",
            param_type: "boolean",
            required: true,
            default_value: None,
            description: "true untuk aktif, false untuk nonaktif",
        },
    ],
};

pub const LIST_N8N_EXECUTIONS: PublicToolDoc = PublicToolDoc {
    name: "list_n8n_executions",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Status eksekusi dan pesan error, data node hanya jika diminta.",
    params: &[
        ToolParamDoc {
            name: "status",
            param_type: "string",
            required: false,
            default_value: None,
            description: "canceled, crashed, error, new, running, success, unknown, waiting",
        },
        ToolParamDoc {
            name: "workflow_id",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Filter workflow",
        },
        ToolParamDoc {
            name: "limit",
            param_type: "integer (1..50)",
            required: false,
            default_value: Some("10"),
            description: "Jumlah per halaman",
        },
        ToolParamDoc {
            name: "cursor",
            param_type: "string",
            required: false,
            default_value: None,
            description: "next_cursor sebelumnya",
        },
        ToolParamDoc {
            name: "execution_id",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Ambil satu eksekusi",
        },
        ToolParamDoc {
            name: "include_details",
            param_type: "boolean",
            required: false,
            default_value: Some("false"),
            description: "Sertakan data node (butuh execution_id)",
        },
    ],
};

pub const RETRY_N8N_EXECUTION: PublicToolDoc = PublicToolDoc {
    name: "retry_n8n_execution",
    category: "n8n (Private)",
    access: ToolAccess::Authenticated,
    description: "Ulangi eksekusi gagal. Efek samping bisa terjadi dua kali.",
    params: &[
        ToolParamDoc {
            name: "execution_id",
            param_type: "string",
            required: true,
            default_value: None,
            description: "ID eksekusi",
        },
        ToolParamDoc {
            name: "load_workflow",
            param_type: "boolean",
            required: false,
            default_value: Some("false"),
            description: "true memakai workflow tersimpan terbaru, false memakai versi saat eksekusi",
        },
    ],
};

pub const ASK_AI_MODEL: PublicToolDoc = PublicToolDoc {
    name: "ask_ai_model",
    category: "AI Provider (Private)",
    access: ToolAccess::Authenticated,
    description: "Kirim pertanyaan ke penyedia AI milik Anda, misalnya untuk pendapat kedua.",
    params: &[
        ToolParamDoc {
            name: "prompt",
            param_type: "string",
            required: true,
            default_value: None,
            description: "Pertanyaan atau tugas (maks 32000 karakter)",
        },
        ToolParamDoc {
            name: "system",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Instruksi sistem (maks 4000 karakter)",
        },
        ToolParamDoc {
            name: "max_output_tokens",
            param_type: "integer (1..8192)",
            required: false,
            default_value: Some("2048"),
            description: "Batas output",
        },
    ],
};

pub const SUMMARIZE_URL: PublicToolDoc = PublicToolDoc {
    name: "summarize_url",
    category: "AI Provider (Private)",
    access: ToolAccess::Authenticated,
    description: "Ringkas halaman panjang dengan penyedia AI Anda.",
    params: &[
        ToolParamDoc {
            name: "url",
            param_type: "string",
            required: true,
            default_value: None,
            description: "URL halaman",
        },
        ToolParamDoc {
            name: "instructions",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Fokus atau bahasa ringkasan (maks 1000 karakter)",
        },
        ToolParamDoc {
            name: "max_output_tokens",
            param_type: "integer (1..8192)",
            required: false,
            default_value: Some("2048"),
            description: "Batas output",
        },
    ],
};

pub const ANALYZE_IMAGE_URL: PublicToolDoc = PublicToolDoc {
    name: "analyze_image_url",
    category: "AI Provider (Private)",
    access: ToolAccess::Authenticated,
    description: "Jelaskan gambar atau baca teksnya dengan model yang mendukung gambar.",
    params: &[
        ToolParamDoc {
            name: "url",
            param_type: "string",
            required: true,
            default_value: None,
            description: "URL gambar",
        },
        ToolParamDoc {
            name: "question",
            param_type: "string",
            required: false,
            default_value: None,
            description: "Pertanyaan tentang gambar",
        },
        ToolParamDoc {
            name: "max_output_tokens",
            param_type: "integer (1..8192)",
            required: false,
            default_value: Some("2048"),
            description: "Batas output",
        },
    ],
};

/// Public page copy: English title, Indonesian title, English and Indonesian description.
pub fn page_copy(name: &str) -> Option<[&'static str; 4]> {
    Some(match name {
        "list_n8n_workflows" => [
            "List n8n Workflows",
            "Daftar Workflow n8n",
            "Search workflows on your own n8n instance with their active status.",
            "Cari workflow di instance n8n milik Anda beserta status aktifnya.",
        ],
        "get_n8n_workflow" => [
            "Read n8n Workflow",
            "Baca Workflow n8n",
            "Read nodes, connections and settings of one workflow.",
            "Baca node, koneksi, dan pengaturan satu workflow.",
        ],
        "create_n8n_workflow" => [
            "Create n8n Draft",
            "Buat Draft Workflow n8n",
            "Create a new workflow. It is saved as a draft and never activated.",
            "Buat workflow baru. Disimpan sebagai draft dan tidak diaktifkan.",
        ],
        "update_n8n_workflow" => [
            "Update n8n Draft",
            "Ubah Draft Workflow n8n",
            "Edit a workflow as a draft, refusing stale or unsafe updates.",
            "Ubah workflow sebagai draft, menolak perubahan usang atau berisiko.",
        ],
        "set_n8n_workflow_status" => [
            "Activate or Deactivate Workflow",
            "Aktifkan atau Nonaktifkan Workflow",
            "Publish the latest draft or turn a workflow off.",
            "Terbitkan draft terbaru atau matikan workflow.",
        ],
        "list_n8n_executions" => [
            "n8n Execution History",
            "Riwayat Eksekusi n8n",
            "Execution status and error messages, with node data only on request.",
            "Status eksekusi dan pesan error, data node hanya jika diminta.",
        ],
        "retry_n8n_execution" => [
            "Retry Failed Execution",
            "Ulangi Eksekusi Gagal",
            "Retry a failed execution. Side effects can happen twice.",
            "Ulangi eksekusi gagal. Efek samping bisa terjadi dua kali.",
        ],
        "ask_ai_model" => [
            "Ask Your AI Model",
            "Tanya Model AI Pilihan",
            "Send a question to your own AI provider, for example for a second opinion.",
            "Kirim pertanyaan ke penyedia AI milik Anda, misalnya untuk pendapat kedua.",
        ],
        "summarize_url" => [
            "Summarize Web Page",
            "Ringkas Halaman Web",
            "Summarize a long page with your AI provider.",
            "Ringkas halaman panjang dengan penyedia AI Anda.",
        ],
        "analyze_image_url" => [
            "Analyze Image",
            "Analisis Gambar",
            "Describe an image or read its text with a vision-capable model.",
            "Jelaskan gambar atau baca teksnya dengan model yang mendukung gambar.",
        ],
        _ => return None,
    })
}
