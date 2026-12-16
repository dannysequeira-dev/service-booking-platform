"use client";
import { Button, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { useState } from "react";
import { t } from "@/i18n/es-CR";
import { api } from "@/lib/api";
import type { Page, PrivacyRequest } from "@/lib/types";
import { useResource } from "@/lib/use-resource";
import { useApp } from "../app-context";
import { useForm } from "../form";
import { RequireSession } from "../require-session";
import { Alert, Loading, LoadError, PageTitle } from "../ui";

function Requests() {
  const { slug } = useApp();
  const [sent, setSent] = useState(false);
  const list = useResource(`privacy:${slug}`, async () => {
    const data = await api.get<PrivacyRequest[] | Page<PrivacyRequest>>(`/b/${slug}/me/privacy-requests`);
    return Array.isArray(data) ? data : data.items;
  });
  const form = useForm(["type"], async (values) => {
    await api.post(`/b/${slug}/me/privacy-requests`, { body: { type: values.type, details: values.details?.trim() || undefined } });
    setSent(true);
    list.reload();
  });
  return (
    <>
      <form onSubmit={form.onSubmit} noValidate>
        <Stack space="4">
          {form.summary}
          {sent && <Alert tone="success">{t.privacyRequests.sent}</Alert>}
          <div className="app-field">
            <Label htmlFor="type">{t.privacyRequests.type}</Label>
            <select id="type" name="type" className="neshel-input">
              {Object.entries(t.privacyRequests.types).map(([value, label]) => (
                <option key={value} value={value}>{label}</option>
              ))}
            </select>
          </div>
          <div className="app-field">
            <Label htmlFor="details">{t.privacyRequests.details} ({t.common.optional})</Label>
            <textarea id="details" name="details" className="neshel-input" maxLength={2000} />
          </div>
          <Button type="submit" loading={form.pending}>{t.privacyRequests.submit}</Button>
        </Stack>
      </form>
      <Heading as="h2" size="lg">{t.privacyRequests.history}</Heading>
      {list.status === "loading" && <Loading />}
      {list.status === "error" && <LoadError error={list.error} onRetry={list.reload} />}
      {list.status === "ready" && list.data.length === 0 && <p className="app-secondary">{t.privacyRequests.empty}</p>}
      {list.status === "ready" && list.data.length > 0 && (
        <ul className="app-list">
          {list.data.map((r) => (
            <li key={r.id}>{t.privacyRequests.types[r.type] ?? r.type}: {t.privacyRequests.status[r.status] ?? r.status}</li>
          ))}
        </ul>
      )}
    </>
  );
}

export function PrivacyPage() {
  return (
    <Stack space="6" className="app-narrow">
      <PageTitle>{t.privacyRequests.title}</PageTitle>
      <RequireSession>{() => <Requests />}</RequireSession>
    </Stack>
  );
}
