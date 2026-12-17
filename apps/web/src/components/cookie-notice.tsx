"use client";
import { Button } from "@neshel-ui/components";
import Link from "next/link";
import { useState, useSyncExternalStore } from "react";
import { t } from "@/i18n/es-CR";

const KEY = "cookie-notice-seen";
const subscribe = () => () => {};
const seen = () => {
  try {
    return window.localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
};

/** Informative only: there is nothing optional to accept or reject. */
export function CookieNotice() {
  const stored = useSyncExternalStore(subscribe, seen, () => true);
  const [dismissed, setDismissed] = useState(false);
  if (stored || dismissed) return null;
  function dismiss() {
    setDismissed(true);
    try {
      window.localStorage.setItem(KEY, "1");
    } catch {
      // Private browsing: the notice just shows again.
    }
  }
  return (
    <div role="region" aria-label={t.legal.cookieLabel} className="app-row app-cookie-notice">
      <p>{t.legal.cookieNotice} <Link href="/cookies">{t.legal.cookieMore}</Link></p>
      <Button variant="outline" onClick={dismiss}>{t.legal.cookieDismiss}</Button>
    </div>
  );
}
