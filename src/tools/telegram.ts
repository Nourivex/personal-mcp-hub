import type { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { z } from 'zod';
import { getDatabase } from '../services/db.js';
import { sendTelegramMessage } from '../services/telegramBot.js';

export function registerTelegramTools(server: McpServer): void {
  server.tool(
    'send_telegram_digest',
    'Mengirim pesan, ringkasan berita, atau notifikasi langsung ke Telegram pribadi pengguna dengan HTML escaping aman dan auto-chunking (4000 karakter). Jika menyertakan news_items, URL otomatis dicatat ke sent_news_history.',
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
      const result = await sendTelegramMessage({
        title,
        bodyHtml: body_html,
        disablePreview: disable_preview,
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
}
