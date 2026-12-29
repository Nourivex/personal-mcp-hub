//! The user's own n8n instance through its public API (`/api/v1`).

use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use reqwest::{Method, StatusCode};
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;
use url::Url;

use crate::services::automation_config::{n8n_target, secret_header};
use crate::services::security::{FetchError, FetchRequest, SafeFetcher};
use crate::services::vault::UserIntegrationConfig;
use crate::tools::ToolCallResult;

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
const MAX_REQUEST: usize = 1024 * 1024;
const MAX_NODES: usize = 200;
const MAX_WORKFLOW_OUTPUT: usize = 300_000;
const MAX_DETAIL_OUTPUT: usize = 20_000;
/// Failed executions in a list that get their error message looked up.
const MAX_ERROR_LOOKUPS: usize = 5;
/// Bounds the memory held by n8n responses at once.
static SLOTS: Semaphore = Semaphore::const_new(4);

const BODY_SHAPE: &str = "Bentuk yang diterima: name (string), nodes (array berisi id, name, type, typeVersion, position [x,y], parameters), connections (object dengan key nama node sumber, contoh {\"Webhook\":{\"main\":[[{\"node\":\"Set\",\"type\":\"main\",\"index\":0}]]}}), settings (object, contoh {\"executionOrder\":\"v1\"}).";

struct Client<'a> {
    fetcher: &'a SafeFetcher,
    /// Instance root, without trailing slash.
    root: String,
    key: &'a str,
}

enum ApiError {
    Status(StatusCode, String),
    Transport(String),
}

impl ApiError {
    fn explain(&self) -> String {
        match self {
            Self::Transport(e) => e.clone(),
            Self::Status(status, message) => {
                let hint = match status.as_u16() {
                    401 => {
                        "API key n8n ditolak. Buat key baru di n8n lalu simpan ulang di /dashboard."
                    }
                    403 => {
                        "n8n menolak izin. Periksa scope API key (workflow:list, read, create, update, activate, deactivate, execution:list, read, retry)."
                    }
                    404 => {
                        "Tidak ditemukan. Periksa ID, URL instance, dan pastikan API publik n8n aktif (tidak tersedia di free trial)."
                    }
                    429 => "n8n membatasi permintaan. Tunggu sebentar lalu coba lagi.",
                    300..=399 => {
                        "n8n mengalihkan permintaan dan redirect tidak diikuti. Isi URL instance final di /dashboard."
                    }
                    400 | 409 | 422 => "n8n menolak isi permintaan.",
                    500..=599 => "n8n mengalami kesalahan.",
                    _ => "Permintaan ke n8n gagal.",
                };
                if message.is_empty() {
                    format!("{hint} (HTTP {})", status.as_u16())
                } else {
                    format!("{hint} (HTTP {}) Pesan n8n: {message}", status.as_u16())
                }
            }
        }
    }

    /// A rejected body also gets the shape n8n expects, so the model can fix it.
    fn explain_write(&self) -> String {
        match self {
            Self::Status(s, _) if matches!(s.as_u16(), 400 | 422) => {
                format!("{} {BODY_SHAPE}", self.explain())
            }
            _ => self.explain(),
        }
    }

    fn is_missing_route(&self) -> bool {
        matches!(self, Self::Status(s, _) if matches!(s.as_u16(), 404 | 405))
    }
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}...[dipotong]", &s[..i]),
        None => s.to_string(),
    }
}

impl<'a> Client<'a> {
    fn new(fetcher: &'a SafeFetcher, cfg: &'a UserIntegrationConfig) -> Result<Self, String> {
        let Some((url, key)) = n8n_target(cfg) else {
            return Err("n8n API belum siap. Isi URL instance dan API key di /dashboard. Jika URL instance berubah, API key wajib dimasukkan ulang.".to_string());
        };
        if url.scheme() != "https" && !fetcher.allows_plain_http() {
            return Err(
                "URL instance n8n wajib https agar API key tidak terkirim tanpa enkripsi."
                    .to_string(),
            );
        }
        Ok(Self {
            fetcher,
            root: url.as_str().trim_end_matches('/').to_string(),
            key,
        })
    }

    fn url(&self, segments: &[&str], query: &[(&str, String)]) -> Result<Url, ApiError> {
        let bad = || ApiError::Transport("URL instance n8n tidak valid.".to_string());
        let mut url = Url::parse(&self.root).map_err(|_| bad())?;
        url.path_segments_mut()
            .map_err(|()| bad())?
            .pop_if_empty()
            .extend(["api", "v1"])
            .extend(segments);
        if !query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
        }
        Ok(url)
    }

    /// One request, never retried and never redirected.
    async fn raw(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<(StatusCode, Vec<u8>), ApiError> {
        let transport = |e: FetchError| ApiError::Transport(e.to_string());
        let mut request = FetchRequest::get(url.as_str()).header("accept", "application/json");
        request.method = method;
        request.timeout = TIMEOUT;
        request.max_redirects = 0;
        request.max_body = MAX_RESPONSE;
        request.headers.insert(
            HeaderName::from_static("x-n8n-api-key"),
            secret_header(self.key).map_err(ApiError::Transport)?,
        );
        if let Some(body) = body {
            let bytes = body.to_string().into_bytes();
            if bytes.len() > MAX_REQUEST {
                return Err(ApiError::Transport(
                    "Workflow melebihi batas 1 MB.".to_string(),
                ));
            }
            request.body = Some(bytes);
            request
                .headers
                .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }
        let response = self.fetcher.fetch(request).await.map_err(transport)?;
        let status = response.status;
        match response.body {
            Ok(bytes) => Ok((status, bytes)),
            Err(e) if status.is_success() => Err(transport(e)),
            Err(_) => Ok((status, Vec::new())),
        }
    }

    async fn call(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        let (status, bytes) = self.raw(method, self.url(segments, query)?, body).await?;
        if !status.is_success() {
            let message = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|v| v["message"].as_str().map(str::to_string))
                .unwrap_or_default();
            let message = clip(&message.replace(self.key, "[disembunyikan]"), 500);
            return Err(ApiError::Status(status, message));
        }
        serde_json::from_slice(&bytes).map_err(|_| {
            ApiError::Transport(
                "Respons n8n bukan JSON. Periksa URL instance di /dashboard.".to_string(),
            )
        })
    }

    async fn get(&self, segments: &[&str], query: &[(&str, String)]) -> Result<Value, ApiError> {
        self.call(Method::GET, segments, query, None).await
    }

    async fn workflow(&self, id: &str) -> Result<Value, ApiError> {
        self.get(
            &["workflows", id],
            &[("excludePinnedData", "true".to_string())],
        )
        .await
    }

    /// Whether this instance documents `publishIfActive` in its own API description.
    /// Older versions publish an update to a live workflow immediately.
    async fn supports_draft_updates(&self) -> bool {
        let Ok(url) = self.url(&["openapi.yml"], &[]) else {
            return false;
        };
        let Ok((status, bytes)) = self.raw(Method::GET, url, None).await else {
            return false;
        };
        status.is_success()
            && String::from_utf8_lossy(&bytes)
                .lines()
                .any(|line| line.trim().trim_start_matches("- ") == "name: publishIfActive")
    }

    fn editor_url(&self, id: &str) -> String {
        format!("{}/workflow/{id}", self.root)
    }
}

pub(crate) async fn ping(fetcher: &SafeFetcher, cfg: &UserIntegrationConfig) -> Result<(), String> {
    Client::new(fetcher, cfg)?
        .get(&["workflows"], &[("limit", "1".to_string())])
        .await
        .map(drop)
        .map_err(|e| e.explain())
}

fn string_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn limit_arg(args: &Value, default: u64, max: u64) -> String {
    args.get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(default)
        .clamp(1, max)
        .to_string()
}

/// IDs go into the request path, so only plain identifiers pass.
fn id_arg(args: &Value, name: &str) -> Result<String, String> {
    let raw = match args.get(name) {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.trim().to_string(),
        _ => String::new(),
    };
    let valid = !raw.is_empty()
        && raw.len() <= 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if valid {
        Ok(raw)
    } else {
        Err(format!(
            "Validasi gagal: {name} wajib diisi dengan ID dari n8n."
        ))
    }
}

/// `activeVersionId` is current, `active` is deprecated. Unknown counts as live.
fn may_be_live(workflow: &Value) -> bool {
    match (workflow.get("activeVersionId"), workflow.get("active")) {
        (None, None) => true,
        (version, active) => {
            version.is_some_and(|v| !v.is_null()) || active == Some(&Value::Bool(true))
        }
    }
}

/// Read-only node fields are dropped and credentials reduced to their references.
fn clean_node(node: &Value) -> Value {
    let Some(source) = node.as_object() else {
        return node.clone();
    };
    let mut out = source.clone();
    out.remove("createdAt");
    out.remove("updatedAt");
    if let Some(Value::Object(credentials)) = source.get("credentials") {
        let references = credentials
            .iter()
            .map(|(kind, c)| {
                let reference: Map<String, Value> = ["id", "name"]
                    .iter()
                    .filter_map(|k| c.get(k).map(|v| (k.to_string(), v.clone())))
                    .collect();
                (kind.clone(), Value::Object(reference))
            })
            .collect();
        out.insert("credentials".to_string(), Value::Object(references));
    }
    Value::Object(out)
}

/// `binaryMode` and `engineType` are managed by n8n and ignored or refused on write.
fn clean_settings(settings: Option<&Value>) -> Map<String, Value> {
    let mut out = settings
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    out.remove("binaryMode");
    out.remove("engineType");
    out
}

/// Only the fields create and update accept.
fn editable(workflow: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(name) = workflow.get("name").filter(|v| v.is_string()) {
        out.insert("name".into(), name.clone());
    }
    if let Some(nodes) = workflow.get("nodes").and_then(Value::as_array) {
        out.insert("nodes".into(), nodes.iter().map(clean_node).collect());
    }
    if let Some(connections) = workflow.get("connections").filter(|v| v.is_object()) {
        out.insert("connections".into(), connections.clone());
    }
    if workflow.get("settings").is_some_and(Value::is_object) {
        out.insert(
            "settings".into(),
            Value::Object(clean_settings(workflow.get("settings"))),
        );
    }
    if let Some(groups) = workflow
        .get("nodeGroups")
        .and_then(Value::as_array)
        .filter(|g| !g.is_empty())
    {
        out.insert("nodeGroups".into(), Value::Array(groups.clone()));
    }
    out
}

fn check_nodes(body: &Map<String, Value>) -> Result<(), String> {
    let nodes = body.get("nodes").and_then(Value::as_array);
    if nodes.is_some_and(|n| n.len() > MAX_NODES) {
        return Err(format!(
            "Validasi gagal: maksimal {MAX_NODES} node per workflow."
        ));
    }
    Ok(())
}

/// Node names whose credentials the user still has to choose or check in n8n.
fn credential_note(body: &Map<String, Value>) -> &'static str {
    let used = body
        .get("nodes")
        .and_then(Value::as_array)
        .is_some_and(|nodes| nodes.iter().any(|n| n.get("credentials").is_some()));
    if used {
        "Periksa credential tiap node di editor n8n."
    } else {
        "Jika ada node yang butuh login atau API key, minta pengguna memilih credential di editor n8n."
    }
}

fn summary(w: &Value) -> Value {
    let live = may_be_live(w);
    let active_version = w.get("activeVersionId").and_then(Value::as_str);
    json!({
        "id": w["id"],
        "name": w["name"],
        "active": live,
        "has_unpublished_changes": active_version.is_some_and(|a| w["versionId"].as_str() != Some(a)),
        "version_id": w["versionId"],
        "updated_at": w["updatedAt"],
        "archived": w["isArchived"],
        "node_count": w["nodes"].as_array().map(Vec::len),
        "tags": w["tags"].as_array().map(|t| t.iter().map(|t| t["name"].clone()).collect::<Vec<_>>()),
    })
}

async fn list_workflows(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let mut query = vec![
        ("limit", limit_arg(args, 20, 50)),
        ("excludePinnedData", "true".to_string()),
    ];
    for (arg, param) in [("name", "name"), ("tags", "tags"), ("cursor", "cursor")] {
        if let Some(value) = string_arg(args, arg) {
            query.push((param, value.to_string()));
        }
    }
    if let Some(active) = args.get("active").and_then(Value::as_bool) {
        query.push(("active", active.to_string()));
    }
    let page = client
        .get(&["workflows"], &query)
        .await
        .map_err(|e| e.explain())?;
    let items: Vec<Value> = page["data"]
        .as_array()
        .map(|d| d.iter().map(summary).collect())
        .unwrap_or_default();
    Ok(json!({ "workflows": items, "next_cursor": page["nextCursor"] }))
}

async fn get_workflow(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let id = id_arg(args, "workflow_id")?;
    let current = client.workflow(&id).await.map_err(|e| e.explain())?;
    let body = editable(&current);
    let mut out = summary(&current);
    out["active_version_id"] = current["activeVersionId"].clone();
    out["editor_url"] = json!(client.editor_url(&id));
    if Value::Object(body.clone()).to_string().len() > MAX_WORKFLOW_OUTPUT {
        out["nodes"] = current["nodes"]
            .as_array()
            .map(|n| {
                n.iter()
                    .map(|n| json!({"name": n["name"], "type": n["type"]}))
                    .collect()
            })
            .unwrap_or(Value::Null);
        out["note"] =
            json!("Workflow terlalu besar untuk ditampilkan utuh, ubah lewat editor n8n.");
    } else {
        out["workflow"] = Value::Object(body);
        out["note"] = json!(
            "Untuk mengubah, panggil update_n8n_workflow dengan workflow_id, version_id di atas, dan bagian workflow yang diubah."
        );
    }
    Ok(out)
}

async fn create_workflow(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let source = args
        .get("workflow")
        .filter(|w| w.is_object())
        .unwrap_or(args);
    let mut body = editable(source);
    body.remove("nodeGroups");
    if let Some(groups) = source.get("nodeGroups").filter(|g| g.is_array()) {
        body.insert("nodeGroups".into(), groups.clone());
    }
    body.entry("settings")
        .or_insert_with(|| json!({"executionOrder": "v1"}));
    let missing: Vec<&str> = ["name", "nodes", "connections"]
        .into_iter()
        .filter(|k| !body.contains_key(*k))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "Validasi gagal: {} wajib diisi. {BODY_SHAPE}",
            missing.join(", ")
        ));
    }
    check_nodes(&body)?;
    let note = credential_note(&body);
    let created = client
        .call(
            Method::POST,
            &["workflows"],
            &[],
            Some(&Value::Object(body)),
        )
        .await
        .map_err(|e| match e {
            ApiError::Transport(t) => format!(
                "{t} Workflow mungkin sudah dibuat, cek list_n8n_workflows sebelum mengulang."
            ),
            status => status.explain_write(),
        })?;
    let id = created["id"].as_str().unwrap_or_default();
    Ok(json!({
        "id": id,
        "name": created["name"],
        "version_id": created["versionId"],
        "status": "draft",
        "editor_url": client.editor_url(id),
        "next_step": format!("Tersimpan sebagai draft, belum aktif. {note} Uji di n8n, lalu aktifkan dengan set_n8n_workflow_status jika pengguna setuju."),
    }))
}

async fn update_workflow(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let id = id_arg(args, "workflow_id")?;
    let version_id = string_arg(args, "version_id");
    let updated_at = string_arg(args, "updated_at");
    if version_id.is_none() && updated_at.is_none() {
        return Err(
            "Validasi gagal: sertakan version_id (atau updated_at) dari get_n8n_workflow."
                .to_string(),
        );
    }
    let source = args
        .get("workflow")
        .filter(|w| w.is_object())
        .unwrap_or(args);
    let mut changes = editable(source);
    if changes.is_empty() {
        return Err(format!(
            "Validasi gagal: tidak ada perubahan. Isi workflow dengan name, nodes, connections, atau settings. {BODY_SHAPE}"
        ));
    }

    let current = client.workflow(&id).await.map_err(|e| e.explain())?;
    if current["isArchived"] == Value::Bool(true) {
        return Err("Workflow ini diarsipkan, pulihkan dulu di n8n.".to_string());
    }
    let (read, now) = match version_id {
        Some(v) => (v, current["versionId"].as_str()),
        None => (
            updated_at.unwrap_or_default(),
            current["updatedAt"].as_str(),
        ),
    };
    if now != Some(read) {
        return Err("Workflow sudah berubah sejak dibaca (atau versi tidak cocok). Panggil get_n8n_workflow lagi, terapkan ulang perubahan, lalu coba update.".to_string());
    }

    let live = may_be_live(&current);
    let draft_updates = client.supports_draft_updates().await;
    if live && !draft_updates {
        return Err("Workflow ini aktif dan versi n8n ini tidak terbukti bisa menyimpan draft (publishIfActive), jadi perubahan bisa langsung tayang. Nonaktifkan dulu dengan set_n8n_workflow_status (active: false), baca ulang, ubah, lalu aktifkan lagi.".to_string());
    }

    let mut body = editable(&current);
    body.entry("settings").or_insert_with(|| json!({}));
    body.entry("connections").or_insert_with(|| json!({}));
    if let Some(Value::Object(new_settings)) = changes.remove("settings") {
        // A null value removes that setting, anything unmentioned stays.
        let mut merged = clean_settings(body.get("settings"));
        for (key, value) in new_settings {
            if value.is_null() {
                merged.remove(&key);
            } else {
                merged.insert(key, value);
            }
        }
        body.insert("settings".into(), Value::Object(merged));
    }
    if let Some(Value::Array(nodes)) = changes.get_mut("nodes") {
        keep_credentials(nodes, current["nodes"].as_array());
        // Groups point at node IDs, so drop members that no longer exist.
        if let Some(Value::Array(groups)) = body.get_mut("nodeGroups") {
            let ids: Vec<&Value> = nodes.iter().filter_map(|n| n.get("id")).collect();
            for group in groups.iter_mut() {
                if let Some(Value::Array(members)) = group.get_mut("nodeIds") {
                    members.retain(|m| ids.contains(&m));
                }
            }
            groups.retain(|g| g["nodeIds"].as_array().is_none_or(|m| !m.is_empty()));
        }
    }
    body.extend(changes);
    check_nodes(&body)?;
    let note = credential_note(&body);

    let query: &[(&str, String)] = if draft_updates {
        &[("publishIfActive", "false".to_string())]
    } else {
        &[]
    };
    let saved = client
        .call(
            Method::PUT,
            &["workflows", &id],
            query,
            Some(&Value::Object(body)),
        )
        .await
        .map_err(|e| match e {
            ApiError::Transport(t) => {
                format!(
                    "{t} Perubahan mungkin sudah tersimpan, cek get_n8n_workflow sebelum mengulang."
                )
            }
            status => status.explain_write(),
        })?;
    let republished = live && saved["activeVersionId"] != current["activeVersionId"];
    let next = if republished {
        "PERINGATAN: versi aktif berubah, kemungkinan perubahan sudah tayang. Periksa di n8n."
    } else if live {
        "Tersimpan sebagai draft. Versi aktif lama masih berjalan. Panggil set_n8n_workflow_status (active: true) untuk menerbitkan draft ini jika pengguna setuju."
    } else {
        "Tersimpan sebagai draft. Aktifkan dengan set_n8n_workflow_status jika pengguna setuju."
    };
    Ok(json!({
        "id": id,
        "version_id": saved["versionId"],
        "updated_at": saved["updatedAt"],
        "editor_url": client.editor_url(&id),
        "next_step": format!("{next} {note}"),
    }))
}

/// A node sent without `credentials` keeps the ones the user chose in n8n.
fn keep_credentials(nodes: &mut [Value], current: Option<&Vec<Value>>) {
    let Some(current) = current else {
        return;
    };
    for node in nodes {
        let old = current.iter().find(|o| {
            let same = |k: &str| !node[k].is_null() && node[k] == o[k];
            (same("id") || same("name")) && node["type"] == o["type"]
        });
        if let (Some(object), Some(credentials)) =
            (node.as_object_mut(), old.and_then(|o| o.get("credentials")))
        {
            object.entry("credentials").or_insert_with(|| {
                clean_node(&json!({ "credentials": credentials }))["credentials"].clone()
            });
        }
    }
}

async fn set_status(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let id = id_arg(args, "workflow_id")?;
    let Some(active) = args.get("active").and_then(Value::as_bool) else {
        return Err("Validasi gagal: active wajib true atau false.".to_string());
    };
    let (current, legacy) = if active {
        ("publish", "activate")
    } else {
        ("unpublish", "deactivate")
    };
    let empty = json!({});
    let mut result = client
        .call(
            Method::POST,
            &["workflows", &id, current],
            &[],
            Some(&empty),
        )
        .await;
    if result.as_ref().is_err_and(ApiError::is_missing_route) {
        result = client
            .call(Method::POST, &["workflows", &id, legacy], &[], Some(&empty))
            .await;
    }
    let workflow = result.map_err(|e| e.explain())?;
    Ok(json!({
        "id": id,
        "active": active,
        "version_id": workflow["versionId"],
        "active_version_id": workflow["activeVersionId"],
        "note": if active {
            "Draft terbaru sekarang tayang dan trigger berjalan."
        } else {
            "Workflow nonaktif, trigger tidak berjalan."
        },
    }))
}

fn execution_summary(e: &Value) -> Value {
    json!({
        "id": e["id"],
        "status": e["status"],
        "workflow_id": e["workflowId"],
        "mode": e["mode"],
        "started_at": e["startedAt"],
        "stopped_at": e["stoppedAt"],
        "retry_of": e["retryOf"],
    })
}

fn error_of(execution: &Value) -> Value {
    let result = &execution["data"]["resultData"];
    let error = &result["error"];
    let Some(message) = error["message"].as_str() else {
        return Value::Null;
    };
    json!({
        "message": clip(message, 1000),
        "node": error["node"]["name"].as_str().or(result["lastNodeExecuted"].as_str()),
    })
}

/// Per node status and the first few output items. Binary data is never copied.
fn node_details(execution: &Value) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    let mut used = 0;
    let Some(run_data) = execution["data"]["resultData"]["runData"].as_object() else {
        return (out, false);
    };
    for (node, runs) in run_data {
        let Some(run) = runs.as_array().and_then(|r| r.last()) else {
            continue;
        };
        let items: Vec<&Value> = run["data"]["main"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .collect();
        let sample: Vec<String> = items
            .iter()
            .take(3)
            .map(|i| clip(&i["json"].to_string(), 1000))
            .collect();
        let entry = json!({
            "node": node,
            "status": run["executionStatus"],
            "time_ms": run["executionTime"],
            "error": run["error"]["message"].as_str().map(|m| clip(m, 500)),
            "item_count": items.len(),
            "sample": sample,
        });
        used += entry.to_string().len();
        if used > MAX_DETAIL_OUTPUT {
            return (out, true);
        }
        out.push(entry);
    }
    (out, false)
}

async fn list_executions(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let with_data = [("includeData", "true".to_string())];
    if args.get("execution_id").is_some_and(|v| !v.is_null()) {
        let id = id_arg(args, "execution_id")?;
        let execution = client
            .get(&["executions", &id], &with_data)
            .await
            .map_err(|e| e.explain())?;
        let mut out = execution_summary(&execution);
        out["error"] = error_of(&execution);
        if args["include_details"] == Value::Bool(true) {
            let (nodes, truncated) = node_details(&execution);
            out["nodes"] = Value::Array(nodes);
            out["details_truncated"] = json!(truncated);
        }
        return Ok(out);
    }

    let mut query = vec![("limit", limit_arg(args, 10, 50))];
    if let Some(status) = string_arg(args, "status") {
        const STATUSES: [&str; 8] = [
            "canceled", "crashed", "error", "new", "running", "success", "unknown", "waiting",
        ];
        if !STATUSES.contains(&status) {
            return Err(format!(
                "Validasi gagal: status harus salah satu dari {}.",
                STATUSES.join(", ")
            ));
        }
        query.push(("status", status.to_string()));
    }
    if args.get("workflow_id").is_some_and(|v| !v.is_null()) {
        query.push(("workflowId", id_arg(args, "workflow_id")?));
    }
    if let Some(cursor) = string_arg(args, "cursor") {
        query.push(("cursor", cursor.to_string()));
    }
    let page = client
        .get(&["executions"], &query)
        .await
        .map_err(|e| e.explain())?;

    let mut lookups = 0;
    let mut items = Vec::new();
    for execution in page["data"].as_array().into_iter().flatten() {
        let mut item = execution_summary(execution);
        let failed = matches!(execution["status"].as_str(), Some("error" | "crashed"));
        if failed && lookups < MAX_ERROR_LOOKUPS {
            lookups += 1;
            let id = id_arg(execution, "id")?;
            item["error"] = match client.get(&["executions", &id], &with_data).await {
                Ok(full) => error_of(&full),
                Err(_) => json!("Pesan error tidak bisa dibaca."),
            };
        }
        items.push(item);
    }
    Ok(json!({ "executions": items, "next_cursor": page["nextCursor"] }))
}

async fn retry_execution(client: &Client<'_>, args: &Value) -> Result<Value, String> {
    let id = id_arg(args, "execution_id")?;
    let load_workflow = args["load_workflow"] == Value::Bool(true);
    let body = json!({ "loadWorkflow": load_workflow });
    let execution = client
        .call(
            Method::POST,
            &["executions", &id, "retry"],
            &[],
            Some(&body),
        )
        .await
        .map_err(|e| match e {
            ApiError::Transport(t) => format!(
                "{t} Eksekusi mungkin sudah berjalan, cek list_n8n_executions sebelum mengulang."
            ),
            status => status.explain(),
        })?;
    let mut out = execution_summary(&execution);
    out["warning"] = json!(
        "Eksekusi diulang. Efek samping seperti email, pesan, atau penulisan data bisa terjadi dua kali."
    );
    Ok(out)
}

pub(crate) async fn call(
    fetcher: &SafeFetcher,
    cfg: &UserIntegrationConfig,
    name: &str,
    args: &Value,
) -> ToolCallResult {
    let client = match Client::new(fetcher, cfg) {
        Ok(client) => client,
        Err(e) => return ToolCallResult::error(e),
    };
    let Ok(_slot) = SLOTS.acquire().await else {
        return ToolCallResult::error("Hub sedang sibuk, coba lagi.");
    };
    let result = match name {
        "list_n8n_workflows" => list_workflows(&client, args).await,
        "get_n8n_workflow" => get_workflow(&client, args).await,
        "create_n8n_workflow" => create_workflow(&client, args).await,
        "update_n8n_workflow" => update_workflow(&client, args).await,
        "set_n8n_workflow_status" => set_status(&client, args).await,
        "list_n8n_executions" => list_executions(&client, args).await,
        "retry_n8n_execution" => retry_execution(&client, args).await,
        _ => Err("Tool n8n tidak dikenal.".to_string()),
    };
    match result {
        Ok(value) => ToolCallResult::text(value.to_string()),
        Err(e) => ToolCallResult::error(e),
    }
}
