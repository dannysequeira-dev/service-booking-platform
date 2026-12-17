import type { Metadata } from "next";
import { LegalPage } from "@/components/legal-page";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.legal.titles.terms };

export default function Page() {
  return <LegalPage kind="terms" />;
}
