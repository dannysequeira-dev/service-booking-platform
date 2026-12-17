"use client";
import { Button, MobileMenu, MobileMenuContent, MobileMenuLink, MobileMenuNav, MobileMenuTrigger, Navbar, NavbarActions, NavbarBrand, NavbarLink, NavbarNav } from "@neshel-ui/components";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import { useApp } from "./app-context";

export function SiteHeader({ name }: { name: string }) {
  const pathname = usePathname();
  const { slug, session } = useApp();
  const staff = session.data?.memberships.some((m) => m.businessSlug === slug);
  const signedIn = Boolean(session.data);
  const links = [
    { href: "/#servicios", label: t.nav.services },
    { href: "/cuenta/citas", label: t.nav.appointments },
    signedIn ? { href: "/cuenta/perfil", label: t.nav.profile } : { href: "/ingresar", label: t.nav.login },
    ...(staff ? [{ href: "/admin", label: a.panel }] : []),
  ];

  async function logout() {
    await api.post("/auth/logout").catch(() => undefined);
    // Full navigation drops every piece of account data held in memory.
    // eslint-disable-next-line @next/next/no-location-assign-relative-destination -- intentional reload
    window.location.assign("/");
  }

  return (
    <Navbar>
      <MobileMenu>
        <MobileMenuTrigger label={t.nav.menu} />
        <MobileMenuContent title={t.nav.menuTitle}>
          <MobileMenuNav aria-label={t.nav.menuTitle}>
            {links.map((l) => (
              <MobileMenuLink key={l.href} asChild active={pathname === l.href}>
                <Link href={l.href}>{l.label}</Link>
              </MobileMenuLink>
            ))}
          </MobileMenuNav>
          {signedIn && <Button variant="outline" onClick={logout}>{t.nav.logout}</Button>}
        </MobileMenuContent>
      </MobileMenu>
      <NavbarBrand asChild>
        <Link href="/">{name}</Link>
      </NavbarBrand>
      <NavbarNav hideBelow="md" aria-label={t.nav.menuTitle}>
        {links.map((l) => (
          <NavbarLink key={l.href} asChild active={pathname === l.href}>
            <Link href={l.href}>{l.label}</Link>
          </NavbarLink>
        ))}
      </NavbarNav>
      <NavbarActions>
        {signedIn && <Button variant="ghost" className="app-desktop-only" onClick={logout}>{t.nav.logout}</Button>}
        <Button asChild>
          <Link href="/reservar">{t.nav.book}</Link>
        </Button>
      </NavbarActions>
    </Navbar>
  );
}
