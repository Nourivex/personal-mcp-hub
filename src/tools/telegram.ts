import type { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { z } from 'zod';
import { getEnv } from '../config/env.js';
import { getDatabase } from '../services/db.js';
import {
  sendTelegramDocument,
  sendTelegramMessage,
  sendTelegramPhoto,
} from '../services/telegramBot.js';
import { getUserVaultConfig } from '../services/vault.js';

async function resolveUserTelegramCredentials(userId: string | null): Promise<
  | { ok: true; botToken: string; chatId: string }
  | { ok: false; errorText: string }
> {
  const env = getEnv();
  const cfg = await getUserVaultConfig(userId, env);
  if (!cfg?.telegram_bot_token || !cfg?.telegram_chat_id) {
    return {
      ok: false,
      errorText: `Konfigurasi Telegram Bot (TELEGRAM_BOT_TOKEN & TELEGRAM_CHAT_ID) belum diisi untuk akun Anda. Silakan lengkapi di ${env.PUBLIC_BASE_URL}/dashboard terlebih dahulu.`,
    };
  }
  return {
    ok: true,
    botToken: cfg.telegram_bot_token,
    chatId: cfg.telegram_chat_id,
  };
}

export function registerTelegramTools(server: McpServer, userId: string | null = null): void {
  server.tool(
    'send_telegram_digest',
    'Mengirim pesan, ringkasan berita, atau notifikasi langsung ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard.',
    {
      title: z.string().min(1).describe('Judul utama pesan (diformat tebal)'),
      body_html: z
        .string()
        .min(1)
        .describe('Isi pesan menggunakan tag HTML Telegram yang valid (<b>, <i>, <code>, <pre>, <a href="...">)'),
      category: z
        .enum(['news', 'alert', 'blueprint', 'chat'])
        .default('chat')
        .describe('Kategori pesan'),
      disable_preview: z
        .boolean()
        .default(true)
        .describe('Nonaktifkan preview tautan di Telegram'),
      news_items: z
        .array(
          z.object({
            url: z.string().url(),
            title: z.string().min(1),
          }),
        )
        .optional()
        .describe('Daftar berita yang dikirim untuk dicatat ke riwayat anti-duplikasi'),
    },
    async ({ title, body_html, category, disable_preview, news_items }) => {
      const creds = await resolveUserTelegramCredentials(userId);
      if (!creds.ok) {
        return {
          isError: true,
          content: [{ type: 'text', text: creds.errorText }],
        };
      }

      const result = await sendTelegramMessage({
        title,
        bodyHtml: body_html,
        disablePreview: disable_preview,
        botToken: creds.botToken,
        chatId: creds.chatId,
      });

      let recordedNewsCount = 0;
      if (news_items && news_items.length > 0) {
        const db = getDatabase();
        recordedNewsCount = await db.insertSentNews(
          news_items.map((item) => ({
            url: item.url,
            title: item.title,
            category,
          })),
        );
      }

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                status: 'sent',
                chunks_sent: result.chunksSent,
                message_ids: result.messageIds,
                recorded_news_count: recordedNewsCount,
              },
              null,
              2,
            ),
          },
        ],
      };
    },
  );

  server.tool(
    'get_telegram_inbox',
    'Membaca pesan balasan atau catatan yang dikirim pengguna melalui bot Telegram sejak sesi terakhir.',
    {
      unread_only: z
        .boolean()
        .default(true)
        .describe('Hanya ambil pesan yang belum dibaca'),
      limit: z
        .number()
        .int()
        .min(1)
        .max(50)
        .default(10)
        .describe('Jumlah maksimum pesan yang diambil'),
      mark_as_read: z
        .boolean()
        .default(true)
        .describe('Tandai pesan yang diambil sebagai sudah dibaca'),
    },
    async ({ unread_only, limit, mark_as_read }) => {
      const creds = await resolveUserTelegramCredentials(userId);
      if (!creds.ok) {
        return {
          isError: true,
          content: [{ type: 'text', text: creds.errorText }],
        };
      }

      const db = getDatabase();
      const messages = await db.getTelegramInboxMessages({
        unreadOnly: unread_only,
        limit,
        markAsRead: mark_as_read,
      });

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                count: messages.length,
                messages,
              },
              null,
              2,
            ),
          },
        ],
      };
    },
  );

  server.tool(
    'send_telegram_photo',
    'Mengirim gambar (dari URL atau base64) ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard.',
    {
      photo_url: z.string().url().optional().describe('URL gambar publik yang akan dikirim'),
      base64_data: z.string().min(1).optional().describe('Data gambar dalam format base64 (atau data URI)'),
      caption: z.string().optional().describe('Caption opsional (mendukung tag HTML Telegram yang valid)'),
      disable_notification: z
        .boolean()
        .default(false)
        .describe('Kirim tanpa suara notifikasi'),
    },
    async ({ photo_url, base64_data, caption, disable_notification }) => {
      if (!photo_url && !base64_data) {
        return {
          isError: true,
          content: [
            {
              type: 'text',
              text: 'Validasi gagal: salah satu dari photo_url atau base64_data wajib diisi.',
            },
          ],
        };
      }

      const creds = await resolveUserTelegramCredentials(userId);
      if (!creds.ok) {
        return {
          isError: true,
          content: [{ type: 'text', text: creds.errorText }],
        };
      }

      const result = await sendTelegramPhoto({
        photoUrl: photo_url,
        base64Data: base64_data,
        caption,
        disableNotification: disable_notification,
        botToken: creds.botToken,
        chatId: creds.chatId,
      });

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                status: 'sent',
                message_id: result.message_id,
              },
              null,
              2,
            ),
          },
        ],
      };
    },
  );

  server.tool(
    'send_telegram_document',
    'Mengirim file dokumen/kode (dari string teks atau base64) ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard.',
    {
      filename: z.string().min(1).describe('Nama file beserta ekstensi, misal script.py atau report.md'),
      content: z.string().optional().describe('Isi file berupa teks atau kode'),
      base64_data: z.string().min(1).optional().describe('Isi file dalam format base64'),
      caption: z.string().optional().describe('Caption opsional (mendukung tag HTML Telegram yang valid)'),
    },
    async ({ filename, content, base64_data, caption }) => {
      if (content === undefined && !base64_data) {
        return {
          isError: true,
          content: [
            {
              type: 'text',
              text: 'Validasi gagal: salah satu dari content atau base64_data wajib diisi.',
            },
          ],
        };
      }

      const creds = await resolveUserTelegramCredentials(userId);
      if (!creds.ok) {
        return {
          isError: true,
          content: [{ type: 'text', text: creds.errorText }],
        };
      }

      const result = await sendTelegramDocument({
        filename,
        content,
        base64Data: base64_data,
        caption,
        botToken: creds.botToken,
        chatId: creds.chatId,
      });

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                status: 'sent',
                filename,
                message_id: result.message_id,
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
