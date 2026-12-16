"use client";
import { Badge, Button, Card, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { Heading } from "@neshel-ui/typography";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { type FormEvent, useState } from "react";
import { a } from "@/i18n/admin-es-CR";
import { api } from "@/lib/api";
import type { Client, ClientDetail, ClientInput } from "@/lib/clients";
import { useAction } from "@/lib/use-action";
import { ClientForm } from "./client-form";
import { PagedList, SelectField } from "./common";
import { AdminPage, useAdmin } from "./shell";

function Clients() {
  const { base, can } = useAdmin();
  const router = useRouter();
  const action = useAction();
  const [creating, setCreating] = useState(false);
  const [filter, setFilter] = useState({ q: "", status: "active" });

  function search(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setFilter({ q: String(form.get("q") ?? "").trim(), status: String(form.get("status") ?? "active") });
  }

  async function create(input: ClientInput) {
    // Offline records may be incomplete: empty fields are simply omitted.
    const body = Object.fromEntries(Object.entries(input).filter(([, v]) => v !== ""));
    let id = "";
    if (await action.run(async () => { id = (await api.post<ClientDetail>(`${base}/clients`, { body })).id; })) {
      router.push(`/admin/clientes/${id}`);
    }
  }

  return (
    <>
      <form onSubmit={search} role="search" className="app-row" style={{ alignItems: "end" }}>
        <div className="app-field" style={{ flex: 1, minInlineSize: "14rem" }}>
          <Label htmlFor="q">{a.clients.searchLabel}</Label>
          <Input id="q" name="q" maxLength={100} autoComplete="off" />
        </div>
        <SelectField id="status" name="status" label={a.status} defaultValue={filter.status}
          options={Object.entries(a.clients.statusFilter).map(([value, label]) => ({ value, label }))} />
        <Button type="submit" variant="outline">{a.search}</Button>
      </form>
      {can("clients.write.all") && !creating && <div><Button onClick={() => setCreating(true)}>{a.clients.create}</Button></div>}
      {creating && (
        <Card>
          <Stack space="3">
            <Heading as="h2" size="xl">{a.clients.create}</Heading>
            <p className="app-secondary">{a.clients.createLead}</p>
            <ClientForm state={action} onSubmit={create} />
            <div><Button variant="outline" onClick={() => setCreating(false)}>{a.close}</Button></div>
          </Stack>
        </Card>
      )}
      <PagedList<Client> id="clients" path={`${base}/clients`} query={filter} empty={a.clients.empty}>
        {(items) => (
          <ul className="app-list">
            {items.map((c) => (
              <Card as="li" key={c.id} padding="sm">
                <div className="app-row app-row-between">
                  <Link href={`/admin/clientes/${c.id}`}><strong>{c.displayName}</strong></Link>
                  <Badge variant="outline">{a.clients.statuses[c.status] ?? c.status}</Badge>
                </div>
                <p className="app-secondary">{[c.email, c.whatsappPhone].filter(Boolean).join(" · ")}</p>
              </Card>
            ))}
          </ul>
        )}
      </PagedList>
    </>
  );
}

export function ClientsPage() {
  return (
    <AdminPage title={a.clients.title} any={["clients.read.all", "clients.read.assigned"]}>
      <Clients />
    </AdminPage>
  );
}
