import { Stack } from "@neshel-ui/layout";
import { t } from "@/i18n/es-CR";
import { getLegalDocument } from "@/lib/server";
import { Alert, PageTitle } from "./ui";

export async function LegalPage({ kind }: { kind: "terms" | "privacy" | "cookies" }) {
  const { document, failed } = await getLegalDocument(kind).then(
    (found) => ({ document: found, failed: false }),
    () => ({ document: null, failed: true }),
  );
  return (
    <Stack space="6" className="app-medium">
      <PageTitle>{t.legal.titles[kind]}</PageTitle>
      {kind === "cookies" && <Alert>{t.legal.necessaryCookies}</Alert>}
      {failed && <Alert tone="danger">{t.home.unavailable}</Alert>}
      {!failed && !document && <Alert tone="warning">{t.legal.notPublished}</Alert>}
      {document && (
        <article className="app-list">
          <p className="app-caption">{t.legal.version(String(document.version))}</p>
          {/* Plain text only: published content is never interpreted as HTML. */}
          <div style={{ whiteSpace: "pre-wrap" }}>{document.content}</div>
        </article>
      )}
    </Stack>
  );
}
