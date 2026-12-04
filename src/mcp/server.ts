import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { getEnv } from '../config/env.js';
import { registerInfraTools } from '../tools/infra.js';
import { registerNewsTools } from '../tools/news.js';
import { registerStorageTools } from '../tools/storage.js';
import { registerTelegramTools } from '../tools/telegram.js';

export function createMcpServer(): McpServer {
  const env = getEnv();
  const server = new McpServer({
    name: 'personal-mcp-hub',
    version: '1.0.0',
    icons: [
      {
        src: `${env.PUBLIC_BASE_URL}/icon.png`,
        mimeType: 'image/png',
        sizes: ['256x256'],
      },
    ],
  } as ConstructorParameters<typeof McpServer>[0]);

  registerTelegramTools(server);
  registerNewsTools(server);
  registerInfraTools(server);
  registerStorageTools(server);

  return server;
}
