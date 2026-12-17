"use client";
import { Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api, errorMessage } from "@/lib/api";
import type { AuthConfig, LinkRequest, LinkResponse, Me, Profile, ProfileUpdate } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { addressFrom, normalizePhone } from "@/lib/validation";
import { useApp } from "../app-context";
import { useForm } from "../form";
import { fetchLegalDocument, useWhatsappMode } from "../legal-consents";
import { PROFILE_REQUIRED, ProfileFields } from "../profile-fields";
import { Reaccept } from "./reaccept";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError, PageTitle } from "../ui";

const PROVIDERS: Record<string, string> = { google: "Google", microsoft: "Microsoft" };

function Providers({ me, linked, error }: { me: Me; linked?: string; error?: string }) {
  const config = useResource("auth-config", () => api.get<AuthConfig>("/auth/config"));
  const action = useAction();
  const [password, setPassword] = useState("");
  const names = (["google", "microsoft"] as const).filter((n) => config.data?.providers[n] || me.linkedProviders.includes(n));
  const unlinked = names.filter((n) => !me.linkedProviders.includes(n));

  async function link(name: string) {
    await action.run(async () => {
      const body: LinkRequest = me.hasPassword ? { password } : {};
      const response = await api.post<LinkResponse>(`/auth/oidc/${name}/link`, { body });
      window.location.assign(response.authorizationUrl);
    });
  }

  return (
    <>
      {linked && me.linkedProviders.includes(linked) && <Alert tone="success">{t.profile.linked(PROVIDERS[linked] ?? linked)}</Alert>}
      {error && <Alert tone="danger">{t.auth.oidcErrors[error] ?? t.auth.oidcErrors.oidc_failed}</Alert>}
      {names.length > 0 && (
        <Card as="section">
          <Stack space="3">
            <Heading as="h2" size="lg">{t.profile.providersTitle}</Heading>
            {names.filter((n) => me.linkedProviders.includes(n)).map((n) => <p key={n}>{t.profile.isLinked(PROVIDERS[n]!)}</p>)}
            {unlinked.length > 0 && (me.hasPassword ? (
              <div className="app-field">
                <Label htmlFor="link-password">{t.profile.linkPassword}</Label>
                <Input id="link-password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
              </div>
            ) : <p className="app-caption">{t.profile.linkRecent}</p>)}
            {action.error !== undefined && <Alert tone="danger">{errorMessage(action.error)}</Alert>}
            {unlinked.map((n) => (
              <div key={n}>
                <Button variant="outline" loading={action.pending} disabled={me.hasPassword && !password} onClick={() => link(n)}>{t.profile.link(PROVIDERS[n]!)}</Button>
              </div>
            ))}
          </Stack>
        </Card>
      )}
    </>
  );
}

function WhatsappPreference({ granted, onChange }: { granted: boolean; onChange: () => void }) {
  const { slug } = useApp();
  const mode = useWhatsappMode();
  const notice = useResource(`wa-notice:${slug}`, () => fetchLegalDocument(slug, "whatsapp_notice"));
  const [state, setState] = useState<{ pending?: boolean; error?: string }>({});

  async function set(value: boolean) {
    setState({ pending: true });
    try {
      // Revocation must never depend on a published notice.
      await api.put(`/b/${slug}/me/preferences/whatsapp`, { body: { granted: value, noticeDocumentId: notice.data?.id } });
      setState({});
      onChange();
    } catch (error) {
      setState({ error: errorMessage(error) });
    }
  }

  const off = !mode || mode === "disabled";
  // Revocation stays available even when the channel is off.
  if (off && !granted) return null;
  return (
    <Card as="section">
      <Heading as="h2" size="lg">{t.profile.whatsappTitle}{mode === "simulated" ? ` (${t.legal.simulated})` : ""}</Heading>
      <p role="status" className="app-secondary">{granted ? t.profile.granted : t.profile.notGranted}</p>
      {!granted && notice.data && (
        <details>
          <summary>{t.legal.whatsappNotice}</summary>
          <p className="app-secondary" style={{ whiteSpace: "pre-wrap" }}>{notice.data.content}</p>
        </details>
      )}
      {state.error && <Alert tone="danger">{state.error}</Alert>}
      {granted ? (
        <Button variant="outline" loading={state.pending} onClick={() => set(false)}>{t.profile.revoke}</Button>
      ) : (
        <Button variant="outline" loading={state.pending} disabled={!notice.data} onClick={() => set(true)}>{t.profile.grant}</Button>
      )}
    </Card>
  );
}

function ProfileForm({ profile, onSaved }: { profile: Profile; onSaved: () => void }) {
  const { slug } = useApp();
  const [saved, setSaved] = useState(false);
  const form = useForm(PROFILE_REQUIRED, async (values) => {
    setSaved(false);
    await api.patch(`/b/${slug}/me/profile`, {
      body: {
        givenNames: values.givenNames!.trim(),
        familyNames: values.familyNames!.trim(),
        whatsappPhone: normalizePhone(values.whatsappPhone!),
        address: addressFrom(values),
      } satisfies ProfileUpdate,
    });
    setSaved(true);
    onSaved();
  });
  return (
    <form onSubmit={form.onSubmit} noValidate>
      <Stack space="4">
        {form.summary}
        {saved && <Alert tone="success">{t.profile.saved}</Alert>}
        <p className="app-secondary">{t.fields.email}: {profile.email}. {t.profile.emailReadonly}</p>
        <ProfileFields errors={form.errors} initial={profile} />
        <p className="app-caption">{t.profile.phoneNote}</p>
        <Button type="submit" loading={form.pending}>{t.common.save}</Button>
      </Stack>
    </form>
  );
}

function ProfileContent() {
  const { slug } = useApp();
  const profile = useResource(`profile:${slug}`, () => api.get<Profile>(`/b/${slug}/me/profile`));
  // Keep the last loaded profile while refreshing so the form and its messages are not remounted.
  const [last, setLast] = useState<Profile>();
  if (profile.data && profile.data !== last) setLast(profile.data);
  if (profile.status === "error") return <LoadError error={profile.error} onRetry={profile.reload} />;
  const data = profile.data ?? last;
  if (!data) return <Loading />;
  return (
    <>
      {!data.legalCurrent && <Reaccept onAccepted={profile.reload} />}
      <ProfileForm profile={data} onSaved={profile.reload} />
      <WhatsappPreference granted={data.whatsappConsent} onChange={profile.reload} />
      <Link href="/cuenta/privacidad">{t.profile.privacyLink}</Link>
    </>
  );
}

export function ProfilePage({ linked, error }: { linked?: string; error?: string }) {
  return (
    <Stack space="6" className="app-narrow">
      <PageTitle>{t.profile.title}</PageTitle>
      <RequireSession>
        {(me) => (
          <>
            <Providers me={me} linked={linked} error={error} />
            <ProfileContent />
          </>
        )}
      </RequireSession>
    </Stack>
  );
}
