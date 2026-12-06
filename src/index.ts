import fs from 'node:fs/promises';
import path from 'node:path';
import { type HttpBindings, serve } from '@hono/node-server';
import { Hono, type MiddlewareHandler } from 'hono';
import { cors } from 'hono/cors';
import { getEnv } from './config/env.js';
import { createDashboardRouter } from './dashboard.js';
import {
  closeAllMcpSessions,
  handleMcpPost,
  handleMcpSessionRequest,
  handleSseConnect,
  handleSseMessage,
} from './mcp/transport.js';
import {
  createOAuthRouter,
  resolveBearerAuthContext,
  timingSafeEqualStr,
} from './oauth.js';
import { renderPublicHomePage } from './publicPage.js';
import { initDatabase, resetDatabaseInstance } from './services/db.js';
import { recordMcpUsage } from './services/publicCatalog.js';
import { extractClientIp, hashIp, mcpRateLimiter } from './services/rateLimit.js';
import {
  handleTelegramWebhookUpdate,
  type TelegramUpdatePayload,
} from './services/telegramBot.js';

type AppEnv = {
  Bindings: HttpBindings;
  Variables: {
    isAuthenticated: boolean;
    userId: string | null;
  };
};

export function createApp() {
  const env = getEnv();
  const db = initDatabase(env.SUPABASE_URL, env.SUPABASE_SERVICE_ROLE_KEY);

  const app = new Hono<AppEnv>();

  app.use(
    '*',
    cors({
      origin: '*',
      allowMethods: ['GET', 'POST', 'DELETE', 'OPTIONS'],
      allowHeaders: ['Content-Type', 'Authorization', 'mcp-session-id', 'MCP-Protocol-Version'],
      exposeHeaders: ['mcp-session-id', 'WWW-Authenticate', 'X-RateLimit-Limit', 'X-RateLimit-Remaining'],
    }),
  );

  // 1. Public Profile & Documentation Homepage
  app.get('/', (c) => {
    return c.html(renderPublicHomePage(env));
  });

  // 2. Public health check (terbuka untuk Render & UptimeRobot)
  app.get('/health', (c) => {
    return c.json({
      status: 'ok',
      service: 'personal-mcp-hub',
      mode: 'public-gateway',
      timestamp: new Date().toISOString(),
    });
  });

  // 3. Public static icon & favicon endpoints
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
          'Access-Control-Allow-Origin': '*',
        },
      });
    } catch {
      return new Response('Not Found', { status: 404 });
    }
  };

  app.get('/icon.png', () => servePublicAsset('icon.png', 'image/png'));
  app.get('/icon.svg', () => servePublicAsset('icon.svg', 'image/svg+xml'));
  app.get('/favicon.ico', () => servePublicAsset('favicon.ico', 'image/x-icon'));
  app.get('/apple-touch-icon.png', () => servePublicAsset('icon.png', 'image/png'));

  // 4. OAuth 2.1 Discovery & Dashboard Routes
  app.route('/', createOAuthRouter());
  app.route('/', createDashboardRouter());

  // 5. Rate Limiting + Optional Bearer Auth Middleware for /mcp, /sse, /messages
  const mcpGuard: MiddlewareHandler<AppEnv> = async (c, next) => {
    const ip = extractClientIp(c.req.raw.headers);
    const ipHash = hashIp(ip);
    const rl = mcpRateLimiter.check(ip, env.MCP_RATE_LIMIT_MAX, env.MCP_RATE_LIMIT_WINDOW_MS);

    c.header('X-RateLimit-Limit', String(rl.limit));
    c.header('X-RateLimit-Remaining', String(rl.remaining));
    c.header('X-RateLimit-Reset', String(Math.ceil(rl.resetAt / 1000)));
    if (c.env?.outgoing && !c.env.outgoing.headersSent) {
      c.env.outgoing.setHeader('X-RateLimit-Limit', String(rl.limit));
      c.env.outgoing.setHeader('X-RateLimit-Remaining', String(rl.remaining));
      c.env.outgoing.setHeader('X-RateLimit-Reset', String(Math.ceil(rl.resetAt / 1000)));
    }

    if (!rl.allowed) {
      c.header('Retry-After', String(rl.retryAfterSeconds));
      recordMcpUsage({
        timestamp: new Date().toISOString(),
        method: `${c.req.method} ${c.req.path}`,
        auth_mode: 'public',
        ip_hash: ipHash,
        status_code: 429,
      });
      return c.json(
        {
          error: 'Too Many Requests: Rate limit exceeded',
          retry_after_seconds: rl.retryAfterSeconds,
        },
        429,
      );
    }

    const authHeader = c.req.header('authorization') ?? '';
    const requireOAuth = c.req.path === '/mcp/oauth' || c.req.query('oauth') === '1';
    const resourceMetaPath =
      c.req.path === '/mcp/oauth'
        ? '/.well-known/oauth-protected-resource/mcp/oauth'
        : '/.well-known/oauth-protected-resource';
    const wwwAuthenticate = `Bearer resource_metadata="${env.PUBLIC_BASE_URL}${resourceMetaPath}"`;

    let isAuthenticated = false;
    let userId: string | null = null;

    if (authHeader.length > 0) {
      const prefix = 'Bearer ';
      if (!authHeader.startsWith(prefix)) {
        c.header('WWW-Authenticate', wwwAuthenticate);
        return c.json({ error: 'Unauthorized: Invalid Authorization header format' }, 401);
      }
      const token = authHeader.slice(prefix.length).trim();
      const authCtx = await resolveBearerAuthContext(token, env);
      if (!authCtx.valid) {
        c.header('WWW-Authenticate', wwwAuthenticate);
        return c.json({ error: 'Unauthorized: Invalid or revoked token' }, 401);
      }
      isAuthenticated = true;
      userId = authCtx.userId;
    } else if (requireOAuth) {
      c.header('WWW-Authenticate', wwwAuthenticate);
      return c.json({ error: 'Unauthorized: OAuth Bearer token required' }, 401);
    }

    c.set('isAuthenticated', isAuthenticated);
    c.set('userId', userId);
    await next();

    recordMcpUsage({
      timestamp: new Date().toISOString(),
      method: `${c.req.method} ${c.req.path}`,
      auth_mode: isAuthenticated ? 'bearer' : 'public',
      ip_hash: ipHash,
      status_code: c.res.status || 200,
    });
  };

  app.use('/mcp', mcpGuard);
  app.use('/mcp/oauth', mcpGuard);
  app.use('/sse', mcpGuard);
  app.use('/messages', mcpGuard);

  // 6. Public & Optional-Auth MCP Endpoints (Streamable HTTP + OAuth-triggered + Legacy SSE)
  app.post('/mcp', (c) => handleMcpPost(c, c.get('isAuthenticated'), c.get('userId')));
  app.get('/mcp', handleMcpSessionRequest);
  app.delete('/mcp', handleMcpSessionRequest);
  app.post('/mcp/oauth', (c) => handleMcpPost(c, c.get('isAuthenticated'), c.get('userId')));
  app.get('/mcp/oauth', handleMcpSessionRequest);
  app.delete('/mcp/oauth', handleMcpSessionRequest);
  app.get('/sse', (c) => handleSseConnect(c, c.get('isAuthenticated'), c.get('userId')));
  app.post('/messages', handleSseMessage);

  // 7. Telegram Webhook endpoint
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
      console.log('[Personal MCP Hub] Mode: Public Zero-Friction MCP + Optional Bearer Auth');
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
