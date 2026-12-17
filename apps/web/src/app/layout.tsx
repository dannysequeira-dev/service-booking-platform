import { Container } from "@neshel-ui/layout";
import type { Metadata, Viewport } from "next";
import Link from "next/link";
import type { ReactNode } from "react";
import { AppProvider } from "@/components/app-context";
import { CookieNotice } from "@/components/cookie-notice";
import { SiteHeader } from "@/components/site-header";
import { t } from "@/i18n/es-CR";
import { businessSlug, getBusiness } from "@/lib/server";
import "./globals.css";

// Business data and the internal API address are runtime configuration.
export const dynamic = "force-dynamic";

export const metadata: Metadata = { title: { default: t.brandFallback, template: `%s · ${t.brandFallback}` } };
export const viewport: Viewport = { colorScheme: "light", themeColor: "#f8fafd" };

export default async function RootLayout({ children }: { children: ReactNode }) {
  const business = await getBusiness();
  return (
    <html lang="es-CR" data-neshel-theme="light">
      <body>
        <a href="#contenido" className="app-skip">{t.skipToContent}</a>
        <AppProvider slug={businessSlug()}>
          <SiteHeader name={business?.name ?? t.brandFallback} />
          <main id="contenido" tabIndex={-1} className="app-main">
            <Container size="xl" gutter="4">{children}</Container>
          </main>
          <footer className="app-footer">
            <Container size="xl" gutter="4">
              <CookieNotice />
              <nav aria-label={t.footer.label} className="app-row">
                <Link href="/terminos">{t.footer.terms}</Link>
                <Link href="/privacidad">{t.footer.privacy}</Link>
                <Link href="/cookies">{t.footer.cookies}</Link>
                <Link href="/contacto">{t.footer.contact}</Link>
              </nav>
            </Container>
          </footer>
        </AppProvider>
      </body>
    </html>
  );
}
