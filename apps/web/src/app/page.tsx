import { Badge, Button, Card, CardTitle } from "@neshel-ui/components";
import { Grid, Stack } from "@neshel-ui/layout";
import { Heading, Paragraph } from "@neshel-ui/typography";
import Link from "next/link";
import { ContactDetails } from "@/components/contact";
import { Alert, Avatar, specialtyNames } from "@/components/ui";
import { t } from "@/i18n/es-CR";
import { formatMoney } from "@/lib/format";
import { getBusiness, getPublishedProfessionals, getServices } from "@/lib/server";

export default async function HomePage() {
  const [business, services] = await Promise.all([getBusiness(), getServices()]);
  const professionals = services ? await getPublishedProfessionals(services) : null;

  return (
    <Stack space="12">
      <Stack space="4" alignX="start">
        <Heading as="h1" size={{ base: "3xl", md: "4xl" }} wrap="balance">{t.home.heading}</Heading>
        <Paragraph tone="muted" measure="comfortable">{t.home.lead}</Paragraph>
        <Button asChild size="lg"><Link href="/reservar">{t.nav.book}</Link></Button>
      </Stack>

      <Stack as="section" space="4" id="servicios">
        <Heading as="h2" size="xl">{t.home.services}</Heading>
        {services === null && <Alert tone="danger">{t.home.unavailable}</Alert>}
        {services?.length === 0 && <p className="app-secondary">{t.home.noServices}</p>}
        <Grid columns={{ base: 1, md: 2, lg: 3 }} space="4">
          {services?.map((s) => (
            <Card key={s.id} as="article">
              <CardTitle>{s.name}</CardTitle>
              {s.description && <p className="app-secondary">{s.description}</p>}
              <p className="app-caption">
                {[
                  s.defaultDurationMinutes && t.common.minutes(s.defaultDurationMinutes),
                  typeof s.priceMinor === "number" && s.currency && formatMoney(s.priceMinor, s.currency),
                ].filter(Boolean).join(" · ")}
              </p>
            </Card>
          ))}
        </Grid>
        {services && services.length > 0 && <p className="app-caption">{t.home.estimate}</p>}
      </Stack>

      <Stack as="section" space="4">
        <Heading as="h2" size="xl">{t.home.professionals}</Heading>
        {professionals === null && <Alert tone="danger">{t.home.unavailable}</Alert>}
        {professionals?.length === 0 && <p className="app-secondary">{t.home.noProfessionals}</p>}
        <Grid columns={{ base: 1, md: 2 }} space="4">
          {professionals?.map((p) => (
            <Card key={p.id} as="article">
              <div className="app-row">
                <Avatar name={p.displayName} photoUrl={p.photoUrl} />
                <CardTitle>{p.displayName}</CardTitle>
              </div>
              {p.bio && <p className="app-secondary">{p.bio}</p>}
              <div className="app-row">
                {specialtyNames(p.specialties).map((name) => <Badge key={name} variant="outline">{name}</Badge>)}
              </div>
            </Card>
          ))}
        </Grid>
      </Stack>

      {business && (
        <Stack as="section" space="3">
          <Heading as="h2" size="xl">{t.home.contact}</Heading>
          <ContactDetails business={business} />
        </Stack>
      )}
    </Stack>
  );
}
