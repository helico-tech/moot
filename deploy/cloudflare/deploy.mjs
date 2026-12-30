import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { wrangler } from './package.mjs';
import { withRelease } from './release.mjs';

const root = join(import.meta.dirname, '..');
const cli = join(root, 'node_modules/wrangler');
const installed = JSON.parse(readFileSync(join(cli, 'package.json')));
assert.ok(installed.name === 'wrangler' && installed.version === wrangler, 'Expected the pinned Wrangler');
withRelease(root, cwd => {
  execFileSync(process.execPath, [join(cli, 'bin/wrangler.js'), 'deploy', '--config', 'wrangler.json'],
    { cwd, stdio: 'inherit' });
});
