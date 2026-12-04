import crypto from 'node:crypto';
import { createClient, type SupabaseClient } from '@supabase/supabase-js';

export interface SentNewsRow {
  id: number;
  url_hash: string;
  url: string;
  title: string;
  category: string | null;
  sent_at: string;
}

export interface TelegramInboxRow {
  id: number;
  telegram_msg_id: number;
  text: string;
  is_processed: boolean;
  received_at: string;
}

export interface ProjectBlueprintRow {
  id: number;
  slug: string;
  version: number;
  title: string;
  markdown_content: string;
  created_at: string;
}

export function hashUrl(url: string): string {
  return crypto.createHash('sha256').update(url.trim()).digest('hex');
}

export class McpDatabase {
  constructor(private readonly supabase: SupabaseClient) {}

  async insertSentNews(
    items: Array<{ url: string; title: string; category?: string }>,
  ): Promise<number> {
    if (items.length === 0) return 0;

    const rows = items.map((item) => ({
      url_hash: hashUrl(item.url),
      url: item.url.trim(),
      title: item.title.trim(),
      category: item.category ?? 'general',
    }));

    const { data, error } = await this.supabase
      .from('mcp_sent_news_history')
      .upsert(rows, { onConflict: 'url_hash', ignoreDuplicates: true })
      .select('id');

    if (error) {
      throw new Error(`Supabase insertSentNews error: ${error.message}`);
    }

    return data?.length ?? 0;
  }

  async queryNewsHistory(days: number, keyword?: string): Promise<SentNewsRow[]> {
    const clampedDays = Math.max(1, Math.min(30, Math.floor(days)));
    const cutoffIso = new Date(Date.now() - clampedDays * 24 * 60 * 60 * 1000).toISOString();

    let query = this.supabase
      .from('mcp_sent_news_history')
      .select('*')
      .gte('sent_at', cutoffIso)
      .order('sent_at', { ascending: false });

    const trimmed = keyword?.trim();
    if (trimmed) {
      const sanitized = trimmed.replace(/[%_,()]/g, '');
      if (sanitized.length > 0) {
        query = query.or(
          `title.ilike.%${sanitized}%,url.ilike.%${sanitized}%,category.ilike.%${sanitized}%`,
        );
      }
    }

    const { data, error } = await query;
    if (error) {
      throw new Error(`Supabase queryNewsHistory error: ${error.message}`);
    }

    return (data ?? []) as SentNewsRow[];
  }

  async insertTelegramInboxMessage(msg: {
    telegram_msg_id: number;
    text: string;
  }): Promise<boolean> {
    const { data, error } = await this.supabase
      .from('mcp_telegram_inbox')
      .upsert(
        {
          telegram_msg_id: msg.telegram_msg_id,
          text: msg.text,
        },
        { onConflict: 'telegram_msg_id', ignoreDuplicates: true },
      )
      .select('id');

    if (error) {
      throw new Error(`Supabase insertTelegramInboxMessage error: ${error.message}`);
    }

    return (data?.length ?? 0) > 0;
  }

  async getTelegramInboxMessages(options: {
    unreadOnly: boolean;
    limit: number;
    markAsRead: boolean;
  }): Promise<TelegramInboxRow[]> {
    let query = this.supabase
      .from('mcp_telegram_inbox')
      .select('*')
      .order('received_at', { ascending: false })
      .limit(options.limit);

    if (options.unreadOnly) {
      query = query.eq('is_processed', false);
    }

    const { data, error } = await query;
    if (error) {
      throw new Error(`Supabase getTelegramInboxMessages error: ${error.message}`);
    }

    const rows = (data ?? []) as TelegramInboxRow[];

    if (options.markAsRead && rows.length > 0) {
      const unreadIds = rows.filter((r) => !r.is_processed).map((r) => r.id);
      if (unreadIds.length > 0) {
        const { error: updateError } = await this.supabase
          .from('mcp_telegram_inbox')
          .update({ is_processed: true })
          .in('id', unreadIds);

        if (updateError) {
          throw new Error(`Supabase markAsRead error: ${updateError.message}`);
        }
      }
    }

    return rows;
  }

  async getNextBlueprintVersion(slug: string): Promise<number> {
    const { data, error } = await this.supabase
      .from('mcp_project_blueprints')
      .select('version')
      .eq('slug', slug)
      .order('version', { ascending: false })
      .limit(1);

    if (error) {
      throw new Error(`Supabase getNextBlueprintVersion error: ${error.message}`);
    }

    const latest = (data?.[0] as { version: number } | undefined)?.version ?? 0;
    return latest + 1;
  }

  async insertProjectBlueprint(entry: {
    slug: string;
    version: number;
    title: string;
    markdown_content: string;
  }): Promise<ProjectBlueprintRow> {
    const { data, error } = await this.supabase
      .from('mcp_project_blueprints')
      .insert(entry)
      .select('*')
      .single();

    if (error) {
      throw new Error(`Supabase insertProjectBlueprint error: ${error.message}`);
    }

    return data as ProjectBlueprintRow;
  }
}

let dbInstance: McpDatabase | null = null;

export function initDatabase(supabaseUrl: string, serviceRoleKey: string): McpDatabase {
  if (!dbInstance) {
    const client = createClient(supabaseUrl, serviceRoleKey, {
      auth: {
        persistSession: false,
        autoRefreshToken: false,
      },
    });
    dbInstance = new McpDatabase(client);
  }
  return dbInstance;
}

export function setDatabaseInstance(customDb: McpDatabase): McpDatabase {
  dbInstance = customDb;
  return dbInstance;
}

export function getDatabase(): McpDatabase {
  if (!dbInstance) {
    throw new Error('Database has not been initialized. Call initDatabase() first.');
  }
  return dbInstance;
}

export function resetDatabaseInstance(): void {
  dbInstance = null;
}
