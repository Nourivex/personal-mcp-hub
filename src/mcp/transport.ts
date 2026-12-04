import { randomUUID } from 'node:crypto';
import type { HttpBindings } from '@hono/node-server';
import { RESPONSE_ALREADY_SENT } from '@hono/node-server/utils/response';
import { StreamableHTTPServerTransport } from '@modelcontextprotocol/sdk/server/streamableHttp.js';
import { isInitializeRequest } from '@modelcontextprotocol/sdk/types.js';
import type { Context } from 'hono';
import { createMcpServer } from './server.js';

export type AppContext = Context<{ Bindings: HttpBindings }>;

const sessions = new Map<string, StreamableHTTPServerTransport>();

export async function handleMcpPost(c: AppContext): Promise<Response> {
  const sessionId = c.req.header('mcp-session-id');
  let body: unknown;

  try {
    body = await c.req.json();
  } catch {
    return c.json(
      {
        jsonrpc: '2.0',
        error: { code: -32700, message: 'Parse error: Invalid JSON' },
        id: null,
      },
      400,
    );
  }

  let transport: StreamableHTTPServerTransport | undefined;

  if (sessionId && sessions.has(sessionId)) {
    transport = sessions.get(sessionId);
  } else if (!sessionId && isInitializeRequest(body)) {
    transport = new StreamableHTTPServerTransport({
      sessionIdGenerator: () => randomUUID(),
      onsessioninitialized: (sid) => {
        if (transport) {
          sessions.set(sid, transport);
        }
      },
    });

    transport.onclose = () => {
      if (transport?.sessionId) {
        sessions.delete(transport.sessionId);
      }
    };

    const mcpServer = createMcpServer();
    await mcpServer.connect(transport);
  } else {
    return c.json(
      {
        jsonrpc: '2.0',
        error: {
          code: -32000,
          message: 'Bad Request: No valid session ID provided',
        },
        id: null,
      },
      400,
    );
  }

  if (!transport) {
    return c.json(
      {
        jsonrpc: '2.0',
        error: { code: -32000, message: 'Session initialization failed' },
        id: null,
      },
      500,
    );
  }

  await transport.handleRequest(c.env.incoming, c.env.outgoing, body);
  return RESPONSE_ALREADY_SENT;
}

export async function handleMcpSessionRequest(c: AppContext): Promise<Response> {
  const sessionId = c.req.header('mcp-session-id');
  if (!sessionId || !sessions.has(sessionId)) {
    return c.json(
      {
        jsonrpc: '2.0',
        error: {
          code: -32000,
          message: 'Bad Request: Invalid or missing mcp-session-id header',
        },
        id: null,
      },
      400,
    );
  }

  const transport = sessions.get(sessionId)!;
  await transport.handleRequest(c.env.incoming, c.env.outgoing);
  return RESPONSE_ALREADY_SENT;
}

export async function closeAllMcpSessions(): Promise<void> {
  for (const transport of sessions.values()) {
    await transport.close();
  }
  sessions.clear();
}
