import type { Metadata } from "next";
import { AcceptInvite } from "@/components/auth/accept-invite";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.auth.inviteTitle };

export default function Page() {
  return <AcceptInvite />;
}
