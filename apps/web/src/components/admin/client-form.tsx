"use client";
import { Button, Input, Label } from "@neshel-ui/components";
import { Stack } from "@neshel-ui/layout";
import { type FormEvent } from "react";
import { a } from "@/i18n/admin-es-CR";
import { t } from "@/i18n/es-CR";
import { type ClientDetail, type ClientInput, clientInput } from "@/lib/clients";
import type { ActionState } from "@/lib/use-action";
import { ActionResult, SelectField } from "./common";

export function ClientForm({ client, state, onSubmit }: { client?: ClientDetail; state: ActionState; onSubmit: (input: ClientInput) => void }) {
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit(clientInput(Object.fromEntries(new FormData(event.currentTarget)) as Record<string, string>));
  }
  const field = (name: string, label: string, value?: string | null, extra: React.InputHTMLAttributes<HTMLInputElement> = {}) => (
    <div className="app-field">
      <Label htmlFor={`client-${name}`}>{label}</Label>
      <Input id={`client-${name}`} name={name} defaultValue={value ?? ""} autoComplete="off" {...extra} />
    </div>
  );
  return (
    <form onSubmit={submit}>
      <Stack space="3">
        <div className="app-filters">
          {field("givenNames", t.fields.givenNames, client?.givenNames, { required: true, maxLength: 120 })}
          {field("familyNames", t.fields.familyNames, client?.familyNames, { maxLength: 120 })}
          {field("email", a.clients.email, client?.email, { type: "email", disabled: client?.linked })}
          {field("whatsappPhone", a.clients.phone, client?.whatsappPhone, { type: "tel", placeholder: "+50688887777" })}
        </div>
        {client?.linked && <p className="app-caption">{a.clients.linked}</p>}
        <fieldset className="app-fieldset">
          <legend><strong>{a.clients.address}</strong></legend>
          <p className="app-caption">{a.clients.addressPrivate}</p>
          <div className="app-filters">
            <SelectField id="client-countryCode" name="countryCode" label={t.fields.countryCode} defaultValue={client?.address?.countryCode ?? "CR"}
              options={Object.entries(t.countries).map(([value, label]) => ({ value, label }))} />
            {field("line", t.fields.line, client?.address?.line, { maxLength: 300 })}
            {field("province", t.fields.province, client?.address?.province)}
            {field("locality", t.fields.locality, client?.address?.locality)}
            {field("district", t.fields.district, client?.address?.district)}
          </div>
        </fieldset>
        <ActionResult state={state} />
        <div><Button type="submit" loading={state.pending}>{t.common.save}</Button></div>
      </Stack>
    </form>
  );
}
