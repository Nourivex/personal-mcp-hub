import 'dotenv/config';
import { z } from 'zod';

const envSchema = z.object({
  PORT: z.coerce.number().int().positive().default(3000),
  NODE_ENV: z.enum(['development', 'production', 'test']).default('production'),

  // Security & OAuth 2.1
  PUBLIC_BASE_URL: z
    .string()
    .optional()
    .transform((val) => {
      const trimmed = val?.trim();
      if (!trimmed) return 'http://localhost:3000';
      return trimmed.replace(/\/+$/, '');
    }),
  MCP_SECRET_TOKEN: z.string().min(16, 'MCP_SECRET_TOKEN must be at least 16 characters'),
  CONFIG_ENCRYPTION_KEY: z.string().optional().default(''),
  MCP_OAUTH_CLIENT_ID: z.string().optional().default(''),
  MCP_OAUTH_CLIENT_SECRET: z.string().optional().default(''),

  // Telegram Bot
  TELEGRAM_BOT_TOKEN: z.string().min(1, 'TELEGRAM_BOT_TOKEN is required'),
  TELEGRAM_ALLOWED_CHAT_ID: z.string().min(1, 'TELEGRAM_ALLOWED_CHAT_ID is required'),
  TELEGRAM_WEBHOOK_SECRET: z.string().min(8, 'TELEGRAM_WEBHOOK_SECRET must be at least 8 characters'),

  // Supabase (PostgreSQL) — gunakan Service Role Key di server agar bebas hambatan RLS
  SUPABASE_URL: z.string().url('SUPABASE_URL must be a valid URL'),
  SUPABASE_ANON_KEY: z.string().optional().default(''),
  SUPABASE_SERVICE_ROLE_KEY: z.string().min(1, 'SUPABASE_SERVICE_ROLE_KEY is required'),

  // Public Rate Limiting
  MCP_RATE_LIMIT_MAX: z.coerce.number().int().positive().default(60),
  MCP_RATE_LIMIT_WINDOW_MS: z.coerce.number().int().positive().default(60_000),

  // Infrastructure & Monitoring
  N8N_BASE_URL: z.string().url().default('http://n8n:5678'),
  MONITORED_URLS: z
    .string()
    .default('')
    .transform((val) =>
      val
        .split(',')
        .map((u) => u.trim())
        .filter((u) => u.length > 0),
    ),
});

export type EnvConfig = z.infer<typeof envSchema>;

export function loadEnv(raw: NodeJS.ProcessEnv = process.env): EnvConfig {
  const parsed = envSchema.safeParse(raw);
  if (!parsed.success) {
    const formatted = parsed.error.issues
      .map((issue) => `  - ${issue.path.join('.')}: ${issue.message}`)
      .join('\n');
    throw new Error(`Invalid environment configuration:\n${formatted}`);
  }
  return parsed.data;
}

let cachedEnv: EnvConfig | null = null;

export function getEnv(): EnvConfig {
  if (!cachedEnv) {
    cachedEnv = loadEnv();
  }
  return cachedEnv;
}

export function resetEnvCache(): void {
  cachedEnv = null;
}
