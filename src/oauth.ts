import crypto from 'node:crypto';
import type { HttpBindings } from '@hono/node-server';
import { Hono } from 'hono';
import { getCookie } from 'hono/cookie';
import { type EnvConfig, getEnv } from './config/env.js';
import { getDatabase } from './services/db.js';

interface AuthCodePayload {
  typ: 'auth_code';
  client_id: string;
  sub?: string;
  redirect_uri: string;
  code_challenge?: string;
  code_challenge_method?: string;
  scope?: string;
  exp: number;
}

interface AccessTokenPayload {
  typ: 'access';
  client_id: string;
  sub?: string;
  scope?: string;
  exp: number;
}

interface RefreshTokenPayload {
  typ: 'refresh';
  client_id: string;
  sub?: string;
  scope?: string;
  exp: number;
}

interface PersonalTokenPayload {
  typ: 'personal';
  sub: string;
  jti: string;
  iat: number;
  exp: number;
}

interface DashboardSessionPayload {
  typ: 'dash_session';
  sub: string;
  role: 'admin' | 'user';
  login_at: string;
  exp: number;
}

type SignedPayload =
  | AuthCodePayload
  | AccessTokenPayload
  | RefreshTokenPayload
  | PersonalTokenPayload
  | DashboardSessionPayload;

const AUTH_CODE_TTL_SEC = 300; // 5 menit
const ACCESS_TOKEN_TTL_SEC = 86400; // 24 jam
const REFRESH_TOKEN_TTL_SEC = 30 * 86400; // 30 hari
const PERSONAL_TOKEN_TTL_SEC = 90 * 86400; // 90 hari
const DASH_SESSION_TTL_SEC = 7 * 86400; // 7 hari

export function timingSafeEqualStr(a: string, b: string): boolean {
  const bufA = Buffer.from(a);
  const bufB = Buffer.from(b);
  if (bufA.length !== bufB.length) return false;
  return crypto.timingSafeEqual(bufA, bufB);
}

function signToken(payload: SignedPayload, secret: string): string {
  const encoded = Buffer.from(JSON.stringify(payload), 'utf8').toString('base64url');
  const sig = crypto.createHmac('sha256', secret).update(encoded).digest('base64url');
  return `${encoded}.${sig}`;
}

function verifySignedToken<T extends SignedPayload>(
  token: string,
  secret: string,
  expectedType: T['typ'],
): T | null {
  const dotIdx = token.indexOf('.');
  if (dotIdx <= 0) return null;

  const encoded = token.slice(0, dotIdx);
  const sig = token.slice(dotIdx + 1);
  if (!encoded || !sig) return null;

  const expectedSig = crypto.createHmac('sha256', secret).update(encoded).digest('base64url');
  if (!timingSafeEqualStr(sig, expectedSig)) {
    return null;
  }

  try {
    const parsed = JSON.parse(Buffer.from(encoded, 'base64url').toString('utf8')) as T;
    const now = Math.floor(Date.now() / 1000);
    if (parsed.typ !== expectedType || typeof parsed.exp !== 'number' || parsed.exp <= now) {
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

function deriveDynamicClientSecret(clientId: string, secret: string): string {
  return crypto.createHmac('sha256', secret).update(`dcr:${clientId}`).digest('base64url');
}

function isAllowedClientId(clientId: string, _env: EnvConfig): boolean {
  // Public PKCE / OAuth 2.1 clients (including Gemini Connected Apps, Claude Web, and DCR dyn_* clients)
  return Boolean(clientId && clientId.trim().length > 0);
}

function validateClientCredentials(
  clientId: string,
  clientSecret: string | undefined,
  env: EnvConfig,
): boolean {
  if (!isAllowedClientId(clientId, env)) {
    return false;
  }

  if (env.MCP_OAUTH_CLIENT_ID && timingSafeEqualStr(clientId, env.MCP_OAUTH_CLIENT_ID)) {
    if (env.MCP_OAUTH_CLIENT_SECRET) {
      return Boolean(clientSecret && timingSafeEqualStr(clientSecret, env.MCP_OAUTH_CLIENT_SECRET));
    }
    return true;
  }

  if (clientId.startsWith('dyn_')) {
    if (clientSecret) {
      const expected = deriveDynamicClientSecret(clientId, env.MCP_SECRET_TOKEN);
      return timingSafeEqualStr(clientSecret, expected);
    }
    // Public PKCE client tanpa secret
    return true;
  }

  return true;
}

export function hashToken(token: string): string {
  return crypto.createHash('sha256').update(token).digest('hex');
}

export function createPersonalAccessToken(email: string, secret: string): string {
  const now = Math.floor(Date.now() / 1000);
  return signToken(
    {
      typ: 'personal',
      sub: email,
      jti: crypto.randomUUID(),
      iat: now,
      exp: now + PERSONAL_TOKEN_TTL_SEC,
    },
    secret,
  );
}

export function createDashboardSessionToken(
  email: string,
  role: 'admin' | 'user',
  secret: string,
): string {
  const now = Math.floor(Date.now() / 1000);
  return signToken(
    {
      typ: 'dash_session',
      sub: email,
      role,
      login_at: new Date().toISOString(),
      exp: now + DASH_SESSION_TTL_SEC,
    },
    secret,
  );
}

export function verifyDashboardSessionToken(
  token: string,
  secret: string,
): { email: string; role: 'admin' | 'user'; loginAt: string } | null {
  const payload = verifySignedToken<DashboardSessionPayload>(token, secret, 'dash_session');
  if (!payload) return null;
  return { email: payload.sub, role: payload.role, loginAt: payload.login_at };
}

export function verifyBearerToken(token: string, env: EnvConfig): boolean {
  if (!token) return false;
  if (timingSafeEqualStr(token, env.MCP_SECRET_TOKEN)) {
    return true;
  }
  const oauthPayload = verifySignedToken<AccessTokenPayload>(
    token,
    env.MCP_SECRET_TOKEN,
    'access',
  );
  if (oauthPayload !== null) {
    return true;
  }
  const personalPayload = verifySignedToken<PersonalTokenPayload>(
    token,
    env.MCP_SECRET_TOKEN,
    'personal',
  );
  return personalPayload !== null;
}

export async function verifyBearerTokenWithRevocation(
  token: string,
  env: EnvConfig,
): Promise<boolean> {
  const ctx = await resolveBearerAuthContext(token, env);
  return ctx.valid;
}

export async function resolveBearerAuthContext(
  token: string,
  env: EnvConfig,
): Promise<{ valid: boolean; userId: string | null }> {
  if (!token) return { valid: false, userId: null };

  if (timingSafeEqualStr(token, env.MCP_SECRET_TOKEN)) {
    return { valid: true, userId: 'admin@mcp.nour.web.id' };
  }

  const personalPayload = verifySignedToken<PersonalTokenPayload>(
    token,
    env.MCP_SECRET_TOKEN,
    'personal',
  );
  if (personalPayload) {
    const revoked = await getDatabase().isTokenRevoked(hashToken(token));
    if (revoked) return { valid: false, userId: null };
    return { valid: true, userId: personalPayload.sub };
  }

  const oauthPayload = verifySignedToken<AccessTokenPayload>(
    token,
    env.MCP_SECRET_TOKEN,
    'access',
  );
  if (oauthPayload) {
    return { valid: true, userId: oauthPayload.sub || oauthPayload.client_id };
  }

  return { valid: false, userId: null };
}

export function escapeHtmlAttr(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/"/g, '&quot;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function renderAuthorizeHtml(params: {
  clientId: string;
  redirectUri: string;
  state: string;
  codeChallenge: string;
  codeChallengeMethod: string;
  scope: string;
  signedInEmail?: string;
  error?: string;
}): string {
  const errorBanner = params.error
    ? `<div style="background:rgba(220,38,38,0.1);border:1px solid rgba(220,38,38,0.3);color:#dc2626;padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:13px;">${escapeHtmlAttr(params.error)}</div>`
    : '';

  const authSection = params.signedInEmail
    ? `
      <div style="background:rgba(22,163,74,0.1);border:1px solid rgba(22,163,74,0.3);color:#15803d;padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:13px;">
        <span data-i18n-en="Signed in as" data-i18n-id="Masuk sebagai">Signed in as</span>
        <strong>${escapeHtmlAttr(params.signedInEmail)}</strong>
      </div>
      <button type="submit" style="width:100%;padding:11px 16px;border:none;border-radius:8px;background:#2563eb;color:#ffffff;font-size:14px;font-weight:600;cursor:pointer;" data-i18n-en="Approve &amp; Connect" data-i18n-id="Setujui &amp; Hubungkan">Approve &amp; Connect</button>
    `
    : `
      <a href="/dashboard" target="_blank" rel="noopener noreferrer" style="display:flex;align-items:center;justify-content:center;gap:8px;width:100%;box-sizing:border-box;padding:10px 14px;border-radius:8px;border:1px solid var(--border);background:var(--bg);color:var(--text);text-decoration:none;font-size:13px;font-weight:600;margin-bottom:12px;" data-i18n-en="Open Dashboard to Sign In (Google / Email) ↗" data-i18n-id="Buka Dashboard untuk Login (Google / Email) ↗">Open Dashboard to Sign In (Google / Email) ↗</a>
      <p style="margin:0 0 12px;font-size:12px;color:var(--muted);line-height:1.5;" data-i18n-en="Sign in on the Dashboard first and refresh this page, or paste your Personal Access Token below:" data-i18n-id="Login di Dashboard terlebih dahulu lalu refresh halaman ini, atau tempel Personal Access Token Anda di bawah:">Sign in on the Dashboard first and refresh this page, or paste your Personal Access Token below:</p>
      <label for="admin_token" style="display:block;font-size:13px;font-weight:600;margin-bottom:6px;color:var(--text);" data-i18n-en="Personal Access Token" data-i18n-id="Personal Access Token">Personal Access Token</label>
      <input
        id="admin_token"
        name="admin_token"
        type="password"
        required
        autocomplete="current-password"
        placeholder="Paste your token from /dashboard"
        style="width:100%;box-sizing:border-box;padding:10px 12px;border-radius:8px;border:1px solid var(--border);background:var(--bg);color:var(--text);font-size:14px;margin-bottom:16px;"
      />
      <button type="submit" style="width:100%;padding:11px 16px;border:none;border-radius:8px;background:#2563eb;color:#ffffff;font-size:14px;font-weight:600;cursor:pointer;" data-i18n-en="Approve &amp; Continue" data-i18n-id="Setujui &amp; Lanjutkan">Approve &amp; Continue</button>
    `;

  return `<!DOCTYPE html>
<html lang="en" data-theme="light">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Authorize Personal MCP Hub</title>
  <link rel="icon" type="image/png" href="/icon.png" />
  <style>
    :root, [data-theme="light"] { --bg: #f8fafc; --card: #ffffff; --text: #0f172a; --muted: #475569; --border: #cbd5e1; }
    [data-theme="dark"] { --bg: #0f172a; --card: #1e293b; --text: #f8fafc; --muted: #94a3b8; --border: #334155; }
    body { font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); display: flex; align-items: center; justify-content: center; min-height: 100vh; margin: 0; padding: 16px; }
  </style>
</head>
<body>
  <div style="background:var(--card);border:1px solid var(--border);border-radius:12px;max-width:440px;width:100%;padding:24px;box-shadow:0 10px 30px rgba(0,0,0,0.08);">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:14px;">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP" width="28" height="28" style="border-radius:6px;" />
        <h1 style="margin:0;font-size:18px;color:var(--text);" data-i18n-en="Authorize Personal MCP Hub" data-i18n-id="Otorisasi Personal MCP Hub">Authorize Personal MCP Hub</h1>
      </div>
      <button type="button" onclick="toggleLang()" id="lang-btn" style="padding:4px 8px;border-radius:6px;border:1px solid var(--border);background:var(--bg);color:var(--text);font-size:12px;font-weight:600;cursor:pointer;">ID</button>
    </div>
    <p style="margin:0 0 18px;font-size:14px;color:var(--muted);line-height:1.5;">
      <span data-i18n-en="Application" data-i18n-id="Aplikasi">Application</span>
      <strong style="color:var(--text);">${escapeHtmlAttr(params.clientId)}</strong>
      <span data-i18n-en="is requesting access to your MCP Hub tools." data-i18n-id="meminta izin akses ke tools MCP Hub Anda.">is requesting access to your MCP Hub tools.</span>
    </p>
    ${errorBanner}
    <form method="POST" action="/oauth/authorize">
      <input type="hidden" name="client_id" value="${escapeHtmlAttr(params.clientId)}" />
      <input type="hidden" name="redirect_uri" value="${escapeHtmlAttr(params.redirectUri)}" />
      <input type="hidden" name="state" value="${escapeHtmlAttr(params.state)}" />
      <input type="hidden" name="code_challenge" value="${escapeHtmlAttr(params.codeChallenge)}" />
      <input type="hidden" name="code_challenge_method" value="${escapeHtmlAttr(params.codeChallengeMethod)}" />
      <input type="hidden" name="scope" value="${escapeHtmlAttr(params.scope)}" />
      ${authSection}
    </form>
  </div>
  <script>
    (function() {
      var t = localStorage.getItem('mcp-theme') || 'light';
      document.documentElement.setAttribute('data-theme', t);
      var lang = localStorage.getItem('mcp-lang') || 'en';
      applyLang(lang);
    })();
    function applyLang(lang) {
      document.documentElement.lang = lang;
      var els = document.querySelectorAll('[data-i18n-en]');
      for (var i = 0; i < els.length; i++) {
        var val = els[i].getAttribute(lang === 'id' ? 'data-i18n-id' : 'data-i18n-en');
        if (val) els[i].textContent = val;
      }
      var btn = document.getElementById('lang-btn');
      if (btn) btn.textContent = lang === 'id' ? 'EN' : 'ID';
    }
    function toggleLang() {
      var next = (document.documentElement.lang || 'en') === 'id' ? 'en' : 'id';
      localStorage.setItem('mcp-lang', next);
      applyLang(next);
    }
  </script>
</body>
</html>`;
}

function parseBasicAuthHeader(authHeader: string | undefined): {
  clientId?: string;
  clientSecret?: string;
} {
  if (!authHeader || !authHeader.startsWith('Basic ')) {
    return {};
  }
  try {
    const decoded = Buffer.from(authHeader.slice(6).trim(), 'base64').toString('utf8');
    const sep = decoded.indexOf(':');
    if (sep < 0) return {};
    return {
      clientId: decodeURIComponent(decoded.slice(0, sep)),
      clientSecret: decodeURIComponent(decoded.slice(sep + 1)),
    };
  } catch {
    return {};
  }
}

export function createOAuthRouter(): Hono<{ Bindings: HttpBindings }> {
  const router = new Hono<{ Bindings: HttpBindings }>();

  // 1. RFC 9728 — OAuth Protected Resource Metadata
  const protectedResourceHandler = (c: {
    req: { path: string };
    json: (data: unknown) => Response;
  }) => {
    const baseUrl = getEnv().PUBLIC_BASE_URL;
    const isOAuthSubpath = c.req.path.endsWith('/mcp/oauth');
    return c.json({
      resource: isOAuthSubpath ? `${baseUrl}/mcp/oauth` : `${baseUrl}/mcp`,
      authorization_servers: [baseUrl],
      bearer_methods_supported: ['header'],
    });
  };

  router.get('/.well-known/oauth-protected-resource', protectedResourceHandler);
  router.get('/.well-known/oauth-protected-resource/mcp', protectedResourceHandler);
  router.get('/.well-known/oauth-protected-resource/mcp/oauth', protectedResourceHandler);

  // 2. RFC 8414 & OIDC Discovery — OAuth Authorization Server Metadata
  const authServerMetadataHandler = (c: { json: (data: unknown) => Response }) => {
    const baseUrl = getEnv().PUBLIC_BASE_URL;
    return c.json({
      issuer: baseUrl,
      authorization_endpoint: `${baseUrl}/oauth/authorize`,
      token_endpoint: `${baseUrl}/oauth/token`,
      registration_endpoint: `${baseUrl}/oauth/register`,
      logo_uri: `${baseUrl}/icon.png`,
      response_types_supported: ['code'],
      grant_types_supported: ['authorization_code', 'refresh_token'],
      code_challenge_methods_supported: ['S256'],
      token_endpoint_auth_methods_supported: [
        'client_secret_post',
        'client_secret_basic',
        'none',
      ],
    });
  };

  router.get('/.well-known/oauth-authorization-server', authServerMetadataHandler);
  router.get('/.well-known/openid-configuration', authServerMetadataHandler);

  // 3. RFC 7591 — Dynamic Client Registration (stateless HMAC-backed)
  router.post('/oauth/register', async (c) => {
    const env = getEnv();
    let body: Record<string, unknown> = {};
    try {
      body = (await c.req.json()) as Record<string, unknown>;
    } catch {
      return c.json({ error: 'invalid_client_metadata', error_description: 'Invalid JSON' }, 400);
    }

    const clientId = `dyn_${crypto.randomUUID()}`;
    const clientSecret = deriveDynamicClientSecret(clientId, env.MCP_SECRET_TOKEN);

    return c.json(
      {
        client_id: clientId,
        client_secret: clientSecret,
        client_id_issued_at: Math.floor(Date.now() / 1000),
        client_secret_expires_at: 0,
        client_name: typeof body.client_name === 'string' ? body.client_name : 'MCP Client',
        redirect_uris: Array.isArray(body.redirect_uris) ? body.redirect_uris : [],
        grant_types: ['authorization_code', 'refresh_token'],
        response_types: ['code'],
        token_endpoint_auth_method:
          typeof body.token_endpoint_auth_method === 'string'
            ? body.token_endpoint_auth_method
            : 'client_secret_post',
      },
      201,
    );
  });

  // 4. GET /oauth/authorize — Render halaman persetujuan
  router.get('/oauth/authorize', (c) => {
    const env = getEnv();
    const responseType = c.req.query('response_type') ?? '';
    const clientId = c.req.query('client_id') ?? '';
    const redirectUri = c.req.query('redirect_uri') ?? '';
    const state = c.req.query('state') ?? '';
    const codeChallenge = c.req.query('code_challenge') ?? '';
    const codeChallengeMethod = c.req.query('code_challenge_method') ?? '';
    const scope = c.req.query('scope') ?? 'mcp:tools';

    if (responseType !== 'code') {
      return c.json({ error: 'unsupported_response_type' }, 400);
    }
    if (!isAllowedClientId(clientId, env)) {
      return c.json({ error: 'unauthorized_client' }, 400);
    }
    try {
      const parsed = new URL(redirectUri);
      if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') {
        return c.json({ error: 'invalid_redirect_uri' }, 400);
      }
    } catch {
      return c.json({ error: 'invalid_redirect_uri' }, 400);
    }
    if (codeChallenge && codeChallengeMethod !== 'S256') {
      return c.json({ error: 'invalid_request', error_description: 'Only S256 PKCE is supported' }, 400);
    }

    const sessionCookie = getCookie(c, 'mcp_dash_session') ?? '';
    const session = sessionCookie
      ? verifyDashboardSessionToken(sessionCookie, env.MCP_SECRET_TOKEN)
      : null;

    return c.html(
      renderAuthorizeHtml({
        clientId,
        redirectUri,
        state,
        codeChallenge,
        codeChallengeMethod,
        scope,
        signedInEmail: session?.email,
      }),
    );
  });

  // 5. POST /oauth/authorize — Verifikasi session user, Personal Access Token, atau admin passphrase
  router.post('/oauth/authorize', async (c) => {
    const env = getEnv();
    const contentType = c.req.header('content-type') ?? '';
    let form: Record<string, string> = {};

    if (contentType.includes('application/json')) {
      form = (await c.req.json()) as Record<string, string>;
    } else {
      const body = await c.req.parseBody();
      for (const [k, v] of Object.entries(body)) {
        if (typeof v === 'string') form[k] = v;
      }
    }

    const clientId = form.client_id ?? '';
    const redirectUri = form.redirect_uri ?? '';
    const state = form.state ?? '';
    const codeChallenge = form.code_challenge ?? '';
    const codeChallengeMethod = form.code_challenge_method ?? '';
    const scope = form.scope ?? 'mcp:tools';
    const adminToken = (form.admin_token ?? '').trim();

    if (!isAllowedClientId(clientId, env)) {
      return c.json({ error: 'unauthorized_client' }, 400);
    }

    const sessionCookie = getCookie(c, 'mcp_dash_session') ?? '';
    const session = sessionCookie
      ? verifyDashboardSessionToken(sessionCookie, env.MCP_SECRET_TOKEN)
      : null;

    let authorizedSub: string | null = null;
    if (adminToken) {
      if (timingSafeEqualStr(adminToken, env.MCP_SECRET_TOKEN)) {
        authorizedSub = 'admin@mcp.nour.web.id';
      } else {
        const personalPayload = verifySignedToken<PersonalTokenPayload>(
          adminToken,
          env.MCP_SECRET_TOKEN,
          'personal',
        );
        if (personalPayload) {
          const revoked = await getDatabase().isTokenRevoked(hashToken(adminToken));
          if (!revoked) {
            authorizedSub = personalPayload.sub;
          }
        }
      }
    } else if (session) {
      authorizedSub = session.email;
    }

    if (!authorizedSub) {
      return c.html(
        renderAuthorizeHtml({
          clientId,
          redirectUri,
          state,
          codeChallenge,
          codeChallengeMethod,
          scope,
          signedInEmail: session?.email,
          error: 'Invalid token. Please sign in at /dashboard or enter a valid Personal Access Token.',
        }),
        403,
      );
    }

    let redirectTarget: URL;
    try {
      redirectTarget = new URL(redirectUri);
    } catch {
      return c.json({ error: 'invalid_redirect_uri' }, 400);
    }

    const now = Math.floor(Date.now() / 1000);
    const code = signToken(
      {
        typ: 'auth_code',
        client_id: clientId,
        sub: authorizedSub,
        redirect_uri: redirectUri,
        ...(codeChallenge ? { code_challenge: codeChallenge } : {}),
        ...(codeChallengeMethod ? { code_challenge_method: codeChallengeMethod } : {}),
        scope,
        exp: now + AUTH_CODE_TTL_SEC,
      },
      env.MCP_SECRET_TOKEN,
    );

    redirectTarget.searchParams.set('code', code);
    if (state) {
      redirectTarget.searchParams.set('state', state);
    }

    return c.redirect(redirectTarget.toString(), 302);
  });

  // 6. POST /oauth/token — Exchange authorization_code / refresh_token
  router.post('/oauth/token', async (c) => {
    const env = getEnv();
    const contentType = c.req.header('content-type') ?? '';
    let params: Record<string, string> = {};

    if (contentType.includes('application/json')) {
      const json = (await c.req.json()) as Record<string, unknown>;
      for (const [k, v] of Object.entries(json)) {
        if (typeof v === 'string') params[k] = v;
      }
    } else {
      const body = await c.req.parseBody();
      for (const [k, v] of Object.entries(body)) {
        if (typeof v === 'string') params[k] = v;
      }
    }

    const basic = parseBasicAuthHeader(c.req.header('authorization'));
    const clientId = basic.clientId ?? params.client_id ?? '';
    const clientSecret = basic.clientSecret ?? params.client_secret;
    const grantType = params.grant_type ?? '';

    c.header('Cache-Control', 'no-store');
    c.header('Pragma', 'no-cache');

    if (grantType === 'authorization_code') {
      const code = params.code ?? '';
      const redirectUri = params.redirect_uri ?? '';
      const codeVerifier = params.code_verifier ?? '';

      const payload = verifySignedToken<AuthCodePayload>(code, env.MCP_SECRET_TOKEN, 'auth_code');
      if (!payload) {
        return c.json({ error: 'invalid_grant', error_description: 'Invalid or expired code' }, 400);
      }

      if (payload.client_id !== clientId || payload.redirect_uri !== redirectUri) {
        return c.json({ error: 'invalid_grant', error_description: 'Client or redirect_uri mismatch' }, 400);
      }

      if (!validateClientCredentials(clientId, clientSecret, env)) {
        return c.json({ error: 'invalid_client' }, 401);
      }

      if (payload.code_challenge) {
        if (!codeVerifier) {
          return c.json({ error: 'invalid_grant', error_description: 'Missing code_verifier' }, 400);
        }
        const computedChallenge = crypto
          .createHash('sha256')
          .update(codeVerifier)
          .digest('base64url');
        if (!timingSafeEqualStr(computedChallenge, payload.code_challenge)) {
          return c.json({ error: 'invalid_grant', error_description: 'Invalid PKCE code_verifier' }, 400);
        }
      }

      const now = Math.floor(Date.now() / 1000);
      const accessToken = signToken(
        {
          typ: 'access',
          client_id: clientId,
          ...(payload.sub ? { sub: payload.sub } : {}),
          scope: payload.scope,
          exp: now + ACCESS_TOKEN_TTL_SEC,
        },
        env.MCP_SECRET_TOKEN,
      );
      const refreshToken = signToken(
        {
          typ: 'refresh',
          client_id: clientId,
          ...(payload.sub ? { sub: payload.sub } : {}),
          scope: payload.scope,
          exp: now + REFRESH_TOKEN_TTL_SEC,
        },
        env.MCP_SECRET_TOKEN,
      );

      return c.json({
        access_token: accessToken,
        token_type: 'Bearer',
        expires_in: ACCESS_TOKEN_TTL_SEC,
        refresh_token: refreshToken,
        scope: payload.scope ?? 'mcp:tools',
      });
    }

    if (grantType === 'refresh_token') {
      const incomingRefresh = params.refresh_token ?? '';
      const payload = verifySignedToken<RefreshTokenPayload>(
        incomingRefresh,
        env.MCP_SECRET_TOKEN,
        'refresh',
      );
      if (!payload) {
        return c.json(
          { error: 'invalid_grant', error_description: 'Invalid or expired refresh_token' },
          400,
        );
      }

      const effectiveClientId = clientId || payload.client_id;
      if (effectiveClientId !== payload.client_id) {
        return c.json({ error: 'invalid_grant', error_description: 'Client mismatch' }, 400);
      }
      if (!validateClientCredentials(effectiveClientId, clientSecret, env)) {
        return c.json({ error: 'invalid_client' }, 401);
      }

      const now = Math.floor(Date.now() / 1000);
      const accessToken = signToken(
        {
          typ: 'access',
          client_id: effectiveClientId,
          ...(payload.sub ? { sub: payload.sub } : {}),
          scope: payload.scope,
          exp: now + ACCESS_TOKEN_TTL_SEC,
        },
        env.MCP_SECRET_TOKEN,
      );
      const refreshToken = signToken(
        {
          typ: 'refresh',
          client_id: effectiveClientId,
          ...(payload.sub ? { sub: payload.sub } : {}),
          scope: payload.scope,
          exp: now + REFRESH_TOKEN_TTL_SEC,
        },
        env.MCP_SECRET_TOKEN,
      );

      return c.json({
        access_token: accessToken,
        token_type: 'Bearer',
        expires_in: ACCESS_TOKEN_TTL_SEC,
        refresh_token: refreshToken,
        scope: payload.scope ?? 'mcp:tools',
      });
    }

    return c.json({ error: 'unsupported_grant_type' }, 400);
  });

  return router;
}
