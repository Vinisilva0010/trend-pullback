import { describe, expect, it, vi } from "vitest";
import { base58Decode, chainChecks, fields, GENESIS, localChecks, merkleRoot, parseReceiptAccount, sha256Hex, type ReceiptInput } from "./receiptCheck";

// Receipt 1 as the Rust tool wrote it and recorded it on devnet (8 Dec 2026).
const SCAN: ReceiptInput = {
  n: 1,
  kind: "scan",
  hash: "6932d4dc6f1b018e563e374aacaf9e575fddda9cf5b86cb0e2e4bd2de2e6b62e",
  prev: GENESIS,
  preimage:
    "tp-longtail-scan-v1|n=1|prev=0000000000000000000000000000000000000000000000000000000000000000|day=2026-12-08|coins=85|root=50aa3e4a35df5f389193614cbdec5a02c3df14eba215083ff21199c3a6063410|rules=a301c2ab6c4d",
  address: "BrM45ck9K5TnRAmmdRpYCUEn2KcrD68fEZTAqKLahKq1",
};
const PROGRAM = "GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq";
const BOOK = "96FXNz53TAzz5WKaJkYVsQimnMuqN9pU5yYJGu4KeEHW";

function hexBytes(h: string): number[] {
  return h.match(/../g)!.map((b) => parseInt(b, 16));
}

function account(hash: string, kind: number): Uint8Array {
  const data = new Uint8Array(130);
  data.set([39, 154, 73, 106, 80, 102, 145, 153], 0);
  data.set(base58Decode(BOOK), 8);
  const view = new DataView(data.buffer);
  view.setBigUint64(40, 1n, true);
  data.set(hexBytes(GENESIS), 48);
  data.set(hexBytes(hash), 80);
  data[112] = kind;
  view.setBigUint64(113, 531026535n, true);
  view.setBigInt64(121, 1_765_245_720n, true);
  return data;
}

describe("receipt check", () => {
  it("hashes the receipt text like the Rust tool", async () => {
    expect(await sha256Hex(SCAN.preimage)).toBe(SCAN.hash);
    expect(fields(SCAN.preimage).root).toBe("50aa3e4a35df5f389193614cbdec5a02c3df14eba215083ff21199c3a6063410");
  });

  it("builds the Merkle root like the Rust tool", async () => {
    // Same vector as the_merkle_root_matches_the_web_verifier in receipt.rs.
    expect(await merkleRoot(["a", "b", "c"])).toBe("36642e73c2540ab121e3a6bf9545b0a24982cd830eb13d3cd19de3ce6c021ec1");
    expect(await merkleRoot([])).toBe(GENESIS);
  });

  it("decodes base58 public keys", () => {
    expect(base58Decode("11111111111111111111111111111111")).toEqual(new Uint8Array(32));
    expect(base58Decode(PROGRAM).length).toBe(32);
    expect(() => base58Decode("0OIl")).toThrow();
  });

  it("passes a good receipt and fails a changed one", async () => {
    expect((await localChecks(SCAN, null, null)).every((c) => c.ok)).toBe(true);
    const changed = { ...SCAN, preimage: SCAN.preimage.replace("coins=85", "coins=86") };
    expect((await localChecks(changed, null, null))[0]!.ok).toBe(false);
    const wrongLines = await localChecks(SCAN, null, ["coin=a"]);
    expect(wrongLines.at(-1)!.ok).toBe(false);
  });

  it("reads the receipt account and refuses other accounts", () => {
    const a = parseReceiptAccount(account(SCAN.hash, 2));
    expect([a.n, a.hash, a.kind, a.slot]).toEqual([1n, SCAN.hash, 2, 531026535n]);
    const other = account(SCAN.hash, 2);
    other[0] = 0;
    expect(() => parseReceiptAccount(other)).toThrow();
  });

  it("compares the devnet account with the receipt", async () => {
    const reply = (data: Uint8Array, owner = PROGRAM) =>
      new Response(JSON.stringify({ result: { value: { owner, data: [Buffer.from(data).toString("base64"), "base64"] } } }));
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    fetchMock.mockResolvedValueOnce(reply(account(SCAN.hash, 2)));
    expect((await chainChecks(SCAN, PROGRAM, BOOK)).checks.every((c) => c.ok)).toBe(true);
    fetchMock.mockResolvedValueOnce(reply(account(SCAN.hash, 2), BOOK));
    expect((await chainChecks(SCAN, PROGRAM, BOOK)).checks[0]!.ok).toBe(false);
    fetchMock.mockResolvedValueOnce(reply(account("11".repeat(32), 2)));
    expect((await chainChecks(SCAN, PROGRAM, BOOK)).checks.some((c) => !c.ok)).toBe(true);
    fetchMock.mockResolvedValueOnce(new Response(JSON.stringify({ result: { value: null } })));
    expect((await chainChecks(SCAN, PROGRAM, BOOK)).checks[0]!.ok).toBe(false);
    vi.unstubAllGlobals();
  });
});
