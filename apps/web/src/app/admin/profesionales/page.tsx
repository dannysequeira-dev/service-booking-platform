import type { Metadata } from "next";
import { ProfessionalsPage } from "@/components/admin/professionals";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.professionals };

export default function Page() {
  return <ProfessionalsPage />;
}
