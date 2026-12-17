import type { Metadata } from "next";
import { SettingsPage } from "@/components/admin/settings";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.settings };

export default function Page() {
  return <SettingsPage />;
}
