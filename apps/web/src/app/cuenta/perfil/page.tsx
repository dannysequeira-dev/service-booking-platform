import type { Metadata } from "next";
import { ProfilePage } from "@/components/account/profile";
import { t } from "@/i18n/es-CR";

export const metadata: Metadata = { title: t.profile.title };

export default function Page() {
  return <ProfilePage />;
}
