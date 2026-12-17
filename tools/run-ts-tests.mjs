import { build } from "esbuild";
import { rmSync, mkdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";

const outDir = resolve(".test-dist");
rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

const entries = [
  "src/utils/managerInsights.test.ts",
  "src/utils/footballLogic.test.ts",
  "src/data/selectors.test.ts",
];

await build({
  entryPoints: entries,
  outdir: outDir,
  bundle: true,
  platform: "node",
  format: "esm",
  target: "node20",
  logLevel: "silent",
});

const built = [
  resolve(outDir, "utils/managerInsights.test.js"),
  resolve(outDir, "utils/footballLogic.test.js"),
  resolve(outDir, "data/selectors.test.js"),
];

const res = spawnSync(process.execPath, ["--test", ...built], {
  stdio: "inherit",
});
rmSync(outDir, { recursive: true, force: true });
process.exit(res.status ?? 1);
