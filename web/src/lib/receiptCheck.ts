// Checks a long-tail receipt in the browser, without trusting this server:
// the SHA-256 of its text, the link to the previous receipt, the Merkle
// root of a daily scan, and the receipt account read straight from Solana
// devnet. The rules mirror crates/tp-data/src/receipt.rs and onchain.rs.

export const DEVNET_RPC = "https://api.devnet.solana.com";
export const GENESIS = "0".repeat(64);

/** Anchor discriminator of the `Receipt` account: sha256("account:Receipt")[..8]. */
const RECEIPT_TAG = [39, 154, 73, 106, 80, 102, 145, 153];
/** 8 tag + 32 book + 8 n + 32 prev + 32 hash + 1 kind + 8 slot + 8 time + 1 bump. */
const RECEIPT_SIZE = 130;
const KIND_CODE = { signal: 0, exit: 1, scan: 2 } as const;

export type ReceiptKind = keyof typeof KIND_CODE;

function hex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

async function digest(parts: Uint8Array[]): Promise<Uint8Array> {
  const size = parts.reduce((n, p) => n + p.length, 0);
  const all = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  return new Uint8Array(await crypto.subtle.digest("SHA-256", all));
}

const utf8 = (text: string) => new TextEncoder().encode(text);

export async function sha256Hex(text: string): Promise<string> {
  return hex(await digest([utf8(text)]));
}

/** Each line is SHA-256(0x00 ‖ line); each pair SHA-256(0x01 ‖ a ‖ b); an odd last hash moves up alone. */
export async function merkleRoot(lines: string[]): Promise<string> {
  if (lines.length === 0) return GENESIS;
  let level = await Promise.all(lines.map((l) => digest([Uint8Array.of(0), utf8(l)])));
  while (level.length > 1) {
    const next: Promise<Uint8Array>[] = [];
    for (let i = 0; i < level.length; i += 2) {
      const a = level[i]!;
      const b = level[i + 1];
      next.push(b ? digest([Uint8Array.of(1), a, b]) : Promise.resolve(a));
    }
    level = await Promise.all(next);
  }
  return hex(level[0]!);
}

/** The `name=value` fields of a receipt text. */
export function fields(preimage: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of preimage.split("|")) {
    const i = part.indexOf("=");
    if (i > 0) out[part.slice(0, i)] = part.slice(i + 1);
  }
  return out;
}

const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

export function base58Decode(text: string): Uint8Array {
  let n = 0n;
  for (const c of text) {
    const v = ALPHABET.indexOf(c);
    if (v < 0) throw new Error("invalid base58");
    n = n * 58n + BigInt(v);
  }
  const bytes: number[] = [];
  while (n > 0n) {
    bytes.unshift(Number(n % 256n));
    n /= 256n;
  }
  for (const c of text) {
    if (c !== "1") break;
    bytes.unshift(0);
  }
  return Uint8Array.from(bytes);
}

export interface ReceiptAccount {
  book: Uint8Array;
  n: bigint;
  prev: string;
  hash: string;
  kind: number;
  slot: bigint;
  unixTime: bigint;
}

/** Reads a receipt account, or throws when the bytes are not one. */
export function parseReceiptAccount(data: Uint8Array): ReceiptAccount {
  if (data.length < RECEIPT_SIZE - 1 || RECEIPT_TAG.some((b, i) => data[i] !== b)) {
    throw new Error("not a receipt account");
  }
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  return {
    book: data.slice(8, 40),
    n: view.getBigUint64(40, true),
    prev: hex(data.slice(48, 80)),
    hash: hex(data.slice(80, 112)),
    kind: data[112]!,
    slot: view.getBigUint64(113, true),
    unixTime: view.getBigInt64(121, true),
  };
}

function base64Decode(text: string): Uint8Array {
  const raw = atob(text);
  return Uint8Array.from(raw, (c) => c.charCodeAt(0));
}

/** Owner and data of an account on devnet, or null when it does not exist. */
export async function fetchAccount(address: string, rpc = DEVNET_RPC): Promise<{ owner: string; data: Uint8Array } | null> {
  const response = await fetch(rpc, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "getAccountInfo", params: [address, { encoding: "base64", commitment: "confirmed" }] }),
  });
  if (!response.ok) throw new Error(`devnet answered HTTP ${response.status}`);
  const body = (await response.json()) as { result?: { value: { owner: string; data: [string, string] } | null }; error?: { message?: string } };
  if (body.error) throw new Error(`devnet: ${body.error.message ?? "error"}`);
  const value = body.result?.value;
  if (!value) return null;
  return { owner: value.owner, data: base64Decode(value.data[0]) };
}

export interface Check {
  ok: boolean;
  text: string;
}

export interface ReceiptInput {
  n: number;
  kind: ReceiptKind;
  hash: string;
  prev: string;
  preimage: string;
  address: string | null;
}

/** Checks of a receipt that need no network: its hash, its number and its link. */
export async function localChecks(r: ReceiptInput, previous: ReceiptInput | null, scanLines: string[] | null): Promise<Check[]> {
  const f = fields(r.preimage);
  const computed = await sha256Hex(r.preimage);
  const checks: Check[] = [
    { ok: computed === r.hash, text: `SHA-256 of the receipt text is ${computed}${computed === r.hash ? ", equal to the receipt hash" : `, but the receipt says ${r.hash}`}.` },
    { ok: f.n === String(r.n) && f.prev === r.prev, text: `The text holds number ${f.n ?? "?"} and the previous hash ${short(f.prev ?? "?")}.` },
  ];
  const expected = previous ? previous.hash : r.n === 1 ? GENESIS : null;
  if (expected !== null) {
    checks.push({
      ok: r.prev === expected,
      text: previous ? `It points to receipt ${previous.n} (hash ${short(previous.hash)}).` : "It is the first receipt: it points to the all-zero genesis hash.",
    });
  }
  if (r.kind === "scan" && scanLines) {
    const root = await merkleRoot(scanLines);
    checks.push({
      ok: root === f.root && String(scanLines.length) === f.coins,
      text: `Merkle root of the ${scanLines.length} published scan lines is ${short(root)}${root === f.root ? ", equal to the root in the receipt" : `, but the receipt says ${short(f.root ?? "?")}`}.`,
    });
  }
  return checks;
}

/** Checks of the receipt account on devnet: owner, book, number, link, hash and kind. */
export async function chainChecks(r: ReceiptInput, program: string, book: string, rpc = DEVNET_RPC): Promise<{ checks: Check[]; unixTime: number | null; slot: number | null }> {
  if (!r.address) return { checks: [{ ok: false, text: "This receipt has no devnet address yet." }], unixTime: null, slot: null };
  const account = await fetchAccount(r.address, rpc);
  if (!account) return { checks: [{ ok: false, text: "Not on devnet yet: the daily sync sends it after the scan." }], unixTime: null, slot: null };
  const a = parseReceiptAccount(account.data);
  const bookBytes = base58Decode(book);
  const sameBook = a.book.length === bookBytes.length && a.book.every((b, i) => b === bookBytes[i]);
  const checks: Check[] = [
    { ok: account.owner === program, text: `The account belongs to the receipt program ${short(program)}.` },
    { ok: sameBook, text: `It is in the long-tail book ${short(book)}.` },
    { ok: a.n === BigInt(r.n) && a.prev === r.prev, text: `Devnet holds number ${a.n} and previous hash ${short(a.prev)}.` },
    { ok: a.hash === r.hash, text: `Devnet holds hash ${a.hash}${a.hash === r.hash ? ", equal to the recomputed one" : ", different from the receipt"}.` },
    { ok: a.kind === KIND_CODE[r.kind], text: `Kind on devnet: ${a.kind} (${r.kind}).` },
  ];
  return { checks, unixTime: Number(a.unixTime), slot: Number(a.slot) };
}

export function short(h: string): string {
  return h.length > 16 ? `${h.slice(0, 8)}…${h.slice(-6)}` : h;
}
