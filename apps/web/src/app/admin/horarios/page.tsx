import type { Metadata } from "next";
import { SchedulesPage } from "@/components/admin/schedules";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.schedules };

export default function Page() {
  return <SchedulesPage />;
}
