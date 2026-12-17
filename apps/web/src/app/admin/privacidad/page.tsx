import type { Metadata } from "next";
import { PrivacyAdminPage } from "@/components/admin/privacy";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.privacy };

export default function Page() {
  return <PrivacyAdminPage />;
}
