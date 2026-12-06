import tls from 'node:tls';
import type { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { z } from 'zod';
import { getEnv } from '../config/env.js';
import { getUserVaultConfig } from '../services/vault.js';

interface SslInfo {
  valid: boolean;
  expires_at: string | null;
  days_remaining: number | null;
  error?: string;
}

interface HealthCheckResult {
  url: string;
  ok: boolean;
  status_code: number | null;
  latency_ms: number;
  ssl: SslInfo | null;
  error?: string;
}

function checkSslCertificate(hostname: string, port = 443): Promise<SslInfo> {
  return new Promise((resolve) => {
    const socket = tls.connect(
      {
        host: hostname,
        port,
        servername: hostname,
        rejectUnauthorized: false,
      },
      () => {
        try {
          const cert = socket.getPeerCertificate();
          if (!cert || !cert.valid_to) {
            resolve({ valid: false, expires_at: null, days_remaining: null, error: 'No certificate' });
            socket.end();
            return;
          }
          const expiresMs = Date.parse(cert.valid_to);
          const daysRemaining = Math.floor((expiresMs - Date.now()) / (1000 * 60 * 60 * 24));
          resolve({
            valid: socket.authorized && daysRemaining >= 0,
            expires_at: new Date(expiresMs).toISOString(),
            days_remaining: daysRemaining,
          });
        } catch (err) {
          resolve({
            valid: false,
            expires_at: null,
            days_remaining: null,
            error: err instanceof Error ? err.message : String(err),
          });
        } finally {
          socket.end();
        }
      },
    );

    socket.setTimeout(5000, () => {
      socket.destroy();
      resolve({ valid: false, expires_at: null, days_remaining: null, error: 'TLS timeout' });
    });

    socket.on('error', (err) => {
      resolve({ valid: false, expires_at: null, days_remaining: null, error: err.message });
    });
  });
}

async function checkSingleTarget(targetUrl: string): Promise<HealthCheckResult> {
  const start = performance.now();
  const parsed = new URL(targetUrl);
  let statusCode: number | null = null;
  let ok = false;
  let errorMsg: string | undefined;

  try {
    const res = await fetch(targetUrl, {
      method: 'GET',
      redirect: 'follow',
      signal: AbortSignal.timeout(10_000),
    });
    statusCode = res.status;
    ok = res.ok;
  } catch (err) {
    errorMsg = err instanceof Error ? err.message : String(err);
  }

  const latencyMs = Math.round(performance.now() - start);
  const ssl =
    parsed.protocol === 'https:'
      ? await checkSslCertificate(parsed.hostname, parsed.port ? Number(parsed.port) : 443)
      : null;

  return {
    url: targetUrl,
    ok,
    status_code: statusCode,
    latency_ms: latencyMs,
    ssl,
    ...(errorMsg ? { error: errorMsg } : {}),
  };
}

export function registerPublicInfraTools(server: McpServer, userId: string | null = null): void {
  server.tool(
    'check_services_health',
    'Memeriksa status HTTP, waktu respons (ms), dan validitas sertifikat SSL dari daftar layanan web/API.',
    {
      targets: z
        .array(z.string().url())
        .optional()
        .describe('Daftar URL target; jika kosong menggunakan MONITORED_URLS dari profil /dashboard Anda'),
    },
    async ({ targets }) => {
      const env = getEnv();
      let urls = targets && targets.length > 0 ? targets : [];

      if (urls.length === 0 && userId) {
        const cfg = await getUserVaultConfig(userId, env);
        urls = cfg?.monitored_urls ?? [];
      }

      if (urls.length === 0) {
        return {
          content: [
            {
              type: 'text',
              text: JSON.stringify({
                checked: 0,
                message: `Tidak ada URL target. Berikan parameter targets secara langsung atau atur MONITORED_URLS di ${env.PUBLIC_BASE_URL}/dashboard.`,
                results: [],
              }),
            },
          ],
        };
      }

      const results = await Promise.all(urls.map((u) => checkSingleTarget(u)));

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                checked: results.length,
                healthy: results.filter((r) => r.ok).length,
                results,
              },
              null,
              2,
            ),
          },
        ],
      };
    },
  );
}

export function registerPrivateInfraTools(server: McpServer, userId: string | null = null): void {
  server.tool(
    'trigger_n8n_webhook',
    'Mengirimkan payload JSON terstruktur ke webhook n8n menggunakan konfigurasi terenkripsi dari /dashboard.',
    {
      webhook_path: z.string().min(1).describe('Path/ID webhook n8n yang terdaftar'),
      payload: z.record(z.any()).describe('Payload JSON yang dikirim ke webhook'),
    },
    async ({ webhook_path, payload }) => {
      const env = getEnv();
      const cfg = await getUserVaultConfig(userId, env);
      if (!cfg?.n8n_webhook_base_url) {
        return {
          isError: true,
          content: [
            {
              type: 'text',
              text: `Konfigurasi n8n (N8N_WEBHOOK_BASE_URL) belum diisi untuk akun Anda. Silakan atur di ${env.PUBLIC_BASE_URL}/dashboard terlebih dahulu.`,
            },
          ],
        };
      }

      const base = cfg.n8n_webhook_base_url.replace(/\/$/, '');
      const cleanPath = webhook_path.replace(/^\/+/, '');
      const targetUrl =
        cleanPath.startsWith('http://') || cleanPath.startsWith('https://')
          ? cleanPath
          : cleanPath.startsWith('webhook/')
            ? `${base}/${cleanPath}`
            : `${base}/webhook/${cleanPath}`;

      const headers: Record<string, string> = { 'Content-Type': 'application/json' };
      if (cfg.n8n_webhook_secret) {
        headers['X-Webhook-Secret'] = cfg.n8n_webhook_secret;
      }

      const res = await fetch(targetUrl, {
        method: 'POST',
        headers,
        body: JSON.stringify(payload),
        signal: AbortSignal.timeout(15_000),
      });

      const responseText = await res.text();
      let parsedBody: unknown = responseText;
      try {
        parsedBody = JSON.parse(responseText);
      } catch {
        // keep plain text
      }

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                url: targetUrl,
                status_code: res.status,
                ok: res.ok,
                response: parsedBody,
              },
              null,
              2,
            ),
          },
        ],
      };
    },
  );
}

export function registerInfraTools(server: McpServer): void {
  registerPublicInfraTools(server);
  registerPrivateInfraTools(server);
}
