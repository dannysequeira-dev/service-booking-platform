import type { Metadata } from "next";
import { RolesPage } from "@/components/admin/roles";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.roles };

export default function Page() {
  return <RolesPage />;
}
