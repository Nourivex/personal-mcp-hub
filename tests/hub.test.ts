import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import { after, before, describe, it } from 'node:test';
import { serve } from '@hono/node-server';
import type { SupabaseClient } from '@supabase/supabase-js';

process.env.NODE_ENV = 'test';
process.env.PORT = '3000';
process.env.PUBLIC_BASE_URL = 'https://mcp.nour.web.id';
process.env.MCP_SECRET_TOKEN = 'test-secret-token-0123456789abcdef';
process.env.MCP_OAUTH_CLIENT_ID = 'gemini-test-client';
process.env.MCP_OAUTH_CLIENT_SECRET = 'gemini-test-secret';
process.env.TELEGRAM_BOT_TOKEN = '123456:TEST_TOKEN';
process.env.TELEGRAM_ALLOWED_CHAT_ID = '999888777';
process.env.TELEGRAM_WEBHOOK_SECRET = 'webhook-secret-1234';
process.env.SUPABASE_URL = 'https://mock-project.supabase.co';
process.env.SUPABASE_SERVICE_ROLE_KEY = 'mock-service-role-key';
process.env.N8N_BASE_URL = 'http://localhost:5678';
process.env.MONITORED_URLS = 'https://example.com';

type Row = Record<string, unknown>;

function createMockSupabaseClient(): SupabaseClient {
  const tables: Record<string, Row[]> = {
    mcp_sent_news_history: [],
    mcp_telegram_inbox: [],
    mcp_project_blueprints: [],
  };
  let nextId = 1;

  function from(tableName: string) {
    const store = tables[tableName] ?? (tables[tableName] = []);
    let operation: 'select' | 'insert' | 'upsert' | 'update' = 'select';
    let payload: Row | Row[] | null = null;
    let conflictKey: string | null = null;
    let ignoreDuplicates = false;
    let filters: Array<(r: Row) => boolean> = [];
    let orderBy: { col: string; ascending: boolean } | null = null;
    let limitCount: number | null = null;
    let singleMode = false;

    const execute = async () => {
      if (operation === 'insert') {
        const items = Array.isArray(payload) ? payload : [payload!];
        const inserted: Row[] = items.map((item) => {
          const row: Row = {
            id: nextId++,
            created_at: new Date().toISOString(),
            ...item,
          };
          store.push(row);
          return row;
        });
        return { data: singleMode ? inserted[0] : inserted, error: null };
      }

      if (operation === 'upsert') {
        const items = Array.isArray(payload) ? payload : [payload!];
        const inserted: Row[] = [];
        for (const item of items) {
          const existing = conflictKey
            ? store.find((r) => r[conflictKey!] === item[conflictKey!])
            : undefined;
          if (existing) {
            if (!ignoreDuplicates) {
              Object.assign(existing, item);
              inserted.push(existing);
            }
          } else {
            const row: Row = {
              id: nextId++,
              sent_at: new Date().toISOString(),
              received_at: new Date().toISOString(),
              is_processed: false,
              ...item,
            };
            store.push(row);
            inserted.push(row);
          }
        }
        return { data: inserted, error: null };
      }

      if (operation === 'update') {
        const matched = store.filter((r) => filters.every((fn) => fn(r)));
        for (const row of matched) {
          Object.assign(row, payload);
        }
        return { data: matched, error: null };
      }

      // select
      let result = store.filter((r) => filters.every((fn) => fn(r)));
      if (orderBy) {
        const { col, ascending } = orderBy;
        result = [...result].sort((a, b) => {
          const av = String(a[col] ?? '');
          const bv = String(b[col] ?? '');
          if (av === bv) return 0;
          return ascending ? (av < bv ? -1 : 1) : av > bv ? -1 : 1;
        });
      }
      if (limitCount !== null) {
        result = result.slice(0, limitCount);
      }
      return { data: singleMode ? result[0] ?? null : result, error: null };
    };

    const builder: Record<string, unknown> = {
      select() {
        return builder;
      },
      insert(rows: Row | Row[]) {
        operation = 'insert';
        payload = rows;
        return builder;
      },
      upsert(rows: Row | Row[], opts?: { onConflict?: string; ignoreDuplicates?: boolean }) {
        operation = 'upsert';
        payload = rows;
        conflictKey = opts?.onConflict ?? null;
        ignoreDuplicates = opts?.ignoreDuplicates ?? false;
        return builder;
      },
      update(vals: Row) {
        operation = 'update';
        payload = vals;
        return builder;
      },
      eq(col: string, val: unknown) {
        filters.push((r) => r[col] === val);
        return builder;
      },
      gte(col: string, val: string) {
        filters.push((r) => String(r[col] ?? '') >= val);
        return builder;
      },
      in(col: string, vals: unknown[]) {
        filters.push((r) => vals.includes(r[col]));
        return builder;
      },
      or(expr: string) {
        const parts = expr.split(',').map((p) => {
          const [col, , pattern] = p.split('.');
          const needle = (pattern ?? '').replace(/%/g, '').toLowerCase();
          return { col: col ?? '', needle };
        });
        filters.push((r) =>
          parts.some(({ col, needle }) =>
            String(r[col] ?? '')
              .toLowerCase()
              .includes(needle),
          ),
        );
        return builder;
      },
      order(col: string, opts?: { ascending?: boolean }) {
        orderBy = { col, ascending: opts?.ascending ?? true };
        return builder;
      },
      limit(n: number) {
        limitCount = n;
        return builder;
      },
      single() {
        singleMode = true;
        return builder;
      },
      then(onFulfilled: (val: unknown) => unknown, onRejected?: (err: unknown) => unknown) {
        return execute().then(onFulfilled, onRejected);
      },
    };

    return builder;
  }

  return { from } as unknown as SupabaseClient;
}

const { McpDatabase, setDatabaseInstance, getDatabase, resetDatabaseInstance } = await import(
  '../src/services/db.js'
);
const { createApp } = await import('../src/index.js');
const {
  chunkTelegramMessage,
  sanitizeTelegramHtml,
  handleTelegramWebhookUpdate,
  sendTelegramMessage,
  sendTelegramPhoto,
  sendTelegramDocument,
} = await import('../src/services/telegramBot.js');

describe('Personal MCP Hub (Supabase + Render Stateless)', () => {
  let server: ReturnType<typeof serve>;
  let baseUrl: string;

  before(async () => {
    setDatabaseInstance(new McpDatabase(createMockSupabaseClient()));
    const app = createApp();
    await new Promise<void>((resolve) => {
      server = serve({ fetch: app.fetch, hostname: '127.0.0.1', port: 0 }, (info) => {
        baseUrl = `http://127.0.0.1:${info.port}`;
        resolve();
      });
    });
  });

  after(async () => {
    await new Promise<void>((resolve) => server.close(() => resolve()));
    resetDatabaseInstance();
  });

  it('returns 200 OK on /health without authentication', async () => {
    const res = await fetch(`${baseUrl}/health`);
    assert.equal(res.status, 200);
    const data = (await res.json()) as { status: string };
    assert.equal(data.status, 'ok');
  });

  it('rejects /mcp without Bearer token and returns WWW-Authenticate header', async () => {
    const res = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'initialize', id: 1 }),
    });
    assert.equal(res.status, 401);
    const wwwAuth = res.headers.get('www-authenticate');
    assert.equal(
      wwwAuth,
      'Bearer resource_metadata="https://mcp.nour.web.id/.well-known/oauth-protected-resource"',
    );
  });

  it('serves RFC 9728 and RFC 8414 OAuth discovery metadata', async () => {
    const prRes = await fetch(`${baseUrl}/.well-known/oauth-protected-resource`);
    assert.equal(prRes.status, 200);
    const pr = (await prRes.json()) as {
      resource: string;
      authorization_servers: string[];
      bearer_methods_supported: string[];
    };
    assert.equal(pr.resource, 'https://mcp.nour.web.id/mcp');
    assert.deepEqual(pr.authorization_servers, ['https://mcp.nour.web.id']);
    assert.deepEqual(pr.bearer_methods_supported, ['header']);

    const prMcpRes = await fetch(`${baseUrl}/.well-known/oauth-protected-resource/mcp`);
    assert.equal(prMcpRes.status, 200);

    const asRes = await fetch(`${baseUrl}/.well-known/oauth-authorization-server`);
    assert.equal(asRes.status, 200);
    const as = (await asRes.json()) as {
      issuer: string;
      authorization_endpoint: string;
      token_endpoint: string;
      registration_endpoint: string;
      logo_uri: string;
      code_challenge_methods_supported: string[];
    };
    assert.equal(as.issuer, 'https://mcp.nour.web.id');
    assert.equal(as.authorization_endpoint, 'https://mcp.nour.web.id/oauth/authorize');
    assert.equal(as.token_endpoint, 'https://mcp.nour.web.id/oauth/token');
    assert.equal(as.registration_endpoint, 'https://mcp.nour.web.id/oauth/register');
    assert.equal(as.logo_uri, 'https://mcp.nour.web.id/icon.png');
    assert.deepEqual(as.code_challenge_methods_supported, ['S256']);
  });

  it('serves public icon and favicon endpoints without authentication', async () => {
    const pngRes = await fetch(`${baseUrl}/icon.png`);
    assert.equal(pngRes.status, 200);
    assert.equal(pngRes.headers.get('content-type'), 'image/png');
    assert.equal(pngRes.headers.get('cache-control'), 'public, max-age=86400');
    const pngBuf = await pngRes.arrayBuffer();
    assert.ok(pngBuf.byteLength > 1000);

    const svgRes = await fetch(`${baseUrl}/icon.svg`);
    assert.equal(svgRes.status, 200);
    assert.equal(svgRes.headers.get('content-type'), 'image/svg+xml');

    const favRes = await fetch(`${baseUrl}/favicon.ico`);
    assert.equal(favRes.status, 200);
    assert.equal(favRes.headers.get('content-type'), 'image/png');

    const appleRes = await fetch(`${baseUrl}/apple-touch-icon.png`);
    assert.equal(appleRes.status, 200);
    assert.equal(appleRes.headers.get('content-type'), 'image/png');
  });

  it('supports Dynamic Client Registration (RFC 7591) and full PKCE S256 OAuth flow to access /mcp', async () => {
    // 1. Dynamic Client Registration
    const regRes = await fetch(`${baseUrl}/oauth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        client_name: 'Gemini Test Dynamic',
        redirect_uris: ['https://gemini.google.com/callback'],
      }),
    });
    assert.equal(regRes.status, 201);
    const regData = (await regRes.json()) as { client_id: string; client_secret: string };
    assert.ok(regData.client_id.startsWith('dyn_'));
    assert.ok(regData.client_secret.length > 10);

    // 2. PKCE S256 setup
    const codeVerifier = crypto.randomBytes(32).toString('base64url');
    const codeChallenge = crypto.createHash('sha256').update(codeVerifier).digest('base64url');
    const redirectUri = 'https://gemini.google.com/callback';
    const state = 'xyz-state-123';

    // 3. GET /oauth/authorize renders HTML consent form
    const getAuthRes = await fetch(
      `${baseUrl}/oauth/authorize?response_type=code&client_id=${encodeURIComponent(process.env.MCP_OAUTH_CLIENT_ID!)}&redirect_uri=${encodeURIComponent(redirectUri)}&state=${state}&code_challenge=${codeChallenge}&code_challenge_method=S256`,
    );
    assert.equal(getAuthRes.status, 200);
    const html = await getAuthRes.text();
    assert.ok(html.includes('admin_token'));

    // 4. POST /oauth/authorize rejects invalid passphrase
    const badAuthRes = await fetch(`${baseUrl}/oauth/authorize`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        client_id: process.env.MCP_OAUTH_CLIENT_ID!,
        redirect_uri: redirectUri,
        state,
        code_challenge: codeChallenge,
        code_challenge_method: 'S256',
        admin_token: 'wrong-passphrase',
      }),
      redirect: 'manual',
    });
    assert.equal(badAuthRes.status, 403);

    // 5. POST /oauth/authorize with valid MCP_SECRET_TOKEN redirects with code & state
    const okAuthRes = await fetch(`${baseUrl}/oauth/authorize`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        client_id: process.env.MCP_OAUTH_CLIENT_ID!,
        redirect_uri: redirectUri,
        state,
        code_challenge: codeChallenge,
        code_challenge_method: 'S256',
        admin_token: process.env.MCP_SECRET_TOKEN!,
      }),
      redirect: 'manual',
    });
    assert.equal(okAuthRes.status, 302);
    const location = okAuthRes.headers.get('location');
    assert.ok(location);
    const parsedRedirect = new URL(location);
    const code = parsedRedirect.searchParams.get('code');
    assert.ok(code);
    assert.equal(parsedRedirect.searchParams.get('state'), state);

    // 6. POST /oauth/token rejects wrong PKCE code_verifier
    const basicCreds = Buffer.from(
      `${process.env.MCP_OAUTH_CLIENT_ID}:${process.env.MCP_OAUTH_CLIENT_SECRET}`,
    ).toString('base64');
    const badTokenRes = await fetch(`${baseUrl}/oauth/token`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded',
        Authorization: `Basic ${basicCreds}`,
      },
      body: new URLSearchParams({
        grant_type: 'authorization_code',
        code,
        redirect_uri: redirectUri,
        code_verifier: 'wrong-verifier',
      }),
    });
    assert.equal(badTokenRes.status, 400);

    // 7. POST /oauth/token succeeds with valid code_verifier
    const tokenRes = await fetch(`${baseUrl}/oauth/token`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded',
        Authorization: `Basic ${basicCreds}`,
      },
      body: new URLSearchParams({
        grant_type: 'authorization_code',
        code,
        redirect_uri: redirectUri,
        code_verifier: codeVerifier,
      }),
    });
    assert.equal(tokenRes.status, 200);
    const tokenData = (await tokenRes.json()) as {
      access_token: string;
      token_type: string;
      expires_in: number;
      refresh_token: string;
    };
    assert.equal(tokenData.token_type, 'Bearer');
    assert.equal(tokenData.expires_in, 86400);
    assert.ok(tokenData.access_token);
    assert.ok(tokenData.refresh_token);

    // 8. Access /mcp using OAuth access_token
    const mcpRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${tokenData.access_token}`,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'gemini-oauth-client', version: '1.0.0' },
        },
      }),
    });
    assert.equal(mcpRes.status, 200);

    // 9. Refresh token grant works
    const refreshRes = await fetch(`${baseUrl}/oauth/token`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded',
        Authorization: `Basic ${basicCreds}`,
      },
      body: new URLSearchParams({
        grant_type: 'refresh_token',
        refresh_token: tokenData.refresh_token,
      }),
    });
    assert.equal(refreshRes.status, 200);
    const refreshed = (await refreshRes.json()) as { access_token: string };
    assert.ok(refreshed.access_token);
  });

  it('initializes MCP session and lists all 8 registered tools (without trigger_db_backup)', async () => {
    const initRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${process.env.MCP_SECRET_TOKEN}`,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'test-client', version: '1.0.0' },
        },
      }),
    });

    assert.equal(initRes.status, 200);
    const sessionId = initRes.headers.get('mcp-session-id');
    assert.ok(sessionId, 'Expected mcp-session-id header');

    const notifRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${process.env.MCP_SECRET_TOKEN}`,
        'mcp-session-id': sessionId,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        method: 'notifications/initialized',
      }),
    });
    assert.ok(notifRes.status >= 200 && notifRes.status < 300);

    const listRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${process.env.MCP_SECRET_TOKEN}`,
        'mcp-session-id': sessionId,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 2,
        method: 'tools/list',
      }),
    });

    assert.equal(listRes.status, 200);
    const rawText = await listRes.text();
    const expectedTools = [
      'send_telegram_digest',
      'check_news_history',
      'get_telegram_inbox',
      'send_telegram_photo',
      'send_telegram_document',
      'query_curated_tech_feed',
      'fetch_clean_web',
      'check_services_health',
      'trigger_n8n_webhook',
      'save_project_blueprint',
    ];
    for (const toolName of expectedTools) {
      assert.ok(rawText.includes(toolName), `Expected tool ${toolName} in tools/list output`);
    }
    assert.ok(!rawText.includes('trigger_db_backup'), 'trigger_db_backup should be removed');
  });

  it('sanitizes HTML (<br>, <p>, <pre><code class="language-python">) and chunks long Telegram messages', () => {
    const sanitized = sanitizeTelegramHtml('<b>Hello</b> <script>alert(1)</script> & 1 < 2');
    assert.equal(sanitized, '<b>Hello</b> &lt;script&gt;alert(1)&lt;/script&gt; &amp; 1 &lt; 2');

    const withBreaks = sanitizeTelegramHtml('<p>Baris 1</p>Baris 2<br>Baris 3<br/>Baris 4<br />Akhir');
    assert.equal(withBreaks, 'Baris 1\nBaris 2\nBaris 3\nBaris 4\nAkhir');

    const codeBlock = sanitizeTelegramHtml(
      '<pre><code class="language-python">if a < b and c > d:\n    print("ok & done")</code></pre>',
    );
    assert.equal(
      codeBlock,
      '<pre><code class="language-python">if a &lt; b and c &gt; d:\n    print("ok &amp; done")</code></pre>',
    );

    const longText = Array.from({ length: 100 }, (_, i) => `Line ${i}: ${'x'.repeat(50)}`).join('\n');
    const chunks = chunkTelegramMessage(longText, 4000);
    assert.ok(chunks.length > 1);
    for (const chunk of chunks) {
      assert.ok(chunk.length <= 4000);
    }
  });

  it('retries transient fetch failures and sends photo/document payloads to Telegram', async () => {
    const originalFetch = globalThis.fetch;
    let attempts = 0;

    try {
      // 1. Test retry logic on sendTelegramMessage (2 failures, 3rd succeeds)
      globalThis.fetch = (async () => {
        attempts += 1;
        if (attempts < 3) {
          throw new TypeError('fetch failed');
        }
        return new Response(JSON.stringify({ ok: true, result: { message_id: 777 } }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }) as typeof fetch;

      const msgRes = await sendTelegramMessage({
        title: 'Retry Test',
        bodyHtml: 'Line 1<br>Line 2',
      });
      assert.equal(attempts, 3);
      assert.deepEqual(msgRes.messageIds, [777]);

      // 2. Test sendTelegramPhoto with photo_url (JSON)
      let capturedUrl = '';
      let capturedBody: unknown = null;
      globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
        capturedUrl = String(input);
        capturedBody = init?.body ?? null;
        return new Response(JSON.stringify({ ok: true, result: { message_id: 888 } }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }) as typeof fetch;

      const photoUrlRes = await sendTelegramPhoto({
        photoUrl: 'https://example.com/pic.png',
        caption: '<b>Chart</b><br>1 < 2',
        disableNotification: true,
      });
      assert.equal(photoUrlRes.message_id, 888);
      assert.ok(capturedUrl.endsWith('/sendPhoto'));
      const parsedPhotoJson = JSON.parse(String(capturedBody)) as Record<string, unknown>;
      assert.equal(parsedPhotoJson.photo, 'https://example.com/pic.png');
      assert.equal(parsedPhotoJson.caption, '<b>Chart</b>\n1 &lt; 2');
      assert.equal(parsedPhotoJson.parse_mode, 'HTML');
      assert.equal(parsedPhotoJson.disable_notification, true);

      // 3. Test sendTelegramPhoto with base64_data (FormData)
      const base64Png = Buffer.from('fake-png-bytes').toString('base64');
      const photoB64Res = await sendTelegramPhoto({
        base64Data: `data:image/png;base64,${base64Png}`,
        caption: 'Base64 Pic',
      });
      assert.equal(photoB64Res.message_id, 888);
      assert.ok(capturedBody instanceof FormData);
      assert.equal((capturedBody as FormData).get('parse_mode'), 'HTML');
      assert.ok((capturedBody as FormData).get('photo') instanceof Blob);

      // 4. Test sendTelegramDocument with content (FormData)
      const docRes = await sendTelegramDocument({
        filename: 'script.py',
        content: 'print("hello")\n',
        caption: '<i>Python script</i>',
      });
      assert.equal(docRes.message_id, 888);
      assert.ok(capturedUrl.endsWith('/sendDocument'));
      assert.ok(capturedBody instanceof FormData);
      const docFile = (capturedBody as FormData).get('document') as File;
      assert.equal(docFile.name, 'script.py');
      assert.equal((capturedBody as FormData).get('caption'), '<i>Python script</i>');
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  it('handles Telegram webhook authentication and Supabase inbox storage', async () => {
    const badRes = await fetch(`${baseUrl}/webhook/telegram/wrong-secret`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-Telegram-Bot-Api-Secret-Token': 'wrong-secret',
      },
      body: JSON.stringify({}),
    });
    assert.equal(badRes.status, 401);

    const goodRes = await fetch(
      `${baseUrl}/webhook/telegram/${process.env.TELEGRAM_WEBHOOK_SECRET}`,
      {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'X-Telegram-Bot-Api-Secret-Token': process.env.TELEGRAM_WEBHOOK_SECRET!,
        },
        body: JSON.stringify({
          update_id: 1,
          message: {
            message_id: 101,
            chat: { id: 999888777 },
            text: 'Halo dari Telegram',
          },
        }),
      },
    );
    assert.equal(goodRes.status, 200);

    const db = getDatabase();
    const inbox = await db.getTelegramInboxMessages({
      unreadOnly: true,
      limit: 10,
      markAsRead: true,
    });
    assert.equal(inbox.length, 1);
    assert.equal(inbox[0]?.text, 'Halo dari Telegram');

    // Sudah ditandai is_processed = true, jadi query unreadOnly berikutnya kosong
    const afterRead = await db.getTelegramInboxMessages({
      unreadOnly: true,
      limit: 10,
      markAsRead: true,
    });
    assert.equal(afterRead.length, 0);

    const rejected = await handleTelegramWebhookUpdate(
      {
        message: {
          message_id: 102,
          chat: { id: 111111 },
          text: 'Hacker message',
        },
      },
      process.env.TELEGRAM_ALLOWED_CHAT_ID!,
      db,
    );
    assert.equal(rejected.accepted, false);
  });

  it('deduplicates sent news and auto-increments blueprint versions in Supabase', async () => {
    const db = getDatabase();
    const first = await db.insertSentNews([
      { url: 'https://example.com/news-1', title: 'News 1', category: 'news' },
    ]);
    const second = await db.insertSentNews([
      { url: 'https://example.com/news-1', title: 'News 1 Duplicate', category: 'news' },
    ]);
    assert.equal(first, 1);
    assert.equal(second, 0);

    const history = await db.queryNewsHistory(7, 'News 1');
    assert.equal(history.length, 1);

    const v1 = await db.getNextBlueprintVersion('my-project');
    assert.equal(v1, 1);
    await db.insertProjectBlueprint({
      slug: 'my-project',
      version: v1,
      title: 'My Project v1',
      markdown_content: '# v1',
    });

    const v2 = await db.getNextBlueprintVersion('my-project');
    assert.equal(v2, 2);
  });
});
