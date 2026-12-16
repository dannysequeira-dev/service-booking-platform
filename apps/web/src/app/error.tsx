"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Alert } from "@/components/ui";
import { t } from "@/i18n/es-CR";

export default function ErrorPage({ reset }: { reset: () => void }) {
  return (
    <Stack space="4" className="app-narrow">
      <Alert tone="danger">{t.crash}</Alert>
      <Button onClick={reset}>{t.common.retry}</Button>
    </Stack>
  );
}
