import assert from 'node:assert/strict';
import { after, before, describe, it } from 'node:test';
import { serve } from '@hono/node-server';
import type { SupabaseClient } from '@supabase/supabase-js';

process.env.NODE_ENV = 'test';
process.env.PORT = '3000';
process.env.MCP_SECRET_TOKEN = 'test-secret-token-0123456789abcdef';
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

  it('rejects /mcp without Bearer token', async () => {
    const res = await fetch(`${baseUrl}/mcp`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'initialize', id: 1 }),
    });
    assert.equal(res.status, 401);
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

  it('sanitizes HTML and chunks long Telegram messages', () => {
    const sanitized = sanitizeTelegramHtml('<b>Hello</b> <script>alert(1)</script> & 1 < 2');
    assert.equal(sanitized, '<b>Hello</b> &lt;script&gt;alert(1)&lt;/script&gt; &amp; 1 &lt; 2');

    const longText = Array.from({ length: 100 }, (_, i) => `Line ${i}: ${'x'.repeat(50)}`).join('\n');
    const chunks = chunkTelegramMessage(longText, 4000);
    assert.ok(chunks.length > 1);
    for (const chunk of chunks) {
      assert.ok(chunk.length <= 4000);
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
