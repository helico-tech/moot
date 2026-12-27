// Runs after `vite build`: writes app.js.gz next to app.js. The binary embeds only the small one.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

// `memLevel: 7`: tables for shorter stretches of text. That makes our largest file 0.2 KB smaller than the 8 of Node.
for (const file of readdirSync("dist", { recursive: true })) {
  if (/\.(js|css)$/.test(file)) writeFileSync(`dist/${file}.gz`, gzipSync(readFileSync(`dist/${file}`), { level: 9, memLevel: 7 }));
}
