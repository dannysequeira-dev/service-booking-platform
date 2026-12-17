import type { Metadata } from "next";
import { RegisterForm } from "@/components/auth/register-form";
import { t } from "@/i18n/es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: t.auth.register };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  return <RegisterForm next={first((await searchParams).next)} />;
}
