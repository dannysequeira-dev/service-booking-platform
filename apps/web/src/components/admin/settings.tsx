"use client";
import { Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, type InputHTMLAttributes, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { api, errorCode } from "@/lib/api";
import type { Business, Settings, SettingsRequest } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { useResource } from "@/lib/use-resource";
import { Loading, LoadError } from "../ui";
import { ActionResult, Check } from "./common";
import { AdminPage, useAdmin } from "./shell";

const TEXT = ["displayName", "legalName", "contactEmail", "contactPhone", "contactAddress", "timezone"] as const;
const NUMBERS = ["leadMinutes", "horizonDays", "cancellationCutoffMinutes", "slotStepMinutes", "reminderOffsetMinutes"] as const;

function SettingsForm({ settings, onReload }: { settings: Settings; onReload: () => void }) {
  const { base, can } = useAdmin();
  const action = useAction();
  const editable = can("settings.write");
  // Keyed by version so it is read again after each save.
  const mode = useResource(`whatsapp-mode:${settings.slug}:${settings.version}`, () => api.get<Business>(`/b/${settings.slug}/public/business`)).data?.whatsapp;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const body: SettingsRequest = {
      version: settings.version,
      ...Object.fromEntries(TEXT.map((k) => [k, String(form.get(k) ?? "").trim()])),
      ...Object.fromEntries(NUMBERS.map((k) => [k, Number(form.get(k))])),
      reminderEnabled: form.get("reminderEnabled") === "on",
      whatsappEnabled: form.get("whatsappEnabled") === "on",
    };
    let code = "";
    const ok = await action.run(async () => {
      try {
        await api.patch(`${base}/settings`, { body });
      } catch (error) {
        code = errorCode(error);
        throw error;
      }
    }, a.saved);
    if (ok || code === "VERSION_CONFLICT") onReload();
  }

  const field = (name: (typeof TEXT)[number] | (typeof NUMBERS)[number], label: string, extra: InputHTMLAttributes<HTMLInputElement> = {}) => (
    <div className="app-field">
      <Label htmlFor={name}>{label}</Label>
      <Input id={name} name={name} disabled={!editable} defaultValue={settings[name] ?? ""} {...extra} />
    </div>
  );
  const number = (name: (typeof NUMBERS)[number], label: string, min: number, max: number) => field(name, label, { type: "number", min, max, required: true });

  return (
    <Card>
      {/* Remounting on a new version shows the stored values again. */}
      <form key={settings.version} onSubmit={submit}>
        <Stack space="4">
          <Heading as="h2" size="xl">{a.settings.business}</Heading>
          <div className="app-filters">
            {field("displayName", a.settings.displayName, { required: true, maxLength: 200 })}
            {field("legalName", a.settings.legalName, { maxLength: 200 })}
            {field("contactEmail", a.settings.contactEmail, { type: "email" })}
            {field("contactPhone", a.settings.contactPhone, { type: "tel", maxLength: 32 })}
            {field("contactAddress", a.settings.contactAddress, { maxLength: 500 })}
            {field("timezone", a.settings.timezone, { required: true })}
          </div>
          <p className="app-caption">{a.settings.timezoneHint}</p>
          <Heading as="h2" size="xl">{a.settings.booking}</Heading>
          <div className="app-filters">
            {number("leadMinutes", a.settings.leadMinutes, 0, 43200)}
            {number("horizonDays", a.settings.horizonDays, 1, 730)}
            {number("cancellationCutoffMinutes", a.settings.cutoff, 0, 43200)}
            {number("slotStepMinutes", a.settings.step, 5, 240)}
          </div>
          <p className="app-caption">{a.settings.fixed(settings.bufferMinutes, settings.currency)}</p>
          <Heading as="h2" size="xl">{a.settings.reminders}</Heading>
          <Check name="reminderEnabled" label={a.settings.reminderEnabled} defaultChecked={settings.reminderEnabled} disabled={!editable} />
          {number("reminderOffsetMinutes", a.settings.reminderOffset, 1, 43200)}
          <Heading as="h2" size="xl">{a.settings.whatsapp}</Heading>
          <Check name="whatsappEnabled" label={a.settings.whatsappEnabled} defaultChecked={settings.whatsappEnabled} disabled={!editable} />
          {mode && <p className="app-caption">{mode === "simulated" ? a.settings.whatsappSimulated : mode === "live" ? a.settings.whatsappLive : a.settings.whatsappInactive}</p>}
          {editable && <div><Button type="submit" loading={action.pending}>{t.common.save}</Button></div>}
        </Stack>
      </form>
      <ActionResult state={action} />
    </Card>
  );
}

function SettingsView() {
  const { base } = useAdmin();
  const settings = useResource("settings", () => api.get<Settings>(`${base}/settings`));
  const [shown, setShown] = useState(settings.data);
  if (settings.status === "ready" && settings.data !== shown) setShown(settings.data);
  if (settings.status === "error") return <LoadError error={settings.error} onRetry={settings.reload} />;
  const data = settings.data ?? shown;
  return data ? <SettingsForm settings={data} onReload={settings.reload} /> : <Loading />;
}

export function SettingsPage() {
  return (
    <AdminPage title={a.settings.title} any={["settings.read"]}>
      <SettingsView />
    </AdminPage>
  );
}
