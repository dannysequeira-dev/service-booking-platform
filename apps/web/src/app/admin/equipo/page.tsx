import type { Metadata } from "next";
import { TeamPage } from "@/components/admin/team";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.team };

export default function Page() {
  return <TeamPage />;
}
