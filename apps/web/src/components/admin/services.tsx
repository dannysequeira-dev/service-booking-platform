"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { fromMinor, toMinor } from "@/lib/admin";
import { api } from "@/lib/api";
import { formatMoney } from "@/lib/format";
import type { AdminService, ServiceRequest } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { ActionResult, ConfirmButton, PagedList, TextArea } from "./common";
import { AdminPage, useAdmin } from "./shell";

function ServiceForm({ service, onSaved, onClose }: { service?: AdminService; onSaved: () => void; onClose: () => void }) {
  const { base, business } = useAdmin();
  const action = useAction();

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const text = (name: string) => String(form.get(name) ?? "").trim();
    const body: ServiceRequest = {
      name: text("name"),
      description: text("description"),
      defaultDurationMinutes: text("duration") ? Number(text("duration")) : null,
      priceMinor: toMinor(text("price"), business.currency),
    };
    const ok = await action.run(
      () => (service ? api.patch(`${base}/services/${service.id}`, { body }) : api.post(`${base}/services`, { body })),
      a.saved,
    );
    if (ok) onSaved();
  }

  return (
    <Card>
      <form onSubmit={submit} aria-label={service ? a.services.editTitle : a.services.create}>
        <Stack space="3">
          <Heading as="h2" size="xl">{service ? a.services.editTitle : a.services.create}</Heading>
          <div className="app-field">
            <Label htmlFor="name">{a.name}</Label>
            <Input id="name" name="name" required maxLength={120} defaultValue={service?.name} autoFocus />
          </div>
          <TextArea id="description" name="description" label={a.description} maxLength={2000} defaultValue={service?.description} />
          <div className="app-filters">
            <div className="app-field">
              <Label htmlFor="duration">{a.services.duration}</Label>
              <Input id="duration" name="duration" type="number" min={1} max={1440} defaultValue={service?.defaultDurationMinutes ?? ""} />
            </div>
            <div className="app-field">
              <Label htmlFor="price">{a.services.price(business.currency)}</Label>
              <Input id="price" name="price" inputMode="decimal" pattern="\d+([.,]\d{1,2})?" defaultValue={fromMinor(service?.priceMinor, business.currency)} />
            </div>
          </div>
          <ActionResult state={action} />
          <div className="app-row">
            <Button type="submit" loading={action.pending}>{t.common.save}</Button>
            <Button type="button" variant="outline" onClick={onClose}>{a.close}</Button>
          </div>
        </Stack>
      </form>
    </Card>
  );
}

function Services() {
  const { base, can } = useAdmin();
  const [editing, setEditing] = useState<AdminService | "new" | null>(null);
  const [revision, setRevision] = useState(0);
  const action = useAction();
  const write = can("catalog.write");
  const refresh = () => setRevision((n) => n + 1);

  const setActive = async (service: AdminService, active: boolean) => {
    const ok = await action.run(
      () => (active ? api.patch(`${base}/services/${service.id}`, { body: { active: true } }) : api.post(`${base}/services/${service.id}/deactivate`)),
      a.saved,
    );
    if (ok) refresh();
  };

  return (
    <>
      {write && !editing && <div><Button onClick={() => setEditing("new")}>{a.services.create}</Button></div>}
      {editing && (
        <ServiceForm key={editing === "new" ? "new" : editing.id} service={editing === "new" ? undefined : editing}
          onSaved={() => { refresh(); if (editing === "new") setEditing(null); }} onClose={() => setEditing(null)} />
      )}
      <ActionResult state={action} />
      <PagedList<AdminService> key={revision} id={`services:${revision}`} path={`${base}/services`} empty={a.services.empty}>
        {(items) => (
          <ul className="app-list">
            {items.map((s) => (
              <Card as="li" key={s.id} padding="sm">
                <div className="app-row app-row-between">
                  <strong>{s.name}</strong>
                  <Badge variant="outline">{s.active ? a.active : a.inactive}</Badge>
                </div>
                {s.description && <p className="app-secondary">{s.description}</p>}
                <p className="app-caption">
                  {[
                    s.defaultDurationMinutes ? t.common.minutes(s.defaultDurationMinutes) : a.services.noDuration,
                    typeof s.priceMinor === "number" && s.currency ? formatMoney(s.priceMinor, s.currency) : "",
                  ].filter(Boolean).join(" · ")}
                </p>
                {write && (
                  <div className="app-row">
                    <Button variant="outline" aria-label={`${a.edit} ${s.name}`} onClick={() => setEditing(s)}>{a.edit}</Button>
                    {s.active ? (
                      <ConfirmButton label={a.deactivate} title={a.services.deactivateTitle} description={a.services.deactivateLead}
                        disabled={action.pending} onConfirm={() => setActive(s, false)} />
                    ) : (
                      <Button variant="outline" disabled={action.pending} onClick={() => setActive(s, true)}>{a.activate}</Button>
                    )}
                  </div>
                )}
              </Card>
            ))}
          </ul>
        )}
      </PagedList>
    </>
  );
}

export function ServicesPage() {
  return (
    <AdminPage title={a.services.title} any={["catalog.read"]}>
      <Services />
    </AdminPage>
  );
}
