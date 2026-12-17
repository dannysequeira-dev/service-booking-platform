import { ApiError, createApiClient } from "@booking/api-client";
import { t } from "@/i18n/es-CR";

/** Browser client, same origin through Nginx. */
export const api = createApiClient();

export function errorCode(error: unknown): string {
  return error instanceof ApiError ? error.code : "INTERNAL_ERROR";
}

/** Localizes by stable code; server messages are never displayed. */
export function errorMessage(error: unknown): string {
  const code = errorCode(error);
  return code in t.errors ? t.errors[code as keyof typeof t.errors] : t.errors.INTERNAL_ERROR;
}
