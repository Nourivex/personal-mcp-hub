import { getEnv } from '../config/env.js';
import type { McpDatabase } from './db.js';

const TELEGRAM_MAX_LENGTH = 4000;
const TELEGRAM_REQUEST_TIMEOUT_MS = 15_000;
const TELEGRAM_MAX_RETRIES = 3;
const TELEGRAM_BASE_BACKOFF_MS = 500;

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/**
 * Preserves valid Telegram HTML tags (b, strong, i, em, u, ins, s, strike, del, code,
 * <code class="language-...">, pre, blockquote, tg-spoiler, a href)
 * while converting <br>/<p> to newlines and escaping stray angle brackets/unsupported tags.
 */
export function sanitizeTelegramHtml(input: string): string {
  // Convert HTML line/paragraph breaks to standard newlines (Telegram HTML does not support <br> or <p>)
  const normalized = input
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/p>/gi, '\n')
    .replace(/<p(?:\s[^>]*)?>/gi, '');

  const placeholders: string[] = [];
  const token = (idx: number) => `\u0000TG_TAG_${idx}\u0000`;

  // Temporarily extract allowed Telegram tags (including <code class="language-...">)
  const allowedTagRegex =
    /<(\/?)(b|strong|i|em|u|ins|s|strike|del|code|pre|blockquote|tg-spoiler)>|<code\s+class=["']language-([a-zA-Z0-9_+-]+)["']\s*>|<a\s+href=["'](https?:\/\/[^"']+)["']\s*>|<\/a>/gi;

  const protectedText = normalized.replace(
    allowedTagRegex,
    (_match, slash, tagName, codeLang, href) => {
      const idx = placeholders.length;
      if (href) {
        const safeHref = href.replace(/"/g, '&quot;');
        placeholders.push(`<a href="${safeHref}">`);
      } else if (codeLang) {
        placeholders.push(`<code class="language-${codeLang}">`);
      } else if (tagName) {
        placeholders.push(`<${slash ?? ''}${tagName.toLowerCase()}>`);
      } else {
        placeholders.push('</a>');
      }
      return token(idx);
    },
  );

  // Escape everything else (including <, >, & inside <pre><code>...</code></pre>)
  const escaped = protectedText
    .replace(/&(?!(amp|lt|gt|quot);)/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');

  // Restore allowed tags
  return escaped.replace(/\u0000TG_TAG_(\d+)\u0000/g, (_, idxStr) => {
    return placeholders[Number(idxStr)] ?? '';
  });
}

export function chunkTelegramMessage(text: string, maxLength = TELEGRAM_MAX_LENGTH): string[] {
  if (text.length <= maxLength) {
    return [text];
  }

  const chunks: string[] = [];
  let remaining = text;

  while (remaining.length > 0) {
    if (remaining.length <= maxLength) {
      chunks.push(remaining);
      break;
    }

    let splitAt = remaining.lastIndexOf('\n', maxLength);
    if (splitAt <= 0) {
      splitAt = remaining.lastIndexOf(' ', maxLength);
    }
    if (splitAt <= 0) {
      splitAt = maxLength;
    }

    chunks.push(remaining.slice(0, splitAt).trimEnd());
    remaining = remaining.slice(splitAt).trimStart();
  }

  return chunks.filter((c) => c.length > 0);
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function callTelegramApi<T>(
  method: string,
  init: RequestInit,
  botTokenOverride?: string,
): Promise<T> {
  const env = getEnv();
  const token = botTokenOverride ?? env.TELEGRAM_BOT_TOKEN;
  const url = `https://api.telegram.org/bot${token}/${method}`;
  let lastError: Error | null = null;

  for (let attempt = 1; attempt <= TELEGRAM_MAX_RETRIES; attempt++) {
    try {
      const response = await fetch(url, {
        ...init,
        signal: AbortSignal.timeout(TELEGRAM_REQUEST_TIMEOUT_MS),
      });

      if (!response.ok) {
        const errText = await response.text();
        const isRetryableStatus = response.status === 429 || response.status >= 500;
        const err = new Error(`Telegram API error (${response.status}): ${errText}`);
        if (isRetryableStatus && attempt < TELEGRAM_MAX_RETRIES) {
          lastError = err;
          await sleep(TELEGRAM_BASE_BACKOFF_MS * 2 ** (attempt - 1));
          continue;
        }
        throw err;
      }

      const data = (await response.json()) as {
        ok: boolean;
        result?: T;
        description?: string;
      };

      if (!data.ok || data.result === undefined) {
        throw new Error(`Telegram API returned ok=false: ${data.description ?? 'Unknown error'}`);
      }

      return data.result;
    } catch (error) {
      const err = error instanceof Error ? error : new Error(String(error));
      const isHttpClientError =
        err.message.startsWith('Telegram API error (4') && !err.message.includes('(429)');
      const isApiLogicError = err.message.startsWith('Telegram API returned ok=false');

      if (isHttpClientError || isApiLogicError || attempt >= TELEGRAM_MAX_RETRIES) {
        throw err;
      }

      lastError = err;
      await sleep(TELEGRAM_BASE_BACKOFF_MS * 2 ** (attempt - 1));
    }
  }

  throw lastError ?? new Error(`Telegram API ${method} failed after ${TELEGRAM_MAX_RETRIES} attempts`);
}

function decodeBase64Input(
  rawBase64: string,
  defaultMime: string,
): { buffer: Buffer; mimeType: string } {
  const match = rawBase64.match(/^data:([^;]+);base64,(.+)$/s);
  if (match && match[1] && match[2]) {
    return {
      mimeType: match[1],
      buffer: Buffer.from(match[2], 'base64'),
    };
  }
  return {
    mimeType: defaultMime,
    buffer: Buffer.from(rawBase64, 'base64'),
  };
}

export interface SendTelegramOptions {
  title?: string;
  bodyHtml: string;
  disablePreview?: boolean;
  chatId?: string;
  botToken?: string;
}

export interface TelegramSendResult {
  chunksSent: number;
  messageIds: number[];
}

export async function sendTelegramMessage(
  options: SendTelegramOptions,
): Promise<TelegramSendResult> {
  const env = getEnv();
  const targetChatId = options.chatId ?? env.TELEGRAM_ALLOWED_CHAT_ID;
  const sanitizedBody = sanitizeTelegramHtml(options.bodyHtml);
  const fullMessage = options.title
    ? `<b>${escapeHtml(options.title)}</b>\n\n${sanitizedBody}`
    : sanitizedBody;

  const chunks = chunkTelegramMessage(fullMessage, TELEGRAM_MAX_LENGTH);
  const messageIds: number[] = [];

  for (const chunk of chunks) {
    const result = await callTelegramApi<{ message_id: number }>(
      'sendMessage',
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          chat_id: targetChatId,
          text: chunk,
          parse_mode: 'HTML',
          disable_web_page_preview: options.disablePreview ?? true,
        }),
      },
      options.botToken,
    );

    messageIds.push(result.message_id);
  }

  return {
    chunksSent: chunks.length,
    messageIds,
  };
}

export interface SendTelegramPhotoOptions {
  photoUrl?: string;
  base64Data?: string;
  caption?: string;
  disableNotification?: boolean;
  chatId?: string;
  botToken?: string;
}

export async function sendTelegramPhoto(
  options: SendTelegramPhotoOptions,
): Promise<{ message_id: number }> {
  if (!options.photoUrl && !options.base64Data) {
    throw new Error('Either photoUrl or base64Data must be provided');
  }

  const env = getEnv();
  const targetChatId = options.chatId ?? env.TELEGRAM_ALLOWED_CHAT_ID;
  const sanitizedCaption = options.caption ? sanitizeTelegramHtml(options.caption) : undefined;
  const disableNotification = options.disableNotification ?? false;

  if (options.base64Data) {
    const { buffer, mimeType } = decodeBase64Input(options.base64Data, 'image/png');
    const ext = mimeType.split('/')[1]?.split('+')[0] || 'png';
    const form = new FormData();
    form.append('chat_id', targetChatId);
    form.append('photo', new Blob([new Uint8Array(buffer)], { type: mimeType }), `image.${ext}`);
    if (sanitizedCaption) {
      form.append('caption', sanitizedCaption);
      form.append('parse_mode', 'HTML');
    }
    if (disableNotification) {
      form.append('disable_notification', 'true');
    }

    return callTelegramApi<{ message_id: number }>(
      'sendPhoto',
      {
        method: 'POST',
        body: form,
      },
      options.botToken,
    );
  }

  return callTelegramApi<{ message_id: number }>(
    'sendPhoto',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        chat_id: targetChatId,
        photo: options.photoUrl,
        ...(sanitizedCaption ? { caption: sanitizedCaption, parse_mode: 'HTML' } : {}),
        disable_notification: disableNotification,
      }),
    },
    options.botToken,
  );
}

export interface SendTelegramDocumentOptions {
  filename: string;
  content?: string;
  base64Data?: string;
  caption?: string;
  disableNotification?: boolean;
  chatId?: string;
  botToken?: string;
}

export async function sendTelegramDocument(
  options: SendTelegramDocumentOptions,
): Promise<{ message_id: number }> {
  if (options.content === undefined && !options.base64Data) {
    throw new Error('Either content or base64Data must be provided');
  }

  const env = getEnv();
  const targetChatId = options.chatId ?? env.TELEGRAM_ALLOWED_CHAT_ID;
  const sanitizedCaption = options.caption ? sanitizeTelegramHtml(options.caption) : undefined;
  const disableNotification = options.disableNotification ?? false;

  let blob: Blob;
  if (options.base64Data) {
    const { buffer, mimeType } = decodeBase64Input(options.base64Data, 'application/octet-stream');
    blob = new Blob([new Uint8Array(buffer)], { type: mimeType });
  } else {
    blob = new Blob([options.content ?? ''], { type: 'text/plain; charset=utf-8' });
  }

  const form = new FormData();
  form.append('chat_id', targetChatId);
  form.append('document', blob, options.filename);
  if (sanitizedCaption) {
    form.append('caption', sanitizedCaption);
    form.append('parse_mode', 'HTML');
  }
  if (disableNotification) {
    form.append('disable_notification', 'true');
  }

  return callTelegramApi<{ message_id: number }>(
    'sendDocument',
    {
      method: 'POST',
      body: form,
    },
    options.botToken,
  );
}

export interface TelegramUpdatePayload {
  update_id?: number;
  message?: {
    message_id: number;
    chat: { id: number | string };
    text?: string;
    caption?: string;
    reply_to_message?: {
      text?: string;
      caption?: string;
    };
  };
}

export async function handleTelegramWebhookUpdate(
  update: TelegramUpdatePayload,
  allowedChatId: string,
  db: McpDatabase,
): Promise<{ accepted: boolean; reason?: string }> {
  const msg = update.message;
  if (!msg) {
    return { accepted: false, reason: 'No message payload in update' };
  }

  const chatId = String(msg.chat.id);
  if (chatId !== String(allowedChatId)) {
    return { accepted: false, reason: 'Unauthorized chat_id' };
  }

  const rawText = (msg.text ?? msg.caption ?? '').trim();
  if (!rawText) {
    return { accepted: false, reason: 'Message has no text or caption' };
  }

  const replyToText = msg.reply_to_message
    ? (msg.reply_to_message.text ?? msg.reply_to_message.caption ?? '').trim()
    : '';

  const text = replyToText ? `[Reply to: ${replyToText}]\n${rawText}` : rawText;

  const inserted = await db.insertTelegramInboxMessage({
    telegram_msg_id: msg.message_id,
    text,
  });

  return {
    accepted: true,
    reason: inserted ? 'Stored in inbox' : 'Duplicate message ignored',
  };
}
