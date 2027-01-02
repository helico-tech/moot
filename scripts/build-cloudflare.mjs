// Local build only. No Wrangler invocation, deployment environment or publisher credentials.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { checkLock, metadata, modules } from '../deploy/cloudflare/package.mjs';
import { checkPin } from './check-cloudflare-pin.mjs';
import { addNotices } from './cloudflare-notices.mjs';
import { negativeChecks, verifyPackage } from './check-cloudflare-package.mjs';
import { smokePackage } from './smoke-cloudflare-package.mjs';

process.chdir(resolve(import.meta.dirname, '..'));
const ui = 'crates/moot-web/ui';
const out = 'target/cloudflare';
const target = 'wasm32-unknown-unknown';
const bindgen = 'target/tools/bin/wasm-bindgen';
const read = (command, args) => execFileSync(command, args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
mkdirSync(out, { recursive: true });

// Only the normal Wasm graph ships. Check the two path dependencies against the reviewed source.
function dependencies() {
  const tree = ['tree', '--locked', '--color', 'never', '-e', 'normal', '--prefix', 'none', '-p'];
  const worker = read('cargo', [...tree, 'moot-cloudflare', '--target', target]);
  writeFileSync(`${out}/worker.txt`, worker);
  writeFileSync(`${out}/native.txt`, read('cargo', [...tree, 'moot']));
  execFileSync(process.execPath, ['scripts/check-worker-source.mjs', out], { stdio: 'inherit' });
  const { packages } = JSON.parse(read('cargo', ['metadata', '--locked', '--format-version', '1', '--filter-platform', target]));
  const names = new Set(worker.trim().split('\n').map(line => line.split(' ').slice(0, 2).join(' ')));
  const crates = packages.filter(p => names.has(`${p.name} v${p.version}`));
  assert.equal(crates.length, names.size, 'Missing or ambiguous Worker dependency');
  const cli = crates.find(p => p.name === 'wasm-bindgen');
  assert.equal(read(bindgen, ['--version']).trim(), `wasm-bindgen ${cli.version}`);
  return crates;
}

function compile(crates) {
  // build.rs embeds the public names of this UI build in Wasm for client.report.
  execFileSync('npm', ['run', 'build'], { cwd: ui, stdio: 'inherit' });
  const registry = dirname(dirname(crates.find(p => p.source).manifest_path));
  const flags = [`--remap-path-prefix=${registry}=/registry`, `--remap-path-prefix=${process.cwd()}=/moot`];
  execFileSync('cargo', ['build', '--locked', '--release', '--target-dir', `${out}/wasm`, '--target', target, '-p', 'moot-cloudflare'], {
    stdio: 'inherit', env: { ...process.env, CARGO_PROFILE_RELEASE_STRIP: 'none', CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') },
  });
  execFileSync(bindgen, ['--target', 'web', '--no-typescript', '--out-dir', `${out}/bindings`,
    `${out}/wasm/${target}/release/moot_cloudflare.wasm`], { stdio: 'inherit' });
}

function tree(directory, prefix = '') {
  const files = new Map();
  for (const entry of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (entry.isDirectory()) continue;
    assert.ok(entry.isFile(), 'Unexpected link or special file in package');
    const path = join(entry.parentPath, entry.name);
    files.set(prefix + relative(directory, path), readFileSync(path));
  }
  return files;
}

function inputs(crates, version) {
  const files = tree(`${ui}/dist`, 'assets/');
  for (const name of modules) {
    const source = name.endsWith('.mjs') ? 'crates/moot-cloudflare' : `${out}/bindings`;
    files.set(name, readFileSync(`${source}/${name}`));
  }
  for (const name of ['README.md', 'wrangler.json']) files.set(name, readFileSync(`deploy/cloudflare/${name}`));
  for (const name of ['deploy.mjs', 'package.mjs', 'release.mjs']) files.set(`tools/${name}`, readFileSync(`deploy/cloudflare/${name}`));
  files.set('package.json', Buffer.from(JSON.stringify(metadata(version), null, 2) + '\n'));
  const lock = checkLock(readFileSync('deploy/cloudflare/package-lock.json'), metadata('0.0.0'));
  lock.version = lock.packages[''].version = version;
  files.set('package-lock.json', Buffer.from(JSON.stringify(lock, null, 2) + '\n'));
  files.set('.npmrc', Buffer.from('ignore-scripts=true\ninclude=dev\n'));
  files.set('release.txt', Buffer.from(`bundled ${version}\n`));
  // Keep the repository copy byte-for-byte, including upstream notices with mixed line endings.
  files.set('.gitattributes', Buffer.from('* -text\n'));
  files.set('.gitignore', Buffer.from('node_modules/\n.wrangler/\n.env*\n.dev.vars*\n!.dev.vars.example\n'));
  // Deployment prompts only. Wrangler secrets.required would also require the retired setup key on upgrade.
  files.set('.dev.vars.example', Buffer.from('MOOT_URL=\nMOOT_SETUP_KEY=\n'));
  addNotices(files, crates, ui);
  return files;
}

async function verifyCopy(directory, files) {
  const copy = tree(directory);
  verifyPackage(copy, files);
  await smokePackage(directory, copy);
}

async function packageWorker(files, name) {
  const temp = mkdtempSync(`${out}/package-`);
  const root = `${temp}/${name}`;
  const archive = `${name}.tar.gz`;
  try {
    for (const [path, bytes] of files) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), bytes);
    }
    await verifyCopy(root, files);
    const owner = process.platform === 'darwin' ? ['--uid', '0', '--gid', '0', '--uname', 'root', '--gname', 'root'] :
      ['--owner=root:0', '--group=root:0'];
    execFileSync('tar', [...owner, '--format=ustar', '-czf', archive, name], { cwd: temp, env: { ...process.env, COPYFILE_DISABLE: '1' } });
    checkPin(temp, files, archive);
    mkdirSync(`${temp}/extract`);
    execFileSync('tar', ['-xzf', archive, '-C', 'extract'], { cwd: temp });
    await verifyCopy(`${temp}/extract/${name}`, files);
    rmSync(`${out}/repository`, { recursive: true, force: true });
    renameSync(root, `${out}/repository`);
    renameSync(`${temp}/${archive}`, `${out}/${archive}`);
    const digest = createHash('sha256').update(readFileSync(`${out}/${archive}`)).digest('hex');
    console.log(`Verified ${files.size} files in ${out}/repository and ${out}/${archive}`);
    console.log(`${digest}  ${archive}`);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

const crates = dependencies();
const version = crates.find(p => p.name === 'moot-cloudflare').version;
compile(crates);
const files = inputs(crates, version);
verifyPackage(files, files);
negativeChecks(files);
console.log('Rejected damaged Worker packages and secret fixtures.');
await packageWorker(files, `moot-${version}-cloudflare`);
