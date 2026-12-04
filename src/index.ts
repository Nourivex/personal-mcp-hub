import fs from 'node:fs/promises';
import path from 'node:path';
import { type HttpBindings, serve } from '@hono/node-server';
import { Hono } from 'hono';
import { getEnv } from './config/env.js';
import {
  closeAllMcpSessions,
  handleMcpPost,
  handleMcpSessionRequest,
} from './mcp/transport.js';
import { createOAuthRouter, timingSafeEqualStr, verifyBearerToken } from './oauth.js';
import { initDatabase, resetDatabaseInstance } from './services/db.js';
import {
  handleTelegramWebhookUpdate,
  type TelegramUpdatePayload,
} from './services/telegramBot.js';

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

  // 1b. Public static icon & favicon endpoints (tanpa Bearer/OAuth token)
  const publicDir = path.resolve(import.meta.dirname, '..', 'public');
  const servePublicAsset = async (
    filename: string,
    contentType: string,
  ): Promise<Response> => {
    try {
      const fileBuffer = await fs.readFile(path.join(publicDir, filename));
      return new Response(new Uint8Array(fileBuffer), {
        status: 200,
        headers: {
          'Content-Type': contentType,
          'Cache-Control': 'public, max-age=86400',
        },
      });
    } catch {
      return new Response('Not Found', { status: 404 });
    }
  };

  app.get('/icon.png', () => servePublicAsset('icon.png', 'image/png'));
  app.get('/icon.svg', () => servePublicAsset('icon.svg', 'image/svg+xml'));
  app.get('/favicon.ico', () => servePublicAsset('icon.png', 'image/png'));
  app.get('/apple-touch-icon.png', () => servePublicAsset('icon.png', 'image/png'));

  // 2. OAuth 2.1 Discovery & Endpoints (RFC 9728, RFC 8414, RFC 7591, Authorize & Token)
  app.route('/', createOAuthRouter());

  // 3. Bearer Token Auth Middleware for /mcp (mendukung MCP_SECRET_TOKEN langsung & OAuth access_token)
  app.use('/mcp', async (c, next) => {
    const authHeader = c.req.header('authorization') ?? '';
    const prefix = 'Bearer ';
    const wwwAuthenticate = `Bearer resource_metadata="${env.PUBLIC_BASE_URL}/.well-known/oauth-protected-resource"`;

    if (!authHeader.startsWith(prefix)) {
      c.header('WWW-Authenticate', wwwAuthenticate);
      return c.json({ error: 'Unauthorized: Missing Bearer token' }, 401);
    }

    const token = authHeader.slice(prefix.length).trim();
    if (!verifyBearerToken(token, env)) {
      c.header('WWW-Authenticate', wwwAuthenticate);
      return c.json({ error: 'Unauthorized: Invalid or expired token' }, 401);
    }

    await next();
  });

  // 4. MCP Streamable HTTP endpoints
  app.post('/mcp', handleMcpPost);
  app.get('/mcp', handleMcpSessionRequest);
  app.delete('/mcp', handleMcpSessionRequest);

  // 5. Telegram Webhook endpoint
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
      console.log(`[Personal MCP Hub] Public Base URL: ${env.PUBLIC_BASE_URL}`);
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
