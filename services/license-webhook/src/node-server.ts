/**
 * Standalone Node 22+ HTTP server wrapping the portable Fetch webhook handler.
 */

import { readFileSync } from "node:fs";
import http, { type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { pathToFileURL } from "node:url";

import { createWebhookHandler, MAX_BODY_BYTES, type WebhookHandlerDeps } from "./handler.ts";
import { importEd25519PrivateKey } from "./license.ts";
import { MemoryOrderStore } from "./store.ts";
import { buildEmailAdapter, buildProviderSecrets } from "./worker.ts";

type NodeBodyReadResult =
  | { kind: "ok"; bytes: Uint8Array }
  | { kind: "too_large" }
  | { kind: "invalid_content_length" };

async function readNodeRequestBody(
  req: IncomingMessage,
  maxBytes: number,
): Promise<NodeBodyReadResult> {
  const rawCl = req.headers["content-length"];
  const declared = Array.isArray(rawCl) ? rawCl[0] : rawCl;
  if (declared !== undefined) {
    const trimmed = declared.trim();
    if (!/^\d+$/.test(trimmed)) {
      return { kind: "invalid_content_length" };
    }
    const parsed = Number.parseInt(trimmed, 10);
    if (!Number.isSafeInteger(parsed) || parsed > maxBytes) {
      return { kind: "too_large" };
    }
  }

  const chunks: Buffer[] = [];
  let total = 0;
  for await (const chunk of req) {
    const buf = typeof chunk === "string" ? Buffer.from(chunk) : (chunk as Buffer);
    total += buf.byteLength;
    if (total > maxBytes) {
      return { kind: "too_large" };
    }
    chunks.push(buf);
  }
  return { kind: "ok", bytes: new Uint8Array(Buffer.concat(chunks, total)) };
}

function toWebHeaders(req: IncomingMessage): Headers {
  const headers = new Headers();
  for (const [key, val] of Object.entries(req.headers)) {
    if (typeof val === "string") {
      headers.set(key, val);
    } else if (Array.isArray(val)) {
      for (const item of val) headers.append(key, item);
    }
  }
  return headers;
}

async function writeWebResponse(res: ServerResponse, webRes: Response): Promise<void> {
  res.statusCode = webRes.status;
  webRes.headers.forEach((value, key) => {
    res.setHeader(key, value);
  });
  const body = new Uint8Array(await webRes.arrayBuffer());
  res.end(body);
}

export function createNodeServer(deps: WebhookHandlerDeps): Server {
  const maxBodyBytes = deps.maxBodyBytes ?? MAX_BODY_BYTES;
  const fetchHandler = createWebhookHandler(deps);

  return http.createServer(async (req, res) => {
    try {
      const rawUrl = req.url ?? "/";
      if (!rawUrl.startsWith("/") || rawUrl.startsWith("//") || rawUrl.includes("\\")) {
        res.statusCode = 400;
        res.setHeader("content-type", "application/json; charset=utf-8");
        res.setHeader("cache-control", "no-store");
        res.end(JSON.stringify({ ok: false, error: "invalid request path" }));
        return;
      }
      // Never interpolate the untrusted `Host` header into URL construction.
      const url = `http://localhost${rawUrl}`;
      const method = req.method ?? "GET";
      const hasBody = method !== "GET" && method !== "HEAD";

      let bodyBytes: Uint8Array | undefined;
      if (hasBody) {
        const read = await readNodeRequestBody(req, maxBodyBytes);
        if (read.kind === "too_large") {
          res.statusCode = 413;
          res.setHeader("content-type", "application/json; charset=utf-8");
          res.setHeader("cache-control", "no-store");
          res.setHeader("connection", "close");
          res.end(
            JSON.stringify({
              ok: false,
              error: `request body exceeds ${maxBodyBytes} byte limit`,
            }),
          );
          return;
        }
        if (read.kind === "invalid_content_length") {
          res.statusCode = 400;
          res.setHeader("content-type", "application/json; charset=utf-8");
          res.setHeader("cache-control", "no-store");
          res.end(JSON.stringify({ ok: false, error: "invalid content-length header" }));
          return;
        }
        bodyBytes = read.bytes;
      }

      const webReq = new Request(url, {
        method,
        headers: toWebHeaders(req),
        ...(bodyBytes !== undefined ? { body: new Uint8Array(bodyBytes) } : {}),
      });

      const webRes = await fetchHandler(webReq);
      await writeWebResponse(res, webRes);
    } catch {
      res.statusCode = 500;
      res.setHeader("content-type", "application/json; charset=utf-8");
      res.setHeader("cache-control", "no-store");
      res.end(
        JSON.stringify({
          ok: false,
          error: "internal server error",
        }),
      );
    }
  });
}

async function main(): Promise<void> {
  const pemPath = process.env.LICENSE_SIGNING_PRIVATE_KEY_FILE?.trim();
  const pemInline = process.env.LICENSE_SIGNING_PRIVATE_KEY_PEM?.trim();
  const keyPem = pemPath ? readFileSync(pemPath, "utf8") : pemInline;
  if (!keyPem) {
    throw new Error(
      "Set LICENSE_SIGNING_PRIVATE_KEY_FILE or LICENSE_SIGNING_PRIVATE_KEY_PEM before starting",
    );
  }

  const signingKey = await importEd25519PrivateKey(keyPem);
  const store = new MemoryOrderStore();
  const email = buildEmailAdapter(process.env);
  const secrets = buildProviderSecrets(process.env);

  const server = createNodeServer({ signingKey, store, email, secrets });
  const port = Number.parseInt(process.env.PORT ?? "8787", 10);
  const host = process.env.HOST ?? "127.0.0.1";

  server.listen(port, host, () => {
    console.info(`[bridge-license-webhook] listening on http://${host}:${port}`);
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => {
    console.error("[bridge-license-webhook] fatal:", err instanceof Error ? err.message : err);
    process.exit(1);
  });
}
