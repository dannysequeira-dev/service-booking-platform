import type { Metadata } from "next";
import { PrivacyPage } from "@/components/account/privacy";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.privacyRequests.title };

export default function Page() {
  return <PrivacyPage />;
}
