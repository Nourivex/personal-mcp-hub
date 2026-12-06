export interface ToolParamDoc {
  name: string;
  type: string;
  required: boolean;
  defaultValue?: string;
  description: string;
}

export interface PublicToolDoc {
  name: string;
  category: string;
  access: 'public' | 'authenticated';
  description: string;
  params: ToolParamDoc[];
}

export const MCP_TOOL_CATALOG: PublicToolDoc[] = [
  {
    name: 'query_curated_tech_feed',
    category: 'Research',
    access: 'public',
    description: 'Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).',
    params: [
      {
        name: 'topic',
        type: 'enum("ai-llm" | "comfyui-genai" | "golang-laravel" | "cybersec" | "linux-infra" | "all")',
        required: false,
        defaultValue: '"all"',
        description: 'Topik riset teknologi',
      },
      {
        name: 'limit',
        type: 'number (1..25)',
        required: false,
        defaultValue: '10',
        description: 'Jumlah maksimum item feed',
      },
    ],
  },
  {
    name: 'fetch_clean_web',
    category: 'Web Extractor',
    access: 'public',
    description: 'Mengekstrak konten artikel/dokumentasi web menjadi Markdown bersih via Readability + Turndown (fallback Jina Reader).',
    params: [
      {
        name: 'url',
        type: 'string (URL)',
        required: true,
        description: 'URL halaman web target',
      },
      {
        name: 'max_chars',
        type: 'number',
        required: false,
        defaultValue: '15000',
        description: 'Batas maksimum karakter Markdown',
      },
    ],
  },
  {
    name: 'check_services_health',
    category: 'Infrastructure',
    access: 'public',
    description: 'Memeriksa status HTTP, latensi (ms), dan validitas sertifikat SSL dari daftar endpoint web/API.',
    params: [
      {
        name: 'targets',
        type: 'string[] (URL[])',
        required: false,
        description: 'Daftar URL target yang ingin dicek',
      },
    ],
  },
  {
    name: 'send_telegram_digest',
    category: 'Telegram (Private)',
    access: 'authenticated',
    description: 'Mengirim ringkasan berita atau notifikasi HTML ke Telegram pemilik dengan auto-chunking dan deduplikasi.',
    params: [
      { name: 'title', type: 'string', required: true, description: 'Judul pesan' },
      { name: 'body_html', type: 'string', required: true, description: 'Isi pesan HTML Telegram' },
      { name: 'category', type: 'enum', required: false, defaultValue: '"chat"', description: 'Kategori pesan' },
    ],
  },
  {
    name: 'get_telegram_inbox',
    category: 'Telegram (Private)',
    access: 'authenticated',
    description: 'Membaca pesan masuk dari bot Telegram pribadi.',
    params: [
      { name: 'unread_only', type: 'boolean', required: false, defaultValue: 'true', description: 'Hanya belum dibaca' },
      { name: 'limit', type: 'number (1..50)', required: false, defaultValue: '10', description: 'Maksimum pesan' },
    ],
  },
  {
    name: 'check_news_history',
    category: 'Research (Private)',
    access: 'authenticated',
    description: 'Mengecek riwayat berita terkirim dalam N hari terakhir untuk mencegah duplikasi.',
    params: [
      { name: 'days', type: 'number (1..30)', required: false, defaultValue: '7', description: 'Rentang hari' },
      { name: 'keyword', type: 'string', required: false, description: 'Kata kunci filter' },
    ],
  },
  {
    name: 'trigger_n8n_webhook',
    category: 'Automation (Private)',
    access: 'authenticated',
    description: 'Memicu workflow n8n via webhook JSON.',
    params: [
      { name: 'webhook_path', type: 'string', required: true, description: 'Path/ID webhook' },
      { name: 'payload', type: 'object', required: true, description: 'Payload JSON' },
    ],
  },
  {
    name: 'save_project_blueprint',
    category: 'Storage (Private)',
    access: 'authenticated',
    description: 'Menyimpan dokumen blueprint Markdown ke Supabase dengan auto-versioning.',
    params: [
      { name: 'slug', type: 'string', required: true, description: 'Slug proyek' },
      { name: 'title', type: 'string', required: true, description: 'Judul blueprint' },
      { name: 'markdown_content', type: 'string', required: true, description: 'Konten Markdown' },
    ],
  },
];

export interface UsageLogEntry {
  timestamp: string;
  method: string;
  auth_mode: 'public' | 'bearer';
  ip_hash: string;
  status_code: number;
}

const MAX_RECENT_LOGS = 50;
const recentLogs: UsageLogEntry[] = [];
let totalRequests = 0;
let publicRequests = 0;
let bearerRequests = 0;
let rateLimitedCount = 0;

export function recordMcpUsage(entry: UsageLogEntry): void {
  totalRequests += 1;
  if (entry.status_code === 429) {
    rateLimitedCount += 1;
  } else if (entry.auth_mode === 'bearer') {
    bearerRequests += 1;
  } else {
    publicRequests += 1;
  }

  recentLogs.unshift(entry);
  if (recentLogs.length > MAX_RECENT_LOGS) {
    recentLogs.length = MAX_RECENT_LOGS;
  }
}

export function getUsageSummary(): {
  total_requests: number;
  public_requests: number;
  bearer_requests: number;
  rate_limited: number;
  recent_logs: UsageLogEntry[];
} {
  return {
    total_requests: totalRequests,
    public_requests: publicRequests,
    bearer_requests: bearerRequests,
    rate_limited: rateLimitedCount,
    recent_logs: [...recentLogs],
  };
}
