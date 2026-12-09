import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-sans/latin-700.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "@fontsource/ibm-plex-mono/latin-600.css";

// The public Long Tail page uses IBM Plex, served from this site (the CSP
// allows fonts from 'self' only).
export default function LongtailLayout({ children }: { children: React.ReactNode }) {
  return <div className="min-h-screen bg-paper font-plex text-ink">{children}</div>;
}
