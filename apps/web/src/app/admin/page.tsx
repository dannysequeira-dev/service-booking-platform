import type { Metadata } from "next";
import { DashboardPage } from "@/components/admin/dashboard";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.dashboard };

export default function Page() {
  return <DashboardPage />;
}
