// Ship the exact MPL sources as well as notices for the Worker and web app. See ADR 0018.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

function notices(directory) {
  return readdirSync(directory).sort()
    .filter(name => /^(licen[cs]es?|notices?|copying|unlicense)\b/i.test(name))
    .map(name => readFileSync(join(directory, name), 'utf8'));
}

export function addNotices(files, crates, ui) {
  const notes = ['moot — third-party notices. See also LICENSE-MIT, LICENSE-APACHE and third_party/worker/MPL-2.0.txt.'];
  for (const name of ['LICENSE-MIT', 'LICENSE-APACHE']) files.set(name, readFileSync(name));
  for (const name of ['Cargo.toml', 'README.md', 'MPL-2.0.txt']) {
    const path = `third_party/worker/${name}`;
    files.set(path, readFileSync(path));
  }
  // Keep the README's clock decision local without linking to the source-only experiment.
  const clock = 'docs/adr/0018-worker-passkey-clock.md';
  files.set(clock, Buffer.from(readFileSync(clock, 'utf8').replace('[The proof](0016-worker-proof.md)',
    'The proof (ADR 0016 in the moot source repository)')));
  const lock = readFileSync('Cargo.lock', 'utf8').split('[[package]]');
  for (const { name, version, manifest_path, license, source, authors, repository } of crates) {
    const directory = dirname(manifest_path);
    if (!source && name.startsWith('moot-')) continue;
    const texts = notices(directory);
    notes.push(`${name} ${version} — ${license}\n${authors.join(', ')}\n${repository ?? ''}`, ...texts);
    if (license === 'MPL-2.0') {
      if (!source) {
        // check-worker-source checks every file in these two directories before packaging.
        for (const entry of readdirSync(directory, { recursive: true, withFileTypes: true })) {
          if (entry.isDirectory()) continue;
          assert.ok(entry.isFile());
          const path = join(entry.parentPath, entry.name);
          files.set(`third_party/worker/${name}/${path.slice(directory.length + 1)}`, readFileSync(path));
        }
      } else {
        // Cargo's cache contains the original gzip tar beside the extracted registry tree.
        const archive = readFileSync(directory.replace('/registry/src/', '/registry/cache/') + '.crate');
        const digest = createHash('sha256').update(archive).digest('hex');
        assert.ok(lock.some(p => p.startsWith(`\nname = "${name}"\nversion = "${version}"\nsource = "${source}"\nchecksum = "${digest}"`)),
          `Missing locked source for ${name}`);
        files.set(`third_party/registry/${name}-${version}.crate`, archive);
      }
    } else if (!texts.length) {
      // Some archives only declare the licence and authors in Cargo.toml.
      assert.ok(license.includes('Apache-2.0') || license === 'MIT', `Missing notice for ${name}`);
      notes.push(license.includes('Apache-2.0') ? 'See LICENSE-APACHE.' :
        files.get('LICENSE-MIT').toString().replace('2026 The moot contributors', authors.join(', ')));
    }
  }

  const { packages } = JSON.parse(readFileSync(join(ui, 'package-lock.json')));
  for (const [path, dependency] of Object.entries(packages)) {
    // Build tools whose CSS or runtime also reaches the browser.
    if (!path || (dependency.dev && !/^node_modules\/(tailwindcss|rolldown|vite)$/.test(path))) continue;
    const directory = join(ui, path);
    const { name, version, license } = JSON.parse(readFileSync(join(directory, 'package.json')));
    const texts = notices(directory);
    assert.ok(version === dependency.version && texts.length, `Check web dependency notices: ${name}`);
    notes.push(`${name} ${version} — ${license}`, ...texts);
  }
  files.set('NOTICE.txt', Buffer.from(notes.join('\n\n') + '\n'));
}
