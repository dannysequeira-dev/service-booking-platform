import type { Metadata } from "next";
import { LegalAdminPage } from "@/components/admin/legal";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.legal };

export default function Page() {
  return <LegalAdminPage />;
}
