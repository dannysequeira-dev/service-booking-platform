import type { Metadata } from "next";
import { Onboarding } from "@/components/account/onboarding";
import { t } from "@/i18n/es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: t.auth.onboardingTitle };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  return <Onboarding next={first((await searchParams).next)} />;
}
