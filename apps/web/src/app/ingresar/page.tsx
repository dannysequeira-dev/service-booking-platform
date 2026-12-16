import type { Metadata } from "next";
import { LoginForm } from "@/components/auth/login-form";
import { t } from "@/i18n/es-CR";
import { first, type SearchParams } from "@/lib/params";

export const metadata: Metadata = { title: t.auth.login };

export default async function Page({ searchParams }: { searchParams: SearchParams }) {
  return <LoginForm next={first((await searchParams).next)} />;
}
