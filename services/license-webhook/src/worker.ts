/**
 * Cloudflare Workers entrypoint (`export default { fetch }`).
 */

import {
  ConsoleEmailAdapter,
  ResendEmailAdapter,
  SmtpWebhookAdapter,
  type EmailAdapter,
} from "./email.ts";
import { createWebhookHandler } from "./handler.ts";
import { importEd25519PrivateKey } from "./license.ts";
import type { WebhookProviderSecrets } from "./providers/types.ts";
import {
  KvOrderStore,
  MemoryOrderStore,
  type KvNamespaceLike,
  type OrderStore,
} from "./store.ts";

export interface WorkerEnv {
  LICENSE_SIGNING_PRIVATE_KEY_PEM: string;
  LICENSE_ORDERS?: KvNamespaceLike;
  LEMON_SQUEEZY_WEBHOOK_SECRET?: string;
  GUMROAD_WEBHOOK_TOKEN?: string;
  GUMROAD_SELLER_ID?: string;
  GUMROAD_PRODUCT_IDS?: string;
  PADDLE_WEBHOOK_SECRET?: string;
  PADDLE_MAX_AGE_SECS?: string;
  YOOKASSA_WEBHOOK_SECRET?: string;
  YOOKASSA_BASIC_AUTH?: string;
  BOOSTY_WEBHOOK_SECRET?: string;
  RESEND_API_KEY?: string;
  SMTP_WEBHOOK_URL?: string;
  SMTP_WEBHOOK_TOKEN?: string;
  EMAIL_FROM?: string;
}

const fallbackMemoryStore = new MemoryOrderStore();

export function buildEmailAdapter(env: Partial<WorkerEnv>): EmailAdapter {
  const from = env.EMAIL_FROM?.trim() || "Bridge Licenses <licenses@bridge.app>";
  if (env.RESEND_API_KEY?.trim()) {
    return new ResendEmailAdapter(env.RESEND_API_KEY.trim(), from);
  }
  if (env.SMTP_WEBHOOK_URL?.trim()) {
    return new SmtpWebhookAdapter(
      env.SMTP_WEBHOOK_URL.trim(),
      from,
      env.SMTP_WEBHOOK_TOKEN?.trim(),
    );
  }
  return new ConsoleEmailAdapter();
}

export function buildProviderSecrets(env: Partial<WorkerEnv>): WebhookProviderSecrets {
  const maxAgeRaw = env.PADDLE_MAX_AGE_SECS?.trim();
  const parsedMaxAge = maxAgeRaw ? Number.parseInt(maxAgeRaw, 10) : undefined;
  return {
    lemonSqueezySecret: env.LEMON_SQUEEZY_WEBHOOK_SECRET,
    gumroadToken: env.GUMROAD_WEBHOOK_TOKEN,
    gumroadSellerId: env.GUMROAD_SELLER_ID,
    gumroadProductIds: env.GUMROAD_PRODUCT_IDS?.split(",")
      .map((s) => s.trim())
      .filter(Boolean),
    paddleSecret: env.PADDLE_WEBHOOK_SECRET,
    paddleMaxAgeSecs:
      parsedMaxAge && Number.isFinite(parsedMaxAge) && parsedMaxAge > 0
        ? parsedMaxAge
        : undefined,
    yookassaSecret: env.YOOKASSA_WEBHOOK_SECRET,
    yookassaBasicAuth: env.YOOKASSA_BASIC_AUTH,
    boostySecret: env.BOOSTY_WEBHOOK_SECRET,
  };
}

export async function handleWorkerFetch(
  request: Request,
  env: WorkerEnv,
  storeOverride?: OrderStore,
): Promise<Response> {
  const keyPem = env.LICENSE_SIGNING_PRIVATE_KEY_PEM?.trim();
  if (!keyPem) {
    return new Response(
      JSON.stringify({ ok: false, error: "internal server error" }),
      {
        status: 500,
        headers: {
          "content-type": "application/json; charset=utf-8",
          "cache-control": "no-store",
        },
      },
    );
  }
  try {
    const signingKey = await importEd25519PrivateKey(keyPem);
    const store: OrderStore =
      storeOverride ??
      (env.LICENSE_ORDERS ? new KvOrderStore(env.LICENSE_ORDERS) : fallbackMemoryStore);
    const email = buildEmailAdapter(env);
    const secrets = buildProviderSecrets(env);
    const handler = createWebhookHandler({ signingKey, store, email, secrets });
    return await handler(request);
  } catch {
    return new Response(
      JSON.stringify({ ok: false, error: "internal server error" }),
      {
        status: 500,
        headers: {
          "content-type": "application/json; charset=utf-8",
          "cache-control": "no-store",
        },
      },
    );
  }
}

export default {
  async fetch(request: Request, env: WorkerEnv): Promise<Response> {
    return handleWorkerFetch(request, env);
  },
};
