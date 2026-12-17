import type { Metadata } from "next";
import { NotificationsPage } from "@/components/admin/notifications";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.notifications };

export default function Page() {
  return <NotificationsPage />;
}
