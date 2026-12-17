"use client";
import { Card } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { Profile } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { AcceptLegal } from "../booking/confirm";

/** Shown when a newer mandatory version exists. Only booking is blocked. */
export function Reaccept({ onAccepted }: { onAccepted: () => void }) {
  return (
    <Card as="section">
      <Stack space="3">
        <Heading as="h2" size="lg">{t.legal.reacceptTitle}</Heading>
        <p className="app-secondary">{t.legal.reacceptLead}</p>
        <AcceptLegal onAccepted={onAccepted} />
      </Stack>
    </Card>
  );
}

/** Self-loading variant for pages that do not already hold the profile. */
export function ReacceptNotice() {
  const { slug, session } = useApp();
  const customer = session.data?.customerProfiles.some((p) => p.businessSlug === slug);
  const profile = useResource(customer ? `legal-state:${slug}` : null, () => api.get<Profile>(`/b/${slug}/me/profile`));
  return profile.data?.legalCurrent === false ? <Reaccept onAccepted={profile.reload} /> : null;
}
