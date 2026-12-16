import type { Metadata } from "next";
import { ServicesPage } from "@/components/admin/services";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.services };

export default function Page() {
  return <ServicesPage />;
}
