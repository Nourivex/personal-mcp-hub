import type { EnvConfig } from './config/env.js';
import { escapeHtmlAttr } from './oauth.js';
import { getUsageSummary, MCP_TOOL_CATALOG } from './services/publicCatalog.js';

export function renderPublicHomePage(env: EnvConfig): string {
  const baseUrl = env.PUBLIC_BASE_URL;
  const usage = getUsageSummary();

  const geminiCliConfig = JSON.stringify(
    {
      mcpServers: {
        'personal-mcp-hub': {
          httpUrl: `${baseUrl}/mcp`,
        },
      },
    },
    null,
    2,
  );

  const claudeCodeCmd = `claude mcp add --transport http personal-mcp-hub ${baseUrl}/mcp`;

  const cursorConfig = JSON.stringify(
    {
      mcpServers: {
        'personal-mcp-hub': {
          url: `${baseUrl}/mcp`,
        },
      },
    },
    null,
    2,
  );

  const toolsHtml = MCP_TOOL_CATALOG.map((tool) => {
    const badge =
      tool.access === 'public'
        ? '<span class="badge badge-ok">Public</span>'
        : '<span class="badge badge-auth">Bearer Token</span>';

    const paramsHtml =
      tool.params.length === 0
        ? '<span style="color:var(--dim);font-size:12px;">Tanpa parameter</span>'
        : `<table class="param-table">
            <thead><tr><th>Parameter</th><th>Tipe</th><th>Wajib</th><th>Default</th><th>Deskripsi</th></tr></thead>
            <tbody>
              ${tool.params
                .map(
                  (p) => `<tr>
                    <td class="mono">${escapeHtmlAttr(p.name)}</td>
                    <td class="mono" style="color:#38BDF8;">${escapeHtmlAttr(p.type)}</td>
                    <td>${p.required ? 'Ya' : 'Tidak'}</td>
                    <td class="mono" style="color:var(--muted);">${escapeHtmlAttr(p.defaultValue ?? '-')}</td>
                    <td style="color:var(--muted);">${escapeHtmlAttr(p.description)}</td>
                  </tr>`,
                )
                .join('')}
            </tbody>
          </table>`;

    return `<div class="tool-card">
      <div class="tool-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
          <span class="mono" style="font-size:14px;font-weight:600;color:#FAFAFA;">${escapeHtmlAttr(tool.name)}</span>
          <span class="pill">${escapeHtmlAttr(tool.category)}</span>
          ${badge}
        </div>
      </div>
      <p style="margin:6px 0 10px;color:var(--muted);font-size:13px;">${escapeHtmlAttr(tool.description)}</p>
      ${paramsHtml}
    </div>`;
  }).join('');

  return `<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Personal MCP Hub — Public MCP Gateway</title>
  <link rel="icon" href="/favicon.ico" />
  <link rel="apple-touch-icon" href="/icon.png" />
  <style>
    :root {
      --bg: #09090B;
      --surface: #111113;
      --surface-2: #18181B;
      --border: #27272A;
      --text: #FAFAFA;
      --muted: #A1A1AA;
      --dim: #71717A;
      --ok: #10B981;
      --mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
      --sans: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
    }
    * { box-sizing: border-box; }
    body { margin: 0; background: var(--bg); color: var(--text); font-family: var(--sans); font-size: 14px; line-height: 1.5; }
    .container { max-width: 1100px; margin: 0 auto; padding: 24px 18px 56px; }
    .topbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 14px 18px; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; margin-bottom: 20px; }
    .brand { display: flex; align-items: center; gap: 12px; }
    .btn { display: inline-flex; align-items: center; gap: 6px; padding: 7px 13px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 12.5px; font-weight: 500; text-decoration: none; cursor: pointer; }
    .btn:hover { background: #27272A; }
    .btn-primary { background: #FAFAFA; color: #09090B; border-color: #E4E4E7; font-weight: 600; }
    .btn-primary:hover { background: #E4E4E7; }
    .grid { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: 14px; margin-bottom: 20px; }
    .col-4 { grid-column: span 4; }
    .col-6 { grid-column: span 6; }
    .col-12 { grid-column: span 12; }
    @media (max-width: 900px) { .col-4, .col-6 { grid-column: span 12; } }
    .card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px 18px; }
    .card h2 { margin: 0 0 10px; font-size: 15px; color: var(--text); }
    .mono { font-family: var(--mono); }
    .pill { display: inline-flex; align-items: center; gap: 6px; padding: 2px 8px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface-2); font-size: 11px; font-family: var(--mono); color: var(--muted); }
    .badge { display: inline-flex; align-items: center; padding: 2px 8px; border-radius: 6px; font-size: 11px; font-family: var(--mono); font-weight: 600; }
    .badge-ok { color: #34D399; background: rgba(16, 185, 129, 0.1); border: 1px solid rgba(16, 185, 129, 0.3); }
    .badge-auth { color: #FBBF24; background: rgba(245, 158, 11, 0.1); border: 1px solid rgba(245, 158, 11, 0.3); }
    .code-box { margin: 8px 0 0; padding: 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg); font-family: var(--mono); font-size: 12px; color: #E4E4E7; overflow-x: auto; white-space: pre; }
    .tool-card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px; margin-bottom: 12px; }
    .param-table { width: 100%; border-collapse: collapse; font-size: 12px; margin-top: 6px; }
    .param-table th { text-align: left; font-size: 11px; color: var(--dim); padding: 6px 8px; border-bottom: 1px solid var(--border); text-transform: uppercase; }
    .param-table td { padding: 6px 8px; border-bottom: 1px solid #1C1C1F; vertical-align: top; }
    .param-table tr:last-child td { border-bottom: none; }
    .input-row { display: flex; gap: 8px; align-items: center; margin-top: 6px; }
    .input-mono { width: 100%; padding: 8px 10px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg); color: #38BDF8; font-family: var(--mono); font-size: 12px; }
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div class="brand">
        <img src="/icon.png" alt="Personal MCP Hub" width="40" height="40" style="border-radius:10px;border:1px solid var(--border);" />
        <div>
          <div style="font-size:16px;font-weight:700;">Personal MCP Hub</div>
          <div style="font-size:12px;color:var(--muted);">Public Model Context Protocol Gateway &bull; Zero-Friction Access</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <span class="badge badge-ok">Online &bull; /health OK</span>
        <span class="pill">Rate Limit: ${env.MCP_RATE_LIMIT_MAX} req / ${Math.round(env.MCP_RATE_LIMIT_WINDOW_MS / 1000)}s</span>
        <a href="/health" class="btn">Health JSON</a>
        <a href="/dashboard" class="btn btn-primary">Dashboard</a>
      </div>
    </header>

    <section class="grid">
      <div class="card col-6">
        <h2>Public MCP Endpoints (Tanpa Login)</h2>
        <p style="margin:0 0 10px;color:var(--muted);font-size:13px;">
          Hubungkan langsung ke Gemini CLI, Claude Code, atau Cursor tanpa token. Header <span class="mono">Authorization: Bearer &lt;token&gt;</span> bersifat opsional untuk akses tools privat.
        </p>
        <div style="font-size:11px;color:var(--dim);margin-top:8px;">Streamable HTTP (Recommended)</div>
        <div class="input-row">
          <input id="ep-http" class="input-mono" type="text" readonly value="${escapeHtmlAttr(`${baseUrl}/mcp`)}" />
          <button type="button" class="btn" onclick="copyText('ep-http', this)">Copy</button>
        </div>
        <div style="font-size:11px;color:var(--dim);margin-top:10px;">Legacy SSE Transport</div>
        <div class="input-row">
          <input id="ep-sse" class="input-mono" type="text" readonly value="${escapeHtmlAttr(`${baseUrl}/sse`)}" />
          <button type="button" class="btn" onclick="copyText('ep-sse', this)">Copy</button>
        </div>
      </div>

      <div class="card col-6">
        <h2>Statistik Layanan Publik</h2>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px;margin-top:10px;">
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Total Requests</div>
            <div class="mono" style="font-size:20px;font-weight:700;">${usage.total_requests}</div>
          </div>
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Public / Bearer</div>
            <div class="mono" style="font-size:20px;font-weight:700;">${usage.public_requests} / ${usage.bearer_requests}</div>
          </div>
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Public Tools</div>
            <div class="mono" style="font-size:20px;font-weight:700;">${MCP_TOOL_CATALOG.filter((t) => t.access === 'public').length}</div>
          </div>
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Rate-Limited (429)</div>
            <div class="mono" style="font-size:20px;font-weight:700;">${usage.rate_limited}</div>
          </div>
        </div>
      </div>
    </section>

    <section class="grid">
      <div class="card col-4">
        <div style="display:flex;justify-content:space-between;align-items:center;">
          <h2>Gemini CLI</h2>
          <button type="button" class="btn" onclick="copyPre('cfg-gemini', this)">Copy</button>
        </div>
        <div style="font-size:12px;color:var(--muted);">Tambahkan ke <span class="mono">~/.gemini/settings.json</span></div>
        <pre id="cfg-gemini" class="code-box">${escapeHtmlAttr(geminiCliConfig)}</pre>
      </div>

      <div class="card col-4">
        <div style="display:flex;justify-content:space-between;align-items:center;">
          <h2>Claude Code</h2>
          <button type="button" class="btn" onclick="copyPre('cfg-claude', this)">Copy</button>
        </div>
        <div style="font-size:12px;color:var(--muted);">Jalankan di terminal:</div>
        <pre id="cfg-claude" class="code-box">${escapeHtmlAttr(claudeCodeCmd)}</pre>
      </div>

      <div class="card col-4">
        <div style="display:flex;justify-content:space-between;align-items:center;">
          <h2>Cursor</h2>
          <button type="button" class="btn" onclick="copyPre('cfg-cursor', this)">Copy</button>
        </div>
        <div style="font-size:12px;color:var(--muted);">Tambahkan ke <span class="mono">.cursor/mcp.json</span></div>
        <pre id="cfg-cursor" class="code-box">${escapeHtmlAttr(cursorConfig)}</pre>
      </div>
    </section>

    <section>
      <div style="display:flex;justify-content:space-between;align-items:center;margin:22px 0 12px;">
        <h2 style="margin:0;font-size:16px;">Daftar MCP Tools &amp; Skema Parameter</h2>
        <span class="pill">${MCP_TOOL_CATALOG.length} Tools Terdaftar</span>
      </div>
      ${toolsHtml}
    </section>
  </div>

  <script>
    function copyText(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.textContent;
      btn.textContent = 'Copied';
      setTimeout(function () { btn.textContent = old; }, 1200);
    }
    function copyPre(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.textContent);
      var old = btn.textContent;
      btn.textContent = 'Copied';
      setTimeout(function () { btn.textContent = old; }, 1200);
    }
  </script>
</body>
</html>`;
}
