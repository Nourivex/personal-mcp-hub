import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import { after, before, describe, it } from 'node:test';
import { serve } from '@hono/node-server';
import type { SupabaseClient } from '@supabase/supabase-js';

process.env.NODE_ENV = 'test';
process.env.PORT = '3000';
process.env.PUBLIC_BASE_URL = 'https://mcp.nour.web.id';
process.env.MCP_SECRET_TOKEN = 'test-secret-token-0123456789abcdef';
process.env.CONFIG_ENCRYPTION_KEY = 'test-vault-master-key-0123456789abcdef';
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
    mcp_personal_tokens: [],
    mcp_usage_logs: [],
    mcp_user_configs: [],
  };
  let nextId = 1;

  function from(tableName: string) {
    const store = tables[tableName] ?? (tables[tableName] = []);
    let operation: 'select' | 'insert' | 'upsert' | 'update' | 'delete' = 'select';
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

      if (operation === 'delete') {
        const matched: Row[] = [];
        for (let i = store.length - 1; i >= 0; i--) {
          if (filters.every((fn) => fn(store[i]!))) {
            matched.push(store[i]!);
            store.splice(i, 1);
          }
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
      delete() {
        operation = 'delete';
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

  it('serves public profile & documentation page on GET / without authentication', async () => {
    const res = await fetch(`${baseUrl}/`);
    assert.equal(res.status, 200);
    const html = await res.text();
    assert.ok(html.includes('Personal MCP Hub'));
    assert.ok(html.includes('Copy MCP URL'));
    assert.ok(html.includes('For General Users / Web AI'));
    assert.ok(html.includes('For Developers / CLI &amp; IDE'));
    assert.ok(html.includes('toggleTheme()'));
    assert.ok(html.includes('toggleLang()'));
    assert.ok(html.includes('data-i18n-id'));
    assert.ok(html.includes('<details class="tech-details">'));
    assert.ok(html.includes('query_curated_tech_feed'));
    assert.ok(html.includes('fetch_clean_web'));
    assert.ok(html.includes('check_services_health'));
    assert.ok(html.includes('Gemini CLI'));
    assert.ok(html.includes('Claude Code'));
    assert.ok(html.includes('Cursor'));
    assert.ok(html.includes('/icon.png'));
  });

  it('allows zero-friction unauthenticated /mcp for public tools only, and rejects invalid Bearer tokens', async () => {
    // 1. Invalid Bearer token returns 401
    const badRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: 'Bearer invalid-token-xyz',
      },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'initialize', id: 1 }),
    });
    assert.equal(badRes.status, 401);

    // 2. No Authorization header succeeds (public zero-friction)
    const initRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'public-cli', version: '1.0.0' },
        },
      }),
    });
    assert.equal(initRes.status, 200);
    assert.ok(initRes.headers.get('x-ratelimit-limit'));
    const sid = initRes.headers.get('mcp-session-id')!;
    assert.ok(sid);

    await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        'mcp-session-id': sid,
      },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
    });

    const listRes = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        'mcp-session-id': sid,
      },
      body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list' }),
    });
    assert.equal(listRes.status, 200);
    const raw = await listRes.text();
    assert.ok(raw.includes('query_curated_tech_feed'));
    assert.ok(raw.includes('fetch_clean_web'));
    assert.ok(raw.includes('check_services_health'));
    // Private tools must NOT be exposed to unauthenticated public sessions
    assert.ok(!raw.includes('send_telegram_digest'));
    assert.ok(!raw.includes('trigger_n8n_webhook'));
  });

  it('supports /dashboard login, Google OAuth callback, Personal Access Token generation, usage, and revocation', async () => {
    const loginPage = await fetch(`${baseUrl}/dashboard`);
    assert.equal(loginPage.status, 200);
    const loginHtml = await loginPage.text();
    assert.ok(loginHtml.includes('Continue with Google'));
    assert.ok(loginHtml.includes('Sign In with Email'));
    assert.ok(loginHtml.includes('Create Account'));
    assert.ok(loginHtml.includes('data-i18n-id'));
    assert.ok(loginHtml.includes('/dashboard/auth/login'));
    assert.ok(loginHtml.includes('/dashboard/auth/register'));
    assert.ok(!loginHtml.includes('MCP_SECRET_TOKEN'));
    assert.ok(!loginHtml.includes('Supabase Auth'));
    assert.ok(!loginHtml.includes('Passkey'));

    const callbackError = await fetch(`${baseUrl}/dashboard/auth/callback?error_description=access_denied`);
    assert.equal(callbackError.status, 400);

    const adminLoginPage = await fetch(`${baseUrl}/dashboard?admin=1`);
    assert.equal(adminLoginPage.status, 200);
    const adminHtml = await adminLoginPage.text();
    assert.ok(adminHtml.includes('Owner Access'));

    // Test Google OAuth callback (/dashboard/auth/callback)
    const originalFetch = globalThis.fetch;
    try {
      globalThis.fetch = (async (input: RequestInfo | URL) => {
        if (String(input).includes('/auth/v1/user')) {
          return new Response(JSON.stringify({ email: 'google-user@example.com' }), { status: 200 });
        }
        return originalFetch(input);
      }) as typeof fetch;

      const googleCbRes = await originalFetch(
        `${baseUrl}/dashboard/auth/callback?access_token=mock-google-token`,
        { redirect: 'manual' },
      );
      assert.equal(googleCbRes.status, 302);
      const googleCookie = googleCbRes.headers
        .getSetCookie()
        .find((c) => c.startsWith('mcp_pub_session='));
      assert.ok(googleCookie);
    } finally {
      globalThis.fetch = originalFetch;
    }

    const loginRes = await fetch(`${baseUrl}/dashboard/auth/login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        email: 'affif@nour.web.id',
        password: process.env.MCP_SECRET_TOKEN!,
      }),
      redirect: 'manual',
    });
    assert.equal(loginRes.status, 302);
    const sessionCookie = loginRes.headers.getSetCookie().find((c) => c.startsWith('mcp_pub_session='));
    assert.ok(sessionCookie);
    const cookiePair = sessionCookie.split(';')[0]!;

    // Generate personal token
    const createTokRes = await fetch(`${baseUrl}/dashboard/tokens`, {
      method: 'POST',
      headers: {
        Cookie: cookiePair,
        'Content-Type': 'application/json',
        Accept: 'application/json',
      },
      body: JSON.stringify({ label: 'cursor-test' }),
    });
    assert.equal(createTokRes.status, 201);
    const tokData = (await createTokRes.json()) as { token: string; record: { id: number } };
    assert.ok(tokData.token.length > 20);

    // Token works on /mcp
    const mcpOk = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${tokData.token}`,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'personal-token-client', version: '1.0.0' },
        },
      }),
    });
    assert.equal(mcpOk.status, 200);

    // Revoke token -> /mcp rejects with 401
    const revokeRes = await fetch(`${baseUrl}/dashboard/tokens/${tokData.record.id}/revoke`, {
      method: 'POST',
      headers: { Cookie: cookiePair, Accept: 'application/json' },
    });
    assert.equal(revokeRes.status, 200);

    const mcpRevoked = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${tokData.token}`,
      },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize' }),
    });
    assert.equal(mcpRevoked.status, 401);
  });

  it('enforces per-IP rate limiting on /mcp', async () => {
    const { IpRateLimiter } = await import('../src/services/rateLimit.js');
    const limiter = new IpRateLimiter();
    assert.equal(limiter.check('1.2.3.4', 2, 60_000).allowed, true);
    assert.equal(limiter.check('1.2.3.4', 2, 60_000).allowed, true);
    const blocked = limiter.check('1.2.3.4', 2, 60_000);
    assert.equal(blocked.allowed, false);
    assert.ok(blocked.retryAfterSeconds >= 1);
    // Different IP is isolated
    assert.equal(limiter.check('5.6.7.8', 2, 60_000).allowed, true);
  });

  it('encrypts user configs with AES-256-GCM, masks secrets in /dashboard, and isolates per-user MCP execution', async () => {
    const { encryptSecret, decryptSecret, maskSecret } = await import('../src/services/vault.js');
    const { createDashboardSessionToken, createPersonalAccessToken } = await import(
      '../src/oauth.js'
    );

    // 1. AES-256-GCM round-trip & random IV
    const ct1 = encryptSecret('secret-abc-1234', process.env.CONFIG_ENCRYPTION_KEY!);
    const ct2 = encryptSecret('secret-abc-1234', process.env.CONFIG_ENCRYPTION_KEY!);
    assert.notEqual(ct1, ct2, 'Random IV must produce distinct ciphertexts');
    assert.ok(!ct1.includes('secret-abc-1234'));
    assert.equal(decryptSecret(ct1, process.env.CONFIG_ENCRYPTION_KEY!), 'secret-abc-1234');
    assert.equal(maskSecret('99999:USER_A_BOT_1234'), '••••••••1234');

    // 2. Save config for User A via /dashboard/config
    const sessionA = createDashboardSessionToken(
      'user-a@example.com',
      'user',
      process.env.MCP_SECRET_TOKEN!,
    );
    const cookieA = `mcp_pub_session=${sessionA}`;
    const saveRes = await fetch(`${baseUrl}/dashboard/config`, {
      method: 'POST',
      headers: {
        Cookie: cookieA,
        'Content-Type': 'application/json',
        Accept: 'application/json',
      },
      body: JSON.stringify({
        telegram_bot_token: '99999:USER_A_BOT_1234',
        telegram_chat_id: '111222333',
        n8n_webhook_base_url: 'https://n8n-a.example.com',
        n8n_webhook_secret: 'n8n-secret-9876',
        monitored_urls: 'https://a.example.com',
      }),
    });
    assert.equal(saveRes.status, 200);
    const saveData = (await saveRes.json()) as {
      saved: boolean;
      view: { telegram_bot_token_masked: string; n8n_webhook_secret_masked: string };
    };
    assert.equal(saveData.saved, true);
    assert.equal(saveData.view.telegram_bot_token_masked, '••••••••1234');
    assert.equal(saveData.view.n8n_webhook_secret_masked, '••••••••9876');

    // 3. Verify /dashboard HTML NEVER exposes plaintext secrets
    const dashHtmlRes = await fetch(`${baseUrl}/dashboard`, { headers: { Cookie: cookieA } });
    const dashHtml = await dashHtmlRes.text();
    assert.ok(dashHtml.includes('••••••••1234'));
    assert.ok(!dashHtml.includes('99999:USER_A_BOT_1234'));
    assert.ok(!dashHtml.includes('n8n-secret-9876'));

    // 4. Verify encrypted payload in DB is not plaintext
    const encryptedStored = await getDatabase().getUserConfigEncrypted('user-a@example.com');
    assert.ok(encryptedStored?.startsWith('v1:'));
    assert.ok(!encryptedStored!.includes('USER_A_BOT_1234'));

    // 5. User A executes send_telegram_digest -> uses User A's bot token & chat_id
    const tokenA = createPersonalAccessToken('user-a@example.com', process.env.MCP_SECRET_TOKEN!);
    const tokenB = createPersonalAccessToken('user-b@example.com', process.env.MCP_SECRET_TOKEN!);

    const originalFetch = globalThis.fetch;
    let calledTelegramUrl = '';
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const urlStr = String(input);
      if (urlStr.includes('api.telegram.org')) {
        calledTelegramUrl = urlStr;
        return new Response(JSON.stringify({ ok: true, result: { message_id: 555 } }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      return originalFetch(input, init);
    }) as typeof fetch;

    try {
      const callTool = async (bearer: string, toolName: string, args: Record<string, unknown>) => {
        const headers = {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream',
          Authorization: `Bearer ${bearer}`,
        };
        const init = await originalFetch(`${baseUrl}/mcp`, {
          method: 'POST',
          headers,
          body: JSON.stringify({
            jsonrpc: '2.0',
            id: 1,
            method: 'initialize',
            params: {
              protocolVersion: '2025-03-26',
              capabilities: {},
              clientInfo: { name: 'vault-test', version: '1.0.0' },
            },
          }),
        });
        const sid = init.headers.get('mcp-session-id')!;
        await originalFetch(`${baseUrl}/mcp`, {
          method: 'POST',
          headers: { ...headers, 'mcp-session-id': sid },
          body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
        });
        const res = await originalFetch(`${baseUrl}/mcp`, {
          method: 'POST',
          headers: { ...headers, 'mcp-session-id': sid },
          body: JSON.stringify({
            jsonrpc: '2.0',
            id: 2,
            method: 'tools/call',
            params: { name: toolName, arguments: args },
          }),
        });
        return res.text();
      };

      const resA = await callTool(tokenA, 'send_telegram_digest', {
        title: 'Hi A',
        body_html: 'Test',
      });
      assert.ok(resA.includes('"status": "sent"') || resA.includes('\\"status\\": \\"sent\\"'));
      assert.ok(calledTelegramUrl.includes('99999:USER_A_BOT_1234'));

      // 6. User B (unconfigured) gets friendly error directing to /dashboard, NOT User A or admin credentials
      calledTelegramUrl = '';
      const resB = await callTool(tokenB, 'send_telegram_digest', {
        title: 'Hi B',
        body_html: 'Test',
      });
      assert.equal(calledTelegramUrl, '', 'User B must never trigger Telegram without own config');
      assert.ok(resB.includes('/dashboard'));

      const resBN8n = await callTool(tokenB, 'trigger_n8n_webhook', {
        webhook_path: 'hook',
        payload: {},
      });
      assert.ok(resBN8n.includes('/dashboard'));
    } finally {
      globalThis.fetch = originalFetch;
    }

    // 7. Delete User A's config
    const delRes = await fetch(`${baseUrl}/dashboard/config/delete`, {
      method: 'POST',
      headers: { Cookie: cookieA, Accept: 'application/json' },
    });
    assert.equal(delRes.status, 200);
    assert.equal(await getDatabase().getUserConfigEncrypted('user-a@example.com'), null);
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
    assert.equal(favRes.headers.get('content-type'), 'image/x-icon');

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

  it('allows public connector client_ids (e.g. Gemini Ov23li...) and Personal Access Token on /oauth/authorize', async () => {
    const extClientId = 'Ov23li3STFfJ1f9sR51D';
    const redirectUri = 'https://oauth-redirect.googleusercontent.com/r/user_bound_custom-mcp-test';
    const codeVerifier = 'public-connector-pkce-verifier-1234567890abcdef';
    const codeChallenge = crypto.createHash('sha256').update(codeVerifier).digest('base64url');
    const state = 'gemini-state-xyz';

    // 1. GET /oauth/authorize succeeds without unauthorized_client
    const authPage = await fetch(
      `${baseUrl}/oauth/authorize?response_type=code&client_id=${encodeURIComponent(extClientId)}&redirect_uri=${encodeURIComponent(redirectUri)}&code_challenge=${encodeURIComponent(codeChallenge)}&code_challenge_method=S256&state=${encodeURIComponent(state)}`,
    );
    assert.equal(authPage.status, 200);
    const html = await authPage.text();
    assert.ok(html.includes('Authorize Personal MCP Hub'));
    assert.ok(html.includes('Personal Access Token'));

    // 2. POST /oauth/authorize with a user's Personal Access Token
    const { createPersonalAccessToken } = await import('../src/oauth.js');
    const userPat = createPersonalAccessToken('public-user@example.com', process.env.MCP_SECRET_TOKEN!);
    const approveRes = await fetch(`${baseUrl}/oauth/authorize`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      redirect: 'manual',
      body: new URLSearchParams({
        client_id: extClientId,
        redirect_uri: redirectUri,
        state,
        code_challenge: codeChallenge,
        code_challenge_method: 'S256',
        scope: 'mcp:tools',
        admin_token: userPat,
      }),
    });
    assert.equal(approveRes.status, 302);
    const location = approveRes.headers.get('location')!;
    const code = new URL(location).searchParams.get('code')!;
    assert.ok(code);

    // 3. Exchange code as a public PKCE client (no client_secret)
    const tokenRes = await fetch(`${baseUrl}/oauth/token`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        grant_type: 'authorization_code',
        client_id: extClientId,
        code,
        redirect_uri: redirectUri,
        code_verifier: codeVerifier,
      }),
    });
    assert.equal(tokenRes.status, 200);
    const tokenData = (await tokenRes.json()) as { access_token: string };
    assert.ok(tokenData.access_token);

    // 4. Verify /mcp/oauth triggers 401 + WWW-Authenticate without token, and 200 with issued OAuth access_token
    const unauthOAuthMcp = await fetch(`${baseUrl}/mcp/oauth`, { method: 'POST' });
    assert.equal(unauthOAuthMcp.status, 401);
    assert.ok(
      (unauthOAuthMcp.headers.get('www-authenticate') ?? '').includes(
        '/.well-known/oauth-protected-resource/mcp/oauth',
      ),
    );

    const mcpRes = await fetch(`${baseUrl}/mcp/oauth`, {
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
          clientInfo: { name: 'gemini-web', version: '1.0.0' },
        },
      }),
    });
    assert.equal(mcpRes.status, 200);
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
