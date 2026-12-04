import { getEnv } from '../config/env.js';
import type { McpDatabase } from './db.js';

const TELEGRAM_MAX_LENGTH = 4000;

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/**
 * Preserves valid Telegram HTML tags (b, strong, i, em, u, s, code, pre, blockquote, a href)
 * while escaping stray angle brackets and unsupported tags so Telegram Bot API never rejects the payload.
 */
export function sanitizeTelegramHtml(input: string): string {
  const placeholders: string[] = [];
  const token = (idx: number) => `\u0000TG_TAG_${idx}\u0000`;

  // Temporarily extract allowed Telegram tags
  const allowedTagRegex =
    /<(\/?)(b|strong|i|em|u|ins|s|strike|del|code|pre|blockquote)>|<a\s+href="(https?:\/\/[^"]+)"\s*>|<\/a>/gi;

  const protectedText = input.replace(allowedTagRegex, (match, slash, tagName, href) => {
    const idx = placeholders.length;
    if (href) {
      const safeHref = href.replace(/"/g, '&quot;');
      placeholders.push(`<a href="${safeHref}">`);
    } else if (tagName) {
      placeholders.push(`<${slash ?? ''}${tagName.toLowerCase()}>`);
    } else {
      placeholders.push('</a>');
    }
    return token(idx);
  });

  // Escape everything else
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

export interface SendTelegramOptions {
  title?: string;
  bodyHtml: string;
  disablePreview?: boolean;
  chatId?: string;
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
    const response = await fetch(
      `https://api.telegram.org/bot${env.TELEGRAM_BOT_TOKEN}/sendMessage`,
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
    );

    if (!response.ok) {
      const errText = await response.text();
      throw new Error(`Telegram API error (${response.status}): ${errText}`);
    }

    const data = (await response.json()) as {
      ok: boolean;
      result?: { message_id: number };
      description?: string;
    };

    if (!data.ok || !data.result) {
      throw new Error(`Telegram API returned ok=false: ${data.description ?? 'Unknown error'}`);
    }

    messageIds.push(data.result.message_id);
  }

  return {
    chunksSent: chunks.length,
    messageIds,
  };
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
