import { NextResponse, type NextRequest } from "next/server";
import { SESSION_COOKIE, verifySession } from "@/lib/session";
import { env } from "@/lib/env";

// Runs before every page: strict Content Security Policy with a fresh nonce,
// and a redirect to /login without a valid session. API routes check the
// session (or the ingest token) themselves.

// "/longtail" is the public hackathon page: it shows public data only
// (receipts, scan lines, paper trades) and has no write endpoint.
const PUBLIC_PAGES = new Set(["/login", "/longtail"]);

function csp(nonce: string, dev: boolean): string {
  return [
    "default-src 'self'",
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${dev ? " 'unsafe-eval'" : ""}`,
    // Charts and React set inline styles; scripts stay locked to the nonce.
    "style-src 'self' 'unsafe-inline'",
    // Token logos on the public Long Tail page come from CoinGecko's image hosts.
    "img-src 'self' blob: data: https://coin-images.coingecko.com https://assets.coingecko.com",
    "font-src 'self'",
    // Solana devnet: the Long Tail page reads the receipt accounts itself.
    "connect-src 'self' https://data-api.binance.vision wss://data-stream.binance.vision https://api.devnet.solana.com",
    "worker-src 'self'",
    "manifest-src 'self'",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    ...(dev ? [] : ["upgrade-insecure-requests"]),
  ].join("; ");
}

export async function proxy(request: NextRequest) {
  const { pathname } = request.nextUrl;
  if (!PUBLIC_PAGES.has(pathname)) {
    const ok = await verifySession(request.cookies.get(SESSION_COOKIE)?.value, env("SESSION_SECRET"));
    if (!ok) {
      const url = request.nextUrl.clone();
      url.pathname = "/login";
      url.search = "";
      return NextResponse.redirect(url);
    }
  }
  const nonce = btoa(crypto.randomUUID());
  const policy = csp(nonce, process.env.NODE_ENV === "development");
  const headers = new Headers(request.headers);
  headers.set("x-nonce", nonce);
  headers.set("Content-Security-Policy", policy);
  const response = NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", policy);
  return response;
}

export const config = {
  matcher: [
    {
      source: "/((?!api|_next/static|_next/image|favicon.ico|icon-|apple-touch-icon|manifest.webmanifest|sw.js).*)",
      missing: [
        { type: "header", key: "next-router-prefetch" },
        { type: "header", key: "purpose", value: "prefetch" },
      ],
    },
  ],
};
