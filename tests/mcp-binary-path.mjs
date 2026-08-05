import { accessSync, constants, statSync } from "node:fs";
import path from "node:path";

const VARIABLE = "SURGEIST_AGENT_MCP_BINARY";

export function requireMcpBinary(environment = process.env) {
  const candidate = environment[VARIABLE];
  if (typeof candidate !== "string" || candidate.length === 0) {
    throw new Error(`${VARIABLE} is required`);
  }
  if (!path.isAbsolute(candidate)) {
    throw new Error(`${VARIABLE} must be an absolute path`);
  }
  try {
    if (!statSync(candidate).isFile()) {
      throw new Error("not a file");
    }
    accessSync(candidate, constants.X_OK);
  } catch {
    throw new Error(`${VARIABLE} must name an executable file`);
  }
  return candidate;
}

export const mcpBinary = requireMcpBinary();
