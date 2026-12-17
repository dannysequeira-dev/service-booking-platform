"use client";
import { useEffect, useRef } from "react";

/** Takes the one-time token from the `#token=` fragment of an email link and clears it. */
export function useLinkToken() {
  const token = useRef("");
  useEffect(() => {
    const found = new URLSearchParams(window.location.hash.slice(1)).get("token");
    if (!found) return;
    token.current = found;
    window.history.replaceState(null, "", window.location.pathname);
  }, []);
  return token;
}
