import type { Metadata } from "next";
import { AgendaPage } from "@/components/admin/agenda";
import { a } from "@/i18n/admin-es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: a.nav.agenda };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  return <AgendaPage appointmentId={first((await searchParams).cita)} />;
}
