import { spawn } from "node:child_process";
import { writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

const fixture = fileURLToPath(import.meta.url);
const mode = process.argv[2];
const marker = process.argv[3];
const heldResources = [];

async function holdLoopbackResource() {
  const server = createServer();
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return server;
}

if (mode === "descendant") {
  heldResources.push(await holdLoopbackResource());
  await writeFile(marker, String(process.pid));
  process.stdout.write(`DESCENDANT_READY=${process.pid}\n`);
  process.stderr.write(`DESCENDANT_STDERR_READY=${process.pid}\n`);
} else if (mode === "parent") {
  heldResources.push(await holdLoopbackResource());
  const descendant = spawn(process.execPath, [fixture, "descendant", marker], {
    cwd: path.dirname(marker),
    stdio: ["ignore", "inherit", "inherit"],
    windowsHide: true
  });
  process.stdout.write(`DESCENDANT_PID=${descendant.pid}\n`);
} else {
  throw new Error(`unsupported Windows process-tree fixture mode: ${mode}`);
}
