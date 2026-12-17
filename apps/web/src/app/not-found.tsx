import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { PageTitle } from "@/components/ui";
import { t } from "@/i18n/es-CR";

export default function NotFound() {
  return (
    <Stack space="4" className="app-narrow">
      <PageTitle>{t.notFound.title}</PageTitle>
      <Link href="/">{t.notFound.home}</Link>
    </Stack>
  );
}
