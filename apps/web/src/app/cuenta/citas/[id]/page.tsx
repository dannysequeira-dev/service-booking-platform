import type { Metadata } from "next";
import { AppointmentDetailPage } from "@/components/account/appointment-detail";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.appointments.detail };

export default async function Page({ params }: { params: Promise<{ id: string }> }) {
  return <AppointmentDetailPage id={(await params).id} />;
}
