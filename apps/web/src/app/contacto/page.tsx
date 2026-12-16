import { Stack } from "@neshel-ui/layout";
import type { Metadata } from "next";
import { ContactDetails } from "@/components/contact";
import { Alert, PageTitle } from "@/components/ui";
import { t } from "@/i18n/es-CR";
import { getBusiness } from "@/lib/server";

export const metadata: Metadata = { title: t.footer.contact };

export default async function Page() {
  const business = await getBusiness();
  return (
    <Stack space="4" className="app-medium">
      <PageTitle>{t.home.contact}</PageTitle>
      {business ? <ContactDetails business={business} /> : <Alert tone="danger">{t.home.unavailable}</Alert>}
    </Stack>
  );
}
