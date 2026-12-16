// Generates src/schema.ts from contracts/openapi.json.
import { readFileSync, writeFileSync } from "node:fs";
import openapiTS, { astToString } from "openapi-typescript";

const spec = JSON.parse(readFileSync(new URL("../../../contracts/openapi.json", import.meta.url), "utf8"));

// OpenAPI requires unique operationIds; a repeated one would emit invalid TypeScript, so qualify it.
const seen = new Set();
for (const [path, item] of Object.entries(spec.paths)) {
  for (const [method, operation] of Object.entries(item)) {
    if (!operation?.operationId) continue;
    if (seen.has(operation.operationId)) operation.operationId = `${operation.operationId}_${method}_${path.replace(/\W+/g, "_")}`;
    seen.add(operation.operationId);
  }
}

const header = "/** Generated from contracts/openapi.json by scripts/generate.mjs. Do not edit. */\n\n";
writeFileSync(new URL("../src/schema.ts", import.meta.url), header + astToString(await openapiTS(spec)));
