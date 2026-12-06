import { Readability } from '@mozilla/readability';
import type { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { JSDOM } from 'jsdom';
import TurndownService from 'turndown';
import { z } from 'zod';
import { getDatabase } from '../services/db.js';

type TopicKey = 'ai-llm' | 'comfyui-genai' | 'golang-laravel' | 'cybersec' | 'linux-infra' | 'all';

interface FeedItem {
  title: string;
  url: string;
  source: string;
  published_at: string;
  score?: number;
}

const TOPIC_QUERIES: Record<TopicKey, string> = {
  'ai-llm': 'LLM OR "AI agent" OR OpenAI OR Anthropic OR Gemini OR MCP',
  'comfyui-genai': 'ComfyUI OR Stable Diffusion OR Flux OR "image generation" OR LoRA',
  'golang-laravel': 'Golang OR "Go 1." OR Laravel OR PHP',
  cybersec: 'cybersecurity OR CVE OR vulnerability OR exploit OR pentest',
  'linux-infra': 'Linux OR Docker OR Kubernetes OR Nginx OR Caddy OR VPS',
  all: 'AI OR LLM OR Docker OR Linux OR Golang OR security',
};

async function fetchHackerNews(topic: TopicKey, limit: number): Promise<FeedItem[]> {
  const query = encodeURIComponent(TOPIC_QUERIES[topic]);
  const url = `https://hn.algolia.com/api/v1/search_by_date?query=${query}&tags=story&hitsPerPage=${limit}`;
  const res = await fetch(url, { signal: AbortSignal.timeout(10_000) });
  if (!res.ok) return [];

  const data = (await res.json()) as {
    hits?: Array<{
      title?: string;
      url?: string;
      objectID?: string;
      created_at?: string;
      points?: number;
    }>;
  };

  return (data.hits ?? [])
    .filter((hit) => hit.title)
    .map((hit) => ({
      title: hit.title as string,
      url: hit.url || `https://news.ycombinator.com/item?id=${hit.objectID}`,
      source: 'Hacker News',
      published_at: hit.created_at ?? new Date().toISOString(),
      score: hit.points ?? 0,
    }));
}

async function fetchGitHubTrending(topic: TopicKey, limit: number): Promise<FeedItem[]> {
  const topicKeywordMap: Record<TopicKey, string> = {
    'ai-llm': 'llm OR mcp OR ai-agent',
    'comfyui-genai': 'comfyui OR stable-diffusion',
    'golang-laravel': 'language:go OR laravel',
    cybersec: 'security OR vulnerability',
    'linux-infra': 'docker OR self-hosted OR linux',
    all: 'stars:>50',
  };

  const since = new Date(Date.now() - 7 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
  const q = encodeURIComponent(`${topicKeywordMap[topic]} created:>${since}`);
  const url = `https://api.github.com/search/repositories?q=${q}&sort=stars&order=desc&per_page=${limit}`;

  const res = await fetch(url, {
    headers: {
      Accept: 'application/vnd.github+json',
      'User-Agent': 'personal-mcp-hub/1.0',
    },
    signal: AbortSignal.timeout(10_000),
  });
  if (!res.ok) return [];

  const data = (await res.json()) as {
    items?: Array<{
      full_name: string;
      description: string | null;
      html_url: string;
      created_at: string;
      stargazers_count: number;
    }>;
  };

  return (data.items ?? []).map((repo) => ({
    title: repo.description ? `${repo.full_name} — ${repo.description}` : repo.full_name,
    url: repo.html_url,
    source: 'GitHub',
    published_at: repo.created_at,
    score: repo.stargazers_count,
  }));
}

async function fetchArxivAI(limit: number): Promise<FeedItem[]> {
  const url = `https://export.arxiv.org/api/query?search_query=cat:cs.AI+OR+cat:cs.CL&sortBy=submittedDate&sortOrder=descending&max_results=${limit}`;
  const res = await fetch(url, { signal: AbortSignal.timeout(10_000) });
  if (!res.ok) return [];
  const xml = await res.text();

  const items: FeedItem[] = [];
  const entryRegex = /<entry>([\s\S]*?)<\/entry>/g;
  let match: RegExpExecArray | null;
  while ((match = entryRegex.exec(xml)) !== null) {
    const block = match[1] ?? '';
    const title = block.match(/<title>([\s\S]*?)<\/title>/)?.[1]?.replace(/\s+/g, ' ').trim();
    const link = block.match(/<id>([\s\S]*?)<\/id>/)?.[1]?.trim();
    const published = block.match(/<published>([\s\S]*?)<\/published>/)?.[1]?.trim();
    if (title && link) {
      items.push({
        title,
        url: link,
        source: 'ArXiv cs.AI/cs.CL',
        published_at: published ?? new Date().toISOString(),
      });
    }
  }
  return items;
}

async function extractWithReadability(url: string): Promise<{ title: string; markdown: string } | null> {
  const res = await fetch(url, {
    headers: {
      'User-Agent': 'Mozilla/5.0 (compatible; PersonalMcpHub/1.0)',
      Accept: 'text/html,application/xhtml+xml',
    },
    signal: AbortSignal.timeout(15_000),
  });

  if (!res.ok) {
    return null;
  }

  const contentType = res.headers.get('content-type') ?? '';
  const body = await res.text();

  if (!contentType.includes('html')) {
    return { title: url, markdown: body };
  }

  const dom = new JSDOM(body, { url });
  const reader = new Readability(dom.window.document);
  const article = reader.parse();

  if (!article || !article.content || article.textContent.trim().length < 150) {
    return null;
  }

  const turndown = new TurndownService({
    headingStyle: 'atx',
    codeBlockStyle: 'fenced',
  });
  const markdown = turndown.turndown(article.content);

  return {
    title: article.title || dom.window.document.title || url,
    markdown,
  };
}

async function extractWithJinaReader(url: string): Promise<string> {
  const jinaUrl = `https://r.jina.ai/${url}`;
  const res = await fetch(jinaUrl, {
    headers: { Accept: 'text/markdown' },
    signal: AbortSignal.timeout(20_000),
  });
  if (!res.ok) {
    throw new Error(`Jina Reader fallback failed with HTTP ${res.status}`);
  }
  return await res.text();
}

export function registerPrivateNewsTools(server: McpServer): void {
  server.tool(
    'check_news_history',
    'Mengambil daftar berita atau topik yang sudah dikirim dalam N hari terakhir agar AI tidak mengirimkan informasi duplikat.',
    {
      days: z.number().int().min(1).max(30).default(7).describe('Rentang hari ke belakang (1-30)'),
      keyword: z.string().optional().describe('Kata kunci filter opsional'),
    },
    async ({ days, keyword }) => {
      const db = getDatabase();
      const rows = await db.queryNewsHistory(days, keyword);
      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                days,
                keyword: keyword ?? null,
                count: rows.length,
                items: rows,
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

export function registerPublicNewsTools(server: McpServer): void {

  server.tool(
    'query_curated_tech_feed',
    'Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).',
    {
      topic: z
        .enum(['ai-llm', 'comfyui-genai', 'golang-laravel', 'cybersec', 'linux-infra', 'all'])
        .default('all')
        .describe('Topik riset'),
      limit: z.number().int().min(1).max(25).default(10).describe('Jumlah item maksimum'),
    },
    async ({ topic, limit }) => {
      const tasks: Array<Promise<FeedItem[]>> = [
        fetchHackerNews(topic, limit),
        fetchGitHubTrending(topic, Math.min(limit, 10)),
      ];

      if (topic === 'ai-llm' || topic === 'all') {
        tasks.push(fetchArxivAI(Math.min(limit, 5)));
      }

      const settled = await Promise.allSettled(tasks);
      const merged: FeedItem[] = [];
      const seenUrls = new Set<string>();

      for (const result of settled) {
        if (result.status !== 'fulfilled') continue;
        for (const item of result.value) {
          if (!seenUrls.has(item.url)) {
            seenUrls.add(item.url);
            merged.push(item);
          }
        }
      }

      const items = merged.slice(0, limit);
      return {
        content: [
          {
            type: 'text',
            text: JSON.stringify(
              {
                topic,
                count: items.length,
                items,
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
    'fetch_clean_web',
    'Mengekstrak konten artikel atau dokumentasi web menjadi Markdown bersih menggunakan Readability + Turndown (dengan fallback Jina Reader).',
    {
      url: z.string().url().describe('URL halaman web yang akan diekstrak'),
      max_chars: z
        .number()
        .int()
        .positive()
        .default(15000)
        .describe('Batas maksimum karakter Markdown yang dikembalikan'),
    },
    async ({ url, max_chars }) => {
      let extractor = 'readability';
      let title = url;
      let markdown = '';

      try {
        const local = await extractWithReadability(url);
        if (local) {
          title = local.title;
          markdown = local.markdown;
        }
      } catch {
        // Fallback to Jina Reader below
      }

      if (!markdown) {
        extractor = 'jina-reader';
        markdown = await extractWithJinaReader(url);
      }

      const truncated = markdown.length > max_chars;
      const content = truncated ? `${markdown.slice(0, max_chars)}\n\n...[truncated]` : markdown;

      return {
        content: [
          {
            type: 'text',
            text: `# ${title}\nSource: ${url}\nExtractor: ${extractor}\nTruncated: ${truncated}\n\n${content}`,
          },
        ],
      };
    },
  );
}

export function registerNewsTools(server: McpServer): void {
  registerPublicNewsTools(server);
  registerPrivateNewsTools(server);
}
