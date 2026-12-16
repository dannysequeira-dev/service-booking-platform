"use client";
import { Button } from "@neshel-ui/components";
import Link from "next/link";
import { usePathname } from "next/navigation";
import type { ReactNode } from "react";
import { t } from "@/i18n/es-CR";
import type { Me } from "@/lib/types";
import { useApp } from "./app-context";
import { Alert, Loading, LoadError } from "./ui";

/** Display convenience; the API enforces authorization. */
export function RequireSession({ children }: { children: (me: Me) => ReactNode }) {
  const { session } = useApp();
  const pathname = usePathname();
  if (session.status === "loading") return <Loading />;
  if (session.status === "error") return <LoadError error={session.error} onRetry={session.reload} />;
  if (!session.data) {
    return (
      <Alert>
        <p>{t.errors.UNAUTHENTICATED}</p>
        <Button asChild>
          <Link href={`/ingresar?next=${encodeURIComponent(pathname)}`}>{t.nav.login}</Link>
        </Button>
      </Alert>
    );
  }
  return <>{children(session.data)}</>;
}
