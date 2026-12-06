import crypto from 'node:crypto';
import type { EnvConfig } from '../config/env.js';
import { getDatabase } from './db.js';

export interface UserIntegrationConfig {
  telegram_bot_token?: string;
  telegram_chat_id?: string;
  n8n_webhook_base_url?: string;
  n8n_webhook_secret?: string;
  monitored_urls?: string[];
}

export interface MaskedUserIntegrationView {
  has_telegram_bot_token: boolean;
  telegram_bot_token_masked: string;
  telegram_chat_id: string;
  n8n_webhook_base_url: string;
  has_n8n_webhook_secret: boolean;
  n8n_webhook_secret_masked: string;
  monitored_urls_csv: string;
}

function deriveAesKey(masterSecret: string): Buffer {
  return crypto.createHash('sha256').update(masterSecret, 'utf8').digest();
}

export function resolveVaultMasterKey(env: EnvConfig): string {
  const dedicated = env.CONFIG_ENCRYPTION_KEY?.trim();
  if (dedicated && dedicated.length > 0) {
    return dedicated;
  }
  return `vault:${env.MCP_SECRET_TOKEN}`;
}

export function encryptSecret(plaintext: string, masterSecret: string): string {
  const key = deriveAesKey(masterSecret);
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv('aes-256-gcm', key, iv);
  const encrypted = Buffer.concat([cipher.update(plaintext, 'utf8'), cipher.final()]);
  const authTag = cipher.getAuthTag();
  return `v1:${iv.toString('base64url')}:${authTag.toString('base64url')}:${encrypted.toString('base64url')}`;
}

export function decryptSecret(payload: string, masterSecret: string): string {
  const parts = payload.split(':');
  if (parts.length !== 4 || parts[0] !== 'v1') {
    throw new Error('Invalid encrypted vault payload format');
  }
  const [, ivB64, tagB64, dataB64] = parts as [string, string, string, string];
  const key = deriveAesKey(masterSecret);
  const iv = Buffer.from(ivB64, 'base64url');
  const authTag = Buffer.from(tagB64, 'base64url');
  const encrypted = Buffer.from(dataB64, 'base64url');

  const decipher = crypto.createDecipheriv('aes-256-gcm', key, iv);
  decipher.setAuthTag(authTag);
  const decrypted = Buffer.concat([decipher.update(encrypted), decipher.final()]);
  return decrypted.toString('utf8');
}

export function maskSecret(plaintext?: string): string {
  const trimmed = plaintext?.trim() ?? '';
  if (!trimmed) return '';
  if (trimmed.length <= 4) return '••••••••';
  return `••••••••${trimmed.slice(-4)}`;
}

export function toMaskedVaultView(cfg: UserIntegrationConfig | null): MaskedUserIntegrationView {
  return {
    has_telegram_bot_token: Boolean(cfg?.telegram_bot_token),
    telegram_bot_token_masked: maskSecret(cfg?.telegram_bot_token),
    telegram_chat_id: cfg?.telegram_chat_id ?? '',
    n8n_webhook_base_url: cfg?.n8n_webhook_base_url ?? '',
    has_n8n_webhook_secret: Boolean(cfg?.n8n_webhook_secret),
    n8n_webhook_secret_masked: maskSecret(cfg?.n8n_webhook_secret),
    monitored_urls_csv: (cfg?.monitored_urls ?? []).join(', '),
  };
}

export async function getUserVaultConfig(
  userId: string | null | undefined,
  env: EnvConfig,
): Promise<UserIntegrationConfig | null> {
  if (!userId) return null;
  const encrypted = await getDatabase().getUserConfigEncrypted(userId);
  if (!encrypted) return null;

  const jsonStr = decryptSecret(encrypted, resolveVaultMasterKey(env));
  return JSON.parse(jsonStr) as UserIntegrationConfig;
}

export async function saveUserVaultConfig(
  userId: string,
  config: UserIntegrationConfig,
  env: EnvConfig,
): Promise<void> {
  const encrypted = encryptSecret(JSON.stringify(config), resolveVaultMasterKey(env));
  await getDatabase().upsertUserConfig(userId, encrypted);
}

export async function deleteUserVaultConfig(userId: string): Promise<boolean> {
  return getDatabase().deleteUserConfig(userId);
}
