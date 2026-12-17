"use client";
import { ApiError } from "@booking/api-client";
import { Input, Label } from "@neshel-ui/components";
import { type FormEvent, type InputHTMLAttributes, useEffect, useRef, useState } from "react";
import { t } from "@/i18n/es-CR";
import { errorMessage } from "@/lib/api";
import { type FieldErrors, validateForm } from "@/lib/validation";
import { Alert } from "./ui";

export function fieldMessage(code: string): string {
  return t.fieldCodes[code] ?? t.fieldCodes.invalid!;
}

/** Uncontrolled form with client checks, server field errors and a focused error summary. */
export function useForm(required: string[], submit: (values: Record<string, string>) => Promise<void>, newPasswordFields: string[] = []) {
  const [errors, setErrors] = useState<FieldErrors>({});
  const [message, setMessage] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const summary = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (attempt > 0) summary.current?.focus();
  }, [attempt]);

  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending) return;
    const values: Record<string, string> = {};
    for (const [name, value] of new FormData(event.currentTarget)) if (typeof value === "string") values[name] = value;
    const invalid = validateForm(values, required, newPasswordFields);
    setErrors(invalid);
    setMessage(null);
    if (Object.keys(invalid).length) {
      setMessage(t.errors.VALIDATION_ERROR);
      setAttempt((n) => n + 1);
      return;
    }
    setPending(true);
    try {
      await submit(values);
    } catch (error) {
      if (error instanceof ApiError) {
        setErrors(Object.fromEntries(error.fieldErrors.map((f) => [f.field.replace(/^(address|legal)\./, ""), f.code])));
      }
      setMessage(errorMessage(error));
      setAttempt((n) => n + 1);
    } finally {
      setPending(false);
    }
  }

  const summaryNode = message ? (
    <Alert tone="danger" ref={summary}>
      <p><strong>{t.errorSummary}.</strong> {message}</p>
      {Object.keys(errors).length > 0 && (
        <ul>
          {Object.entries(errors).map(([name, code]) => (
            <li key={name}>
              <a href={`#${name}`}>{(t.fields as Record<string, string>)[name] ?? name}: {fieldMessage(code)}</a>
            </li>
          ))}
        </ul>
      )}
    </Alert>
  ) : null;

  return { errors, pending, onSubmit, summary: summaryNode };
}

export function Field({ name, label, error, hint, ...input }: InputHTMLAttributes<HTMLInputElement> & { name: string; label: string; error?: string; hint?: string }) {
  const described = [hint && `${name}-hint`, error && `${name}-error`].filter(Boolean).join(" ") || undefined;
  return (
    <div className="app-field">
      <Label htmlFor={name}>{label}</Label>
      <Input id={name} name={name} invalid={Boolean(error)} aria-describedby={described} {...input} />
      {hint && <p id={`${name}-hint`} className="app-caption">{hint}</p>}
      {error && <p id={`${name}-error`} className="app-field-error">{fieldMessage(error)}</p>}
    </div>
  );
}
