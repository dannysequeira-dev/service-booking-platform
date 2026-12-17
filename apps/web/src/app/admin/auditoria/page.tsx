import type { Metadata } from "next";
import { AuditPage } from "@/components/admin/audit";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.audit };

export default function Page() {
  return <AuditPage />;
}
