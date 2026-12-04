import type { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { z } from 'zod';
import { getDatabase } from '../services/db.js';
import { escapeHtml, sendTelegramMessage } from '../services/telegramBot.js';

export function registerStorageTools(server: McpServer): void {
  server.tool(
    'save_project_blueprint',
    'Menyimpan dokumen rencana proyek atau spesifikasi teknis dalam format Markdown ke Supabase (mcp_project_blueprints) dengan penomoran versi otomatis.',
    {
      slug: z
        .string()
        .regex(/^[a-z0-9-]+$/, 'Slug hanya boleh huruf kecil, angka, dan tanda hubung')
        .describe('Identifier unik proyek (lowercase alphanumeric & dash)'),
      title: z.string().min(1).describe('Judul blueprint'),
      markdown_content: z.string().min(1).describe('Isi dokumen dalam format Markdown'),
      notify_telegram: z
        .boolean()
        .default(true)
        .describe('Kirim notifikasi ringkas ke Telegram setelah disimpan'),
    },
    async ({ slug, title, markdown_content, notify_telegram }) => {
      const db = getDatabase();
      const version = await db.getNextBlueprintVersion(slug);

      const saved = await db.insertProjectBlueprint({
        slug,
        version,
        title,
        markdown_content,
      });

      let telegramNotified = false;
      if (notify_telegram) {
        await sendTelegramMessage({
          title: `Blueprint Tersimpan: ${title}`,
          bodyHtml: `Slug: <code>${escapeHtml(slug)}</code>\nVersi: <b>v${version}</b>\nID: <code>${saved.id}</code>`,
        });
        telegramNotified = true;
      }

      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                id: saved.id,
                slug: saved.slug,
                version: saved.version,
                title: saved.title,
                created_at: saved.created_at,
                telegram_notified: telegramNotified,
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
