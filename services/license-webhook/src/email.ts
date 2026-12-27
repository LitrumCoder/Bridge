/**
 * License delivery email adapters: Resend API, generic HTTP SMTP webhook relay, and Console/dev.
 */

import type { LicensePlan } from "./license.ts";

export interface LicenseEmailMessage {
  to: string;
  holder: string;
  plan: LicensePlan;
  licenseId: string;
  licenseKey: string;
  expiresAt: number | null;
  orderId: string;
  provider: string;
}

export interface EmailSendResult {
  sent: boolean;
  adapter: string;
  messageId?: string;
}

export interface EmailAdapter {
  sendLicenseEmail(message: LicenseEmailMessage): Promise<EmailSendResult>;
}

function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export function formatLicenseEmailSubject(message: LicenseEmailMessage): string {
  const tier = message.plan === "team" ? "Team" : "Pro";
  return `Your Bridge ${tier} License Key (${message.licenseId})`;
}

export function formatLicenseEmailText(message: LicenseEmailMessage): string {
  const tier = message.plan === "team" ? "Team" : "Pro";
  const expiry =
    message.expiresAt === null
      ? "Never (Lifetime)"
      : new Date(message.expiresAt * 1000).toISOString();
  return [
    `Hello ${message.holder},`,
    "",
    `Thank you for purchasing Bridge ${tier}!`,
    "",
    "Your offline license key:",
    message.licenseKey,
    "",
    `License ID: ${message.licenseId}`,
    `Order ID:   ${message.orderId}`,
    `Expires:    ${expiry}`,
    "",
    "Activate in Bridge Desktop (Settings -> License) or via CLI:",
    `  bridge license activate "${message.licenseKey}"`,
  ].join("\n");
}

export function formatLicenseEmailHtml(message: LicenseEmailMessage): string {
  const tier = message.plan === "team" ? "Team" : "Pro";
  const expiry =
    message.expiresAt === null
      ? "Never (Lifetime)"
      : new Date(message.expiresAt * 1000).toISOString();
  return [
    `<p>Hello ${escapeHtml(message.holder)},</p>`,
    `<p>Thank you for purchasing <strong>Bridge ${tier}</strong>!</p>`,
    `<p>Your offline license key:</p>`,
    `<pre style="padding:12px;background:#111827;color:#f9fafb;border-radius:6px;overflow:auto;">${escapeHtml(message.licenseKey)}</pre>`,
    `<ul>`,
    `<li><strong>License ID:</strong> ${escapeHtml(message.licenseId)}</li>`,
    `<li><strong>Order ID:</strong> ${escapeHtml(message.orderId)}</li>`,
    `<li><strong>Expires:</strong> ${escapeHtml(expiry)}</li>`,
    `</ul>`,
    `<p>Activate in Bridge Desktop (<em>Settings &rarr; License</em>) or via CLI:</p>`,
    `<pre>bridge license activate "${escapeHtml(message.licenseKey)}"</pre>`,
  ].join("\n");
}

export class ResendEmailAdapter implements EmailAdapter {
  private readonly apiKey: string;
  private readonly from: string;
  private readonly fetchImpl: typeof fetch;

  constructor(apiKey: string, from: string, fetchImpl: typeof fetch = fetch) {
    this.apiKey = apiKey;
    this.from = from;
    this.fetchImpl = fetchImpl;
  }

  async sendLicenseEmail(message: LicenseEmailMessage): Promise<EmailSendResult> {
    const res = await this.fetchImpl("https://api.resend.com/emails", {
      method: "POST",
      headers: {
        Authorization: `Bearer ${this.apiKey}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        from: this.from,
        to: [message.to],
        subject: formatLicenseEmailSubject(message),
        text: formatLicenseEmailText(message),
        html: formatLicenseEmailHtml(message),
      }),
    });
    if (!res.ok) {
      const body = await res.text().catch(() => "");
      throw new Error(`Resend API error ${res.status}: ${body.slice(0, 200)}`);
    }
    const json = (await res.json().catch(() => ({}))) as { id?: string };
    return {
      sent: true,
      adapter: "resend",
      messageId: json.id,
    };
  }
}

export class SmtpWebhookAdapter implements EmailAdapter {
  private readonly endpointUrl: string;
  private readonly from: string;
  private readonly bearerToken?: string;
  private readonly fetchImpl: typeof fetch;

  constructor(
    endpointUrl: string,
    from: string,
    bearerToken?: string,
    fetchImpl: typeof fetch = fetch,
  ) {
    this.endpointUrl = endpointUrl;
    this.from = from;
    this.bearerToken = bearerToken;
    this.fetchImpl = fetchImpl;
  }

  async sendLicenseEmail(message: LicenseEmailMessage): Promise<EmailSendResult> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
    };
    if (this.bearerToken) {
      headers.Authorization = `Bearer ${this.bearerToken}`;
    }
    const res = await this.fetchImpl(this.endpointUrl, {
      method: "POST",
      headers,
      body: JSON.stringify({
        from: this.from,
        to: message.to,
        subject: formatLicenseEmailSubject(message),
        text: formatLicenseEmailText(message),
        html: formatLicenseEmailHtml(message),
        metadata: {
          order_id: message.orderId,
          license_id: message.licenseId,
          provider: message.provider,
        },
      }),
    });
    if (!res.ok) {
      const body = await res.text().catch(() => "");
      throw new Error(`SMTP webhook error ${res.status}: ${body.slice(0, 200)}`);
    }
    return { sent: true, adapter: "smtp-webhook" };
  }
}

/**
 * Dev & test email adapter: records delivered messages in memory without network I/O.
 */
export class ConsoleEmailAdapter implements EmailAdapter {
  public readonly sent: LicenseEmailMessage[] = [];
  private readonly quiet: boolean;

  constructor(quiet = false) {
    this.quiet = quiet;
  }

  async sendLicenseEmail(message: LicenseEmailMessage): Promise<EmailSendResult> {
    this.sent.push(message);
    if (!this.quiet) {
      console.info(
        `[license-email] provider=${message.provider} order=${message.orderId} license=${message.licenseId} plan=${message.plan} to=${message.to}`,
      );
    }
    return {
      sent: true,
      adapter: "console",
      messageId: `console_${message.licenseId}`,
    };
  }
}
