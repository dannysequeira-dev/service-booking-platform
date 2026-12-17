"use client";
import { AppShell, AppShellMain, Sidebar, SidebarContent, SidebarGroup, SidebarItem, SidebarTrigger } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { createContext, type ReactNode, useContext } from "react";
import { a } from "@/i18n/admin-es-CR";
import { ADMIN_NAV, hasAny } from "@/lib/admin";
import { api } from "@/lib/api";
import type { Business, Me, Membership } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError, PageTitle } from "../ui";

interface AdminValue {
  me: Me;
  membership: Membership;
  business: Business;
  /** `/b/{slug}/admin` */
  base: string;
  can: (...keys: string[]) => boolean;
}

const AdminContext = createContext<AdminValue | null>(null);

export function useAdmin(): AdminValue {
  const value = useContext(AdminContext);
  if (!value) throw new Error("AdminShell is missing");
  return value;
}

function Frame({ me, membership, children }: { me: Me; membership: Membership; children: ReactNode }) {
  const { slug } = useApp();
  const pathname = usePathname();
  const business = useResource(`business:${slug}`, () => api.get<Business>(`/b/${slug}/public/business`));
  const can = (...keys: string[]) => hasAny(membership, ...keys);
  const items = ADMIN_NAV.filter((item) => can(...item.any));

  if (business.status === "error") return <LoadError error={business.error} onRetry={business.reload} />;
  if (business.status === "loading") return <Loading />;
  return (
    <AdminContext.Provider value={{ me, membership, business: business.data, base: `/b/${slug}/admin`, can }}>
      <AppShell breakpoint="lg" className="app-admin">
        <Sidebar collapsible="none" mobileTitle={a.navLabel} closeLabel={a.closeNav}>
          <SidebarContent aria-label={a.navLabel}>
            <SidebarGroup>
              {items.map((item) => (
                <SidebarItem key={item.href} asChild active={pathname === item.href || (item.href !== "/admin" && pathname.startsWith(`${item.href}/`))}>
                  <Link href={item.href}>{a.nav[item.key]}</Link>
                </SidebarItem>
              ))}
            </SidebarGroup>
          </SidebarContent>
        </Sidebar>
        <AppShellMain className="app-admin-main">
          <SidebarTrigger label={a.openNav} className="app-admin-trigger neshel-button">{a.openNav}</SidebarTrigger>
          {items.length === 0 ? <Alert>{a.noSections}</Alert> : children}
        </AppShellMain>
      </AppShell>
    </AdminContext.Provider>
  );
}

export function AdminShell({ children }: { children: ReactNode }) {
  const { slug } = useApp();
  return (
    <RequireSession>
      {(me) => {
        const membership = me.memberships.find((m) => m.businessSlug === slug);
        return membership ? <Frame me={me} membership={membership}>{children}</Frame> : <Alert tone="warning">{a.noAccess}</Alert>;
      }}
    </RequireSession>
  );
}

/** Section wrapper: title plus a client-side permission check (the API is the authority). */
export function AdminPage({ title, any, actions, children }: { title: string; any: readonly string[]; actions?: ReactNode; children: ReactNode }) {
  const { can } = useAdmin();
  return (
    <Stack space="4">
      <div className="app-row app-row-between">
        <PageTitle>{title}</PageTitle>
        {actions}
      </div>
      {can(...any) ? children : <Alert tone="warning">{a.noPermission}</Alert>}
    </Stack>
  );
}
