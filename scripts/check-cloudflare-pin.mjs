// Exercise the real archive and synthetic failures. The callback replaces the Wrangler invocation.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync, gunzipSync } from 'node:zlib';
import { metadata, modules, npmCi, npmFiles, wrangler } from '../deploy/cloudflare/package.mjs';
import { withRelease } from '../deploy/cloudflare/release.mjs';

// Change a header without invalidating its checksum. Never give these archives to a system extractor.
function entry(header, path, type = '0', body = 'x') {
  const data = Buffer.from(body);
  const bytes = Buffer.alloc(512 + 512 * Math.ceil(data.length / 512));
  header.copy(bytes, 0, 0, 512);
  bytes.fill(0, 0, 100).write(path);
  bytes.write(data.length.toString(8).padStart(11, '0') + '\0', 124);
  bytes.fill(32, 148, 156).write(type, 156);
  const sum = bytes.subarray(0, 512).reduce((a, b) => a + b, 0);
  bytes.write(sum.toString(8).padStart(6, '0') + '\0 ', 148);
  data.copy(bytes, 512);
  return bytes;
}

export function checkPin(temp, files, archive) {
  const root = resolve(temp, 'installation');
  const name = archive.slice(0, -7);
  const { version, scripts } = JSON.parse(files.get('package.json'));
  assert.deepEqual(scripts, { deploy: 'node tools/deploy.mjs' });
  const upload = join(root, archive);
  const pin = join(root, 'release.txt');
  const config = JSON.parse(files.get('wrangler.json'));
  let named = {};
  const settings = () => writeFileSync(join(root, 'wrangler.json'), JSON.stringify(config));
  const bundled = value => {
    writeFileSync(join(root, 'package.json'), JSON.stringify({ ...metadata(value), ...named }));
    writeFileSync(pin, `bundled ${value}\n`);
  };
  const reject = reason => {
    let called = false;
    assert.throws(() => withRelease(root, () => { called = true; }), reason);
    assert.ok(!called, 'Deployment attempted after failure');
  };
  mkdirSync(join(root, 'assets'), { recursive: true });
  writeFileSync(join(root, 'assets/stale.js'), 'old');
  bundled(version);
  settings();
  const lock = join(root, 'package-lock.json');
  reject({ code: 'ENOENT' });
  writeFileSync(lock, files.get('package-lock.json'));
  assert.equal(withRelease(root, cwd => cwd), root);
  // What the Deploy to Cloudflare button wrote into a new copy on 2 January 2027. The lock keeps its name.
  const [uploads] = config.r2_buckets;
  named = { name: 'team-chat' };
  bundled(version);
  config.name = 'team-chat';
  Object.assign(uploads, { bucket_name: 'team-uploads', preview_bucket_name: 'team-uploads' });
  settings();
  assert.equal(withRelease(root, cwd => cwd), root);
  uploads.preview_bucket_name = 'other-uploads';
  settings();
  reject(/bindings/);
  for (const name of ['Team Chat', '@team/chat', '']) {
    named = { name };
    bundled(version);
    reject(/package/);
  }
  named = { name: 'team-chat', scripts: { deploy: 'unexpected' } };
  bundled(version);
  reject(/package/);
  named = { name: 'team-chat' };
  config.name = 'moot';
  delete uploads.bucket_name;
  delete uploads.preview_bucket_name;
  settings();
  // An older installation can upgrade without a lock in its own root.
  rmSync(lock);
  bundled('0.0.0');
  rmSync(pin);
  reject({ code: 'ENOENT' });
  symlinkSync('package.json', pin);
  reject(/regular file/);
  rmSync(pin);
  const bytes = readFileSync(join(temp, archive));
  const checksum = data => `${createHash('sha256').update(data).digest('hex')}  ${archive}\n`;
  const line = checksum(bytes);
  for (const invalid of ['', 'latest', 'bundled 1.0.0', line + line, line.replace('  ', ' '),
    line.replace('moot-', '../moot-'), line.replace(version, '1.0.0-rc'), line.replace(version, '1.00.0')]) {
    writeFileSync(pin, invalid);
    reject(/SHA256SUMS/);
  }
  writeFileSync(pin, line);
  reject(/existing FILES/);
  config.name = 'team-chat';
  Object.assign(uploads, { bucket_name: 'team-uploads', preview_bucket_name: 'team-uploads' });
  settings();
  reject({ code: 'ENOENT' });
  symlinkSync(join('..', archive), upload);
  reject(/regular file/);
  rmSync(upload);
  writeFileSync(upload, 'not gzip');
  reject(/checksum mismatch/);
  truncateSync(upload, 25 * 1024 * 1024);
  reject(/size limit/);
  const chunk = gzipSync(Buffer.alloc(1024 * 1024));
  const large = Buffer.concat(Array(49).fill(chunk));
  writeFileSync(upload, large);
  writeFileSync(pin, checksum(large));
  reject({ code: 'ERR_BUFFER_TOO_LARGE' });
  writeFileSync(upload, bytes);
  for (const base of [version, '999.0.0']) {
    bundled(base);
    reject(/uploaded archive/);
    writeFileSync(pin, line);
    reject(/newer/);
  }
  bundled('0.0.0');
  writeFileSync(pin, line);
  config.build = { command: 'unexpected' };
  settings();
  reject(/settings/);
  delete config.build;
  settings();
  let staged;
  withRelease(root, cwd => {
    staged = cwd;
    assert.notEqual(cwd, root);
    assert.equal(statSync(cwd).mode & 0o077, 0);
    assert.deepEqual(JSON.parse(readFileSync(join(cwd, 'wrangler.json'))), config);
    const expected = [...modules, ...npmFiles, ...[...files.keys()].filter(path => path.startsWith('assets/'))];
    for (const path of expected) assert.ok(readFileSync(join(cwd, path)).equals(files.get(path)), 'Wrong staged bytes');
    const actual = readdirSync(cwd, { recursive: true }).filter(path => statSync(join(cwd, path)).isFile());
    assert.deepEqual(actual.sort(), [...expected, 'wrangler.json'].sort());
    execFileSync('npm', npmCi, { cwd, stdio: 'inherit' });
    assert.equal(JSON.parse(readFileSync(join(cwd, 'node_modules/wrangler/package.json'))).version, wrangler);
  });
  assert.ok(!existsSync(staged));
  assert.throws(() => withRelease(root, cwd => { staged = cwd; throw Error('deployment failed'); }), /deployment failed/);
  assert.ok(!existsSync(staged) && existsSync(join(root, 'assets/stale.js')));

  // Run only the trusted template's entry point, with a local recorder instead of Wrangler.
  mkdirSync(join(root, 'tools'));
  for (const [path, data] of files) if (path.startsWith('tools/')) writeFileSync(join(root, path), data);
  const bin = join(root, 'bin');
  mkdirSync(bin);
  writeFileSync(join(bin, 'npm'), `#!${process.execPath}
    import fs from 'node:fs';
    const cli = 'node_modules/wrangler';
    fs.mkdirSync(cli + '/bin', { recursive: true });
    const lock = JSON.parse(fs.readFileSync('package-lock.json'));
    const version = process.env.TEST_WRANGLER ?? lock.packages['node_modules/wrangler'].version;
    fs.writeFileSync(cli + '/package.json', JSON.stringify({ name: 'wrangler', version }));
    fs.writeFileSync('install.json', JSON.stringify(process.argv.slice(2)));
    fs.writeFileSync(cli + '/bin/wrangler.js', \`
      const fs = require('node:fs');
      const json = name => JSON.parse(fs.readFileSync(name));
      console.log(JSON.stringify([process.argv.slice(2), json('install.json'), json('wrangler.json'),
        json('package-lock.json').version, fs.existsSync('assets/stale.js'), fs.existsSync('assets/index.html'),
        json('node_modules/wrangler/package.json').version]));
    \`);
  `, { mode: 0o755 });
  const command = JSON.parse(execFileSync(process.execPath, ['tools/deploy.mjs'], { cwd: root, env: { PATH: bin } }));
  assert.deepEqual(command, [['deploy', '--config', 'wrangler.json'],
    npmCi, config, version, false, true, wrangler]);

  const header = gunzipSync(bytes).subarray(0, 512);
  const file = (path, body) => entry(header, `${name}/${path}`, '0', body);
  const alternate = '99.0.0'; // Synthetic pins: only the local recorder sees this archive.
  const manifest = { ...metadata(version), devDependencies: { wrangler: alternate }, overrides: { ws: '98.0.0' } };
  const alternateLock = JSON.parse(files.get('package-lock.json'));
  alternateLock.packages[''].devDependencies.wrangler = alternate;
  alternateLock.packages['node_modules/wrangler'].version = alternate;
  alternateLock.packages['node_modules/ws'].version = manifest.overrides.ws;
  function offer(pkg, lock, complete = false) {
    const entries = complete ? new Map(files) : new Map();
    entries.set('package.json', JSON.stringify(pkg));
    entries.set('package-lock.json', JSON.stringify(lock));
    const data = gzipSync(Buffer.concat([...entries].map(([path, body]) => file(path, body)).concat(Buffer.alloc(1024))));
    writeFileSync(upload, data);
    writeFileSync(pin, checksum(data));
  }
  const recorded = () => JSON.parse(execFileSync(process.execPath, ['tools/deploy.mjs'], { cwd: root, env: { PATH: bin } }));
  const upgraded = [...command.slice(0, -1), alternate];
  offer(manifest, alternateLock, true);
  assert.deepEqual(recorded(), upgraded);
  assert.throws(() => execFileSync(process.execPath, ['tools/deploy.mjs'], {
    cwd: root, env: { PATH: bin, TEST_WRANGLER: wrangler }, stdio: 'pipe',
  }), error => error.stderr.toString().includes('Expected the pinned Wrangler'));
  // A 0.11.0 copy can keep its original manifest when selecting an archive, but not when deploying the bundle.
  const old = { ...metadata('0.0.0'), ...named, devDependencies: { wrangler: '4.168.0' } };
  delete old.overrides;
  writeFileSync(join(root, 'package.json'), JSON.stringify(old));
  writeFileSync(pin, 'bundled 0.0.0\n');
  reject(/Unsupported Worker package/);
  const { overrides, ...withoutOverrides } = manifest;
  offer(withoutOverrides, alternateLock, true);
  assert.deepEqual(recorded(), upgraded);
  for (const spec of ['^4.177.0', 'git+https://example.com/tools.git', 'file:../tools']) {
    offer({ ...manifest, devDependencies: { wrangler: spec } }, alternateLock);
    reject(/package/);
    offer({ ...manifest, overrides: { ws: spec } }, alternateLock);
    reject(/package/);
  }
  for (const pkg of [
    { ...manifest, devDependencies: { wrangler: alternate, miniflare: '5.0.0' } },
    { ...manifest, scripts: { ...manifest.scripts, postinstall: 'unexpected' } },
  ]) {
    offer(pkg, alternateLock);
    reject(/package/);
  }
  for (const path of ['node_modules/wrangler', 'node_modules/ws']) {
    const wrong = structuredClone(alternateLock);
    wrong.packages[path].version = '97.0.0';
    offer(manifest, wrong);
    reject(/does not match package.json/);
  }

  const refuse = (entries, reason) => {
    const data = gzipSync(Buffer.concat([...entries, Buffer.alloc(1024)]));
    writeFileSync(upload, data);
    writeFileSync(pin, checksum(data));
    reject(reason);
  };
  for (const path of ['other/app', '/absolute', `${name}/../escape`, `${name}/a\\b`]) {
    refuse([entry(header, path)], /Unsafe tar path/);
  }
  for (const type of ['1', '2', 'x']) refuse([entry(header, `${name}/worker.mjs`, type)], /entry type/);
  refuse([file('worker.mjs'), file('worker.mjs')], /Duplicate/);
  const pkg = file('package.json', files.get('package.json'));
  refuse([file('package.json', JSON.stringify(metadata('0.0.0')))], /matching release/);
  refuse([file('package.json', JSON.stringify({ ...metadata(version), scripts: { postinstall: 'unexpected' } }))], /package/);
  refuse([pkg], /Missing Worker package lock/);
  const locked = file('package-lock.json', files.get('package-lock.json'));
  refuse([pkg, locked], /bundled release pin/);
  const marker = file('release.txt', files.get('release.txt'));
  const incompatible = JSON.parse(files.get('wrangler.json'));
  incompatible.migrations.push({ tag: 'v2' });
  refuse([pkg, locked, marker, file('wrangler.json', JSON.stringify(incompatible))], /bindings/);
  refuse([pkg, locked, marker, file('wrangler.json', files.get('wrangler.json'))], /Missing Worker Wasm/);
  console.log('Checked the bundled Worker, pinned replacement, staging cleanup and unsafe or incompatible uploads.');
}
