import { Label } from "@neshel-ui/components";
import { t } from "@/i18n/es-CR";
import type { Profile } from "@/lib/types";
import type { FieldErrors } from "@/lib/validation";
import { Field } from "./form";

export const PROFILE_REQUIRED = ["givenNames", "familyNames", "whatsappPhone", "countryCode", "line"];

export function ProfileFields({ errors, initial }: { errors: FieldErrors; initial?: Partial<Profile> }) {
  const address = initial?.address;
  return (
    <>
      <Field name="givenNames" label={t.fields.givenNames} error={errors.givenNames} defaultValue={initial?.givenNames} autoComplete="given-name" maxLength={100} required />
      <Field name="familyNames" label={t.fields.familyNames} error={errors.familyNames} defaultValue={initial?.familyNames} autoComplete="family-name" maxLength={100} required />
      <Field name="whatsappPhone" label={t.fields.whatsappPhone} hint={t.fields.whatsappPhoneHint} error={errors.whatsappPhone} defaultValue={initial?.whatsappPhone} type="tel" autoComplete="tel" required />
      <div className="app-field">
        <Label htmlFor="countryCode">{t.fields.countryCode}</Label>
        <select id="countryCode" name="countryCode" className="neshel-input" defaultValue={address?.countryCode ?? "CR"} autoComplete="country" required>
          {Object.entries(t.countries).map(([code, name]) => (
            <option key={code} value={code}>{name}</option>
          ))}
        </select>
      </div>
      <Field name="line" label={t.fields.line} hint={t.fields.addressPrivate} error={errors.line} defaultValue={address?.line} autoComplete="street-address" maxLength={300} required />
      <Field name="province" label={`${t.fields.province} (${t.common.optional})`} error={errors.province} defaultValue={address?.province ?? undefined} maxLength={100} />
      <Field name="locality" label={`${t.fields.locality} (${t.common.optional})`} error={errors.locality} defaultValue={address?.locality ?? undefined} maxLength={100} />
      <Field name="district" label={`${t.fields.district} (${t.common.optional})`} error={errors.district} defaultValue={address?.district ?? undefined} maxLength={100} />
    </>
  );
}
