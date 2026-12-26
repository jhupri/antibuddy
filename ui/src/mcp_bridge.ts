export interface McpBridge {
  callTool: (toolName: string, args: Record<string, unknown>) => Promise<unknown>;
  destroy: () => void;
}

export interface ConnectMcpBridgeOptions {
  onThemeChange?: (theme: "dark" | "light") => void;
  timeoutMs?: number;
}

interface PendingRpc {
  resolve: (value: unknown) => void;
  reject: (reason: unknown) => void;
  timer: ReturnType<typeof setTimeout>;
}

const DEFAULT_CONNECT_TIMEOUT_MS = 2500;
const TOOL_CALL_TIMEOUT_MS = 30_000;
const MCP_APP_PROTOCOL_VERSION = "2026-01-26";

function extractTheme(ctx: unknown): "dark" | "light" | null {
  if (!ctx || typeof ctx !== "object") return null;
  const theme = (ctx as { theme?: unknown }).theme;
  return theme === "dark" || theme === "light" ? theme : null;
}

export async function connectMcpBridge(
  opts: ConnectMcpBridgeOptions = {},
): Promise<McpBridge | null> {
  if (typeof window === "undefined" || !window.parent || window.parent === window) {
    return null;
  }

  const target = window.parent;
  const pending = new Map<number, PendingRpc>();
  let nextId = 1;
  let destroyed = false;

  const onMessage = (ev: MessageEvent): void => {
    if (ev.source !== target) return;
    const msg = ev.data;
    if (!msg || typeof msg !== "object" || (msg as { jsonrpc?: unknown }).jsonrpc !== "2.0") {
      return;
    }

    const record = msg as {
      id?: unknown;
      method?: unknown;
      params?: unknown;
      result?: unknown;
      error?: { message?: unknown };
    };

    if (typeof record.id === "number" && record.method === undefined) {
      const entry = pending.get(record.id);
      if (!entry) return;
      pending.delete(record.id);
      clearTimeout(entry.timer);
      if (record.error) {
        const errMsg =
          typeof record.error.message === "string" ? record.error.message : "MCP RPC error";
        entry.reject(new Error(errMsg));
      } else {
        entry.resolve(record.result);
      }
      return;
    }

    if (record.method === "ping" && record.id !== undefined && record.id !== null) {
      target.postMessage({ jsonrpc: "2.0", id: record.id, result: {} }, "*");
      return;
    }

    if (record.method === "ui/notifications/host-context-changed") {
      const theme = extractTheme(record.params);
      if (theme) opts.onThemeChange?.(theme);
    }
  };

  window.addEventListener("message", onMessage);

  const request = (method: string, params: Record<string, unknown>, ms: number): Promise<unknown> => {
    if (destroyed) return Promise.reject(new Error("MCP bridge destroyed"));
    const id = nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`MCP request ${method} timed out`));
      }, ms);
      pending.set(id, { resolve, reject, timer });
      target.postMessage({ jsonrpc: "2.0", id, method, params }, "*");
    });
  };

  const destroy = (): void => {
    if (destroyed) return;
    destroyed = true;
    window.removeEventListener("message", onMessage);
    for (const [, entry] of pending) {
      clearTimeout(entry.timer);
      entry.reject(new Error("MCP bridge destroyed"));
    }
    pending.clear();
  };

  try {
    const initRes = await request(
      "ui/initialize",
      {
        appInfo: { name: "AntiBuddy", version: "0.1.2" },
        appCapabilities: {},
        protocolVersion: MCP_APP_PROTOCOL_VERSION,
      },
      opts.timeoutMs ?? DEFAULT_CONNECT_TIMEOUT_MS,
    );
    const theme = extractTheme((initRes as { hostContext?: unknown } | null)?.hostContext);
    if (theme) opts.onThemeChange?.(theme);
    target.postMessage({ jsonrpc: "2.0", method: "ui/notifications/initialized", params: {} }, "*");
  } catch {
    destroy();
    return null;
  }

  return {
    callTool: async (toolName: string, args: Record<string, unknown>): Promise<unknown> => {
      const res = (await request(
        "tools/call",
        { name: "antibuddy_rpc", arguments: { tool: toolName, args } },
        TOOL_CALL_TIMEOUT_MS,
      )) as {
        isError?: boolean;
        structuredContent?: unknown;
        content?: Array<{ text?: unknown }>;
      } | null;

      if (res?.isError) {
        const sc = res.structuredContent;
        const scErr =
          sc && typeof sc === "object" && "error" in sc && typeof (sc as { error?: unknown }).error === "string"
            ? (sc as { error: string }).error
            : null;
        const textErr = typeof res.content?.[0]?.text === "string" ? res.content[0].text : null;
        throw new Error(scErr ?? textErr ?? `Tool call failed: ${toolName}`);
      }
      return res?.structuredContent ?? null;
    },
    destroy,
  };
}
