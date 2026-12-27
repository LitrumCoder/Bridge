/**
 * Idempotency store for issued license orders (in-memory + Cloudflare Workers KV).
 */

import type { LicensePlan } from "./license.ts";

export interface IssuedOrderRecord {
  orderKey: string;
  provider: string;
  orderId: string;
  licenseId: string;
  licenseKey: string;
  plan: LicensePlan;
  holder: string;
  email: string | null;
  issuedAt: number;
  expiresAt: number | null;
  maxDevices: number;
}

export interface OrderStore {
  get(orderKey: string): Promise<IssuedOrderRecord | null>;
  put(orderKey: string, record: IssuedOrderRecord): Promise<void>;
}

/**
 * In-memory idempotency store for Node deployments and automated tests.
 */
export class MemoryOrderStore implements OrderStore {
  private readonly records = new Map<string, IssuedOrderRecord>();

  async get(orderKey: string): Promise<IssuedOrderRecord | null> {
    return this.records.get(orderKey) ?? null;
  }

  async put(orderKey: string, record: IssuedOrderRecord): Promise<void> {
    this.records.set(orderKey, record);
  }

  size(): number {
    return this.records.size;
  }
}

/**
 * Minimal subset of Cloudflare Workers `KVNamespace` used by `KvOrderStore`.
 */
export interface KvNamespaceLike {
  get(key: string): Promise<string | null>;
  put(key: string, value: string): Promise<void>;
}

/**
 * Cloudflare Workers KV idempotency store.
 */
export class KvOrderStore implements OrderStore {
  private readonly kv: KvNamespaceLike;
  private readonly prefix: string;

  constructor(kv: KvNamespaceLike, prefix = "order:") {
    this.kv = kv;
    this.prefix = prefix;
  }

  async get(orderKey: string): Promise<IssuedOrderRecord | null> {
    const raw = await this.kv.get(`${this.prefix}${orderKey}`);
    if (!raw) return null;
    return JSON.parse(raw) as IssuedOrderRecord;
  }

  async put(orderKey: string, record: IssuedOrderRecord): Promise<void> {
    await this.kv.put(`${this.prefix}${orderKey}`, JSON.stringify(record));
  }
}
