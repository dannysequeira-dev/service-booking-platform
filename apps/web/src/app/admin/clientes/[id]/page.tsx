import type { Metadata } from "next";
import { ClientDetailPage } from "@/components/admin/client-detail";
import { a } from "@/i18n/admin-es-CR";

export const metadata: Metadata = { title: a.nav.clients };

export default async function Page({ params }: { params: Promise<{ id: string }> }) {
  return <ClientDetailPage id={(await params).id} />;
}
