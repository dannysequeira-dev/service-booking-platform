import type { Metadata } from "next";
import { ProfilePage } from "@/components/account/profile";
import { t } from "@/i18n/es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: t.profile.title };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  const params = await searchParams;
  return <ProfilePage linked={first(params.linked)} error={first(params.error)} />;
}
