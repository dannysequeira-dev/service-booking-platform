"use client";
import { Button } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import Link from "next/link";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { AuthConfig, Me } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { safeNext } from "@/lib/validation";
import { Field, useForm } from "../form";
import { Alert, PageTitle } from "../ui";

/** The callback only returns to fixed pages; pick the closest one to `next`. */
export function returnTo(next?: string): "booking" | "profile" | "admin" | "appointments" {
  if (next?.startsWith("/reservar")) return "booking";
  if (next?.startsWith("/cuenta/perfil")) return "profile";
  if (next?.startsWith("/admin")) return "admin";
  return "appointments";
}

/** Buttons only for providers the server reports as enabled. */
export function ProviderButtons({ next }: { next?: string }) {
  const config = useResource("auth-config", () => api.get<AuthConfig>("/auth/config"));
  const providers = config.data?.providers;
  if (!providers?.google && !providers?.microsoft) return null;
  return (
    <div className="app-row">
      {(["google", "microsoft"] as const).map((name) =>
        providers[name] ? (
          <Button key={name} asChild variant="outline">
            <a href={`/api/v1/auth/oidc/${name}/start?returnTo=${returnTo(next)}`}>{t.auth[name]}</a>
          </Button>
        ) : null,
      )}
    </div>
  );
}

export function LoginForm({ next, error }: { next?: string; error?: string }) {
  const form = useForm(["email", "password"], async (values) => {
    await api.post("/auth/login", { body: { email: values.email!.trim(), password: values.password } });
    // The CSRF token is bound to the old cookie; a full navigation also reloads the session.
    api.resetCsrf();
    // An account whose profile still needs completing (e.g. after a password reset) goes there first.
    const me = await api.get<Me>("/auth/me").catch(() => null);
    // Staff without a customer profile have nothing under "my appointments".
    const staffOnly = Boolean(me?.memberships.length) && me?.customerProfiles.length === 0;
    const target = safeNext(next, staffOnly ? "/admin" : undefined);
    window.location.assign(me?.emailVerified && me.onboardingRequired ? `/onboarding?next=${encodeURIComponent(target)}` : target);
  });
  return (
    <Stack space="6" className="app-narrow">
      <PageTitle>{t.auth.login}</PageTitle>
      {error && <Alert tone="danger">{t.auth.oidcErrors[error] ?? t.auth.oidcErrors.oidc_failed}</Alert>}
      <form onSubmit={form.onSubmit} noValidate>
        <Stack space="4">
          {form.summary}
          <Field name="email" type="email" label={t.fields.email} error={form.errors.email} autoComplete="email" required />
          <Field name="password" type="password" label={t.fields.password} error={form.errors.password} autoComplete="current-password" required />
          <Button type="submit" fullWidth loading={form.pending}>{t.auth.login}</Button>
        </Stack>
      </form>
      <ProviderButtons next={next} />
      <div className="app-row app-row-between">
        <Link href="/forgot-password">{t.auth.forgot}</Link>
        <Link href={`/registro${next ? `?next=${encodeURIComponent(safeNext(next))}` : ""}`}>{t.auth.noAccount}</Link>
      </div>
    </Stack>
  );
}
