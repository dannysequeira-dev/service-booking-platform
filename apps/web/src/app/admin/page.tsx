"use client";
import { useRouter } from "next/navigation";
import { useEffect } from "react";
import { useAdmin } from "@/components/admin/shell";
import { Loading } from "@/components/ui";
import { ADMIN_NAV } from "@/lib/admin";

/** Sends each role to the first section it can open. */
export default function Page() {
  const { can } = useAdmin();
  const router = useRouter();
  const target = ADMIN_NAV.find((item) => can(...item.any))?.href;
  useEffect(() => {
    if (target) router.replace(target);
  }, [router, target]);
  return <Loading />;
}
