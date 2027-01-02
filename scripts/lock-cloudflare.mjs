// Refresh the deployment lock without installing any packages or running their scripts.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { metadata, checkLock } from '../deploy/cloudflare/package.mjs';

const template = new URL('../deploy/cloudflare/package-lock.json', import.meta.url);
const cwd = mkdtempSync(join(tmpdir(), 'moot-cloudflare-lock-'));
try {
  const version = '0.0.0'; // The package build sets the real release version.
  const lock = join(cwd, 'package-lock.json');
  writeFileSync(join(cwd, 'package.json'), JSON.stringify(metadata(version)));
  if (existsSync(template)) writeFileSync(lock, readFileSync(template));
  execFileSync('npm', ['install', '--package-lock-only', '--lockfile-version=3', '--ignore-scripts',
    '--no-audit', '--no-fund', '--registry=https://registry.npmjs.org/'], { cwd, stdio: 'inherit' });
  const bytes = readFileSync(lock);
  checkLock(bytes, metadata(version));
  writeFileSync(template, bytes);
} finally {
  rmSync(cwd, { recursive: true, force: true });
}
