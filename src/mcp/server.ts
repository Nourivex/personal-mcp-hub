import fs from 'node:fs';
import path from 'node:path';
import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { getEnv } from '../config/env.js';
import { registerPrivateInfraTools, registerPublicInfraTools } from '../tools/infra.js';
import { registerPrivateNewsTools, registerPublicNewsTools } from '../tools/news.js';
import { registerStorageTools } from '../tools/storage.js';
import { registerTelegramTools } from '../tools/telegram.js';

function loadIconDataUri(): string | null {
  try {
    const iconPath = path.resolve(import.meta.dirname, '..', '..', 'public', 'icon.png');
    const buf = fs.readFileSync(iconPath);
    return `data:image/png;base64,${buf.toString('base64')}`;
  } catch {
    return null;
  }
}

const ICON_DATA_URI = loadIconDataUri();

export interface CreateMcpServerOptions {
  isAuthenticated?: boolean;
  userId?: string | null;
}

export function createMcpServer(options: CreateMcpServerOptions = {}): McpServer {
  const env = getEnv();
  const isAuthenticated = options.isAuthenticated ?? false;
  const userId = options.userId ?? null;

  const icons = [
    ...(ICON_DATA_URI
      ? [{ src: ICON_DATA_URI, mimeType: 'image/png', sizes: ['256x256'] }]
      : []),
    {
      src: `${env.PUBLIC_BASE_URL}/icon.png?v=2`,
      mimeType: 'image/png',
      sizes: ['256x256'],
    },
  ];

  const server = new McpServer({
    name: 'personal-mcp-hub',
    version: '1.0.0',
    icons,
  } as ConstructorParameters<typeof McpServer>[0]);

  // Public zero-friction tools (terbuka untuk semua klien MCP)
  registerPublicNewsTools(server);
  registerPublicInfraTools(server, userId);

  // Authenticated personal/admin tools (hanya aktif jika Bearer token valid diberikan)
  if (isAuthenticated) {
    registerPrivateNewsTools(server);
    registerPrivateInfraTools(server, userId);
    registerTelegramTools(server, userId);
    registerStorageTools(server);
  }

  return server;
}
