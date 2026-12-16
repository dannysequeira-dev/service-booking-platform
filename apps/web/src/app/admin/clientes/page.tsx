import type { Metadata } from "next";
import { ClientsPage } from "@/components/admin/clients";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.clients };

export default function Page() {
  return <ClientsPage />;
}
