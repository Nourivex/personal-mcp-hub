import crypto from 'node:crypto';
import { type HttpBindings, serve } from '@hono/node-server';
import { Hono } from 'hono';
import { getEnv } from './config/env.js';
import {
  closeAllMcpSessions,
  handleMcpPost,
  handleMcpSessionRequest,
} from './mcp/transport.js';
import { initDatabase, resetDatabaseInstance } from './services/db.js';
import {
  handleTelegramWebhookUpdate,
  type TelegramUpdatePayload,
} from './services/telegramBot.js';

function timingSafeEqualStr(a: string, b: string): boolean {
  const bufA = Buffer.from(a);
  const bufB = Buffer.from(b);
  if (bufA.length !== bufB.length) return false;
  return crypto.timingSafeEqual(bufA, bufB);
}

export function createApp() {
  const env = getEnv();
  const db = initDatabase(env.SUPABASE_URL, env.SUPABASE_SERVICE_ROLE_KEY);

  const app = new Hono<{ Bindings: HttpBindings }>();

  // 1. Public health check (terbuka untuk Render & UptimeRobot)
  app.get('/health', (c) => {
    return c.json({
      status: 'ok',
      service: 'personal-mcp-hub',
      timestamp: new Date().toISOString(),
    });
  });

  // 2. Bearer Token Auth Middleware for /mcp
  app.use('/mcp', async (c, next) => {
    const authHeader = c.req.header('authorization') ?? '';
    const prefix = 'Bearer ';
    if (!authHeader.startsWith(prefix)) {
      return c.json({ error: 'Unauthorized: Missing Bearer token' }, 401);
    }
    const token = authHeader.slice(prefix.length).trim();
    if (!timingSafeEqualStr(token, env.MCP_SECRET_TOKEN)) {
      return c.json({ error: 'Unauthorized: Invalid token' }, 401);
    }
    await next();
  });

  // 3. MCP Streamable HTTP endpoints
  app.post('/mcp', handleMcpPost);
  app.get('/mcp', handleMcpSessionRequest);
  app.delete('/mcp', handleMcpSessionRequest);

  // 4. Telegram Webhook endpoint
  app.post('/webhook/telegram/:secret', async (c) => {
    const pathSecret = c.req.param('secret');
    const headerSecret = c.req.header('x-telegram-bot-api-secret-token') ?? '';

    if (
      !timingSafeEqualStr(pathSecret, env.TELEGRAM_WEBHOOK_SECRET) ||
      !timingSafeEqualStr(headerSecret, env.TELEGRAM_WEBHOOK_SECRET)
    ) {
      return c.json({ error: 'Unauthorized webhook request' }, 401);
    }

    const update = (await c.req.json()) as TelegramUpdatePayload;
    const result = await handleTelegramWebhookUpdate(update, env.TELEGRAM_ALLOWED_CHAT_ID, db);
    return c.json({ ok: true, ...result });
  });

  return app;
}

const isMain =
  import.meta.url === `file://${process.argv[1]}` ||
  process.argv[1]?.endsWith('index.js') ||
  process.argv[1]?.endsWith('index.ts');

if (isMain && process.env.NODE_ENV !== 'test') {
  const env = getEnv();
  const app = createApp();

  const server = serve(
    {
      fetch: app.fetch,
      hostname: '0.0.0.0',
      port: Number(process.env.PORT || env.PORT || 3000),
    },
    (info) => {
      console.log(`[Personal MCP Hub] Listening on http://0.0.0.0:${info.port}`);
      console.log('[Personal MCP Hub] Storage: Supabase PostgreSQL (stateless mode)');
    },
  );

  const shutdown = async (signal: string) => {
    console.log(`\n[Personal MCP Hub] Received ${signal}, shutting down...`);
    await closeAllMcpSessions();
    server.close();
    resetDatabaseInstance();
    process.exit(0);
  };

  process.on('SIGINT', () => void shutdown('SIGINT'));
  process.on('SIGTERM', () => void shutdown('SIGTERM'));
}
