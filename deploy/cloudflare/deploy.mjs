import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { npmCi } from './package.mjs';
import { withRelease } from './release.mjs';

const root = join(import.meta.dirname, '..');
withRelease(root, (cwd, wrangler) => {
  // Workers Builds installs the bundled lock. A pinned release has its own lock.
  if (cwd !== root) execFileSync('npm', npmCi, { cwd, stdio: 'inherit' });
  const cli = join(cwd, 'node_modules/wrangler');
  const installed = JSON.parse(readFileSync(join(cli, 'package.json')));
  assert.ok(installed.name === 'wrangler' && installed.version === wrangler, 'Expected the pinned Wrangler');
  execFileSync(process.execPath, [join(cli, 'bin/wrangler.js'), 'deploy', '--config', 'wrangler.json'],
    { cwd, stdio: 'inherit' });
});
