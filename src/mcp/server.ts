import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { registerInfraTools } from '../tools/infra.js';
import { registerNewsTools } from '../tools/news.js';
import { registerStorageTools } from '../tools/storage.js';
import { registerTelegramTools } from '../tools/telegram.js';

export function createMcpServer(): McpServer {
  const server = new McpServer({
    name: 'personal-mcp-hub',
    version: '1.0.0',
  });

  registerTelegramTools(server);
  registerNewsTools(server);
  registerInfraTools(server);
  registerStorageTools(server);

  return server;
}
