import crypto from 'node:crypto';

export interface RateLimitResult {
  allowed: boolean;
  limit: number;
  remaining: number;
  resetAt: number;
  retryAfterSeconds: number;
}

interface Bucket {
  count: number;
  resetAt: number;
}

export class IpRateLimiter {
  private readonly buckets = new Map<string, Bucket>();

  check(ip: string, maxRequests: number, windowMs: number, now = Date.now()): RateLimitResult {
    this.prune(now);

    const key = ip || 'unknown';
    const existing = this.buckets.get(key);

    if (!existing || existing.resetAt <= now) {
      const resetAt = now + windowMs;
      this.buckets.set(key, { count: 1, resetAt });
      return {
        allowed: true,
        limit: maxRequests,
        remaining: Math.max(0, maxRequests - 1),
        resetAt,
        retryAfterSeconds: 0,
      };
    }

    existing.count += 1;
    const allowed = existing.count <= maxRequests;
    const remaining = Math.max(0, maxRequests - existing.count);
    const retryAfterSeconds = allowed ? 0 : Math.max(1, Math.ceil((existing.resetAt - now) / 1000));

    return {
      allowed,
      limit: maxRequests,
      remaining,
      resetAt: existing.resetAt,
      retryAfterSeconds,
    };
  }

  reset(): void {
    this.buckets.clear();
  }

  private prune(now: number): void {
    if (this.buckets.size < 500) return;
    for (const [key, bucket] of this.buckets.entries()) {
      if (bucket.resetAt <= now) {
        this.buckets.delete(key);
      }
    }
  }
}

export function extractClientIp(headers: { get(name: string): string | null | undefined }): string {
  const cfIp = headers.get('cf-connecting-ip');
  if (cfIp?.trim()) return cfIp.trim();

  const forwarded = headers.get('x-forwarded-for');
  if (forwarded) {
    const first = forwarded.split(',')[0]?.trim();
    if (first) return first;
  }

  const realIp = headers.get('x-real-ip');
  if (realIp?.trim()) return realIp.trim();

  return '127.0.0.1';
}

export function hashIp(ip: string): string {
  return crypto.createHash('sha256').update(ip).digest('hex').slice(0, 12);
}

export const mcpRateLimiter = new IpRateLimiter();
