// The tagged build and the publisher run on different machines. Only the last step can write to GitHub.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdtempSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

const github = 'https://github.com/helico-tech/moot-cloudflare.git';
const main = 'refs/heads/main';
const version = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

function git(cwd, args, input, token) {
  assert.ok(cwd, 'Missing distribution repository');
  // No inherited credentials, trace settings, filters or hooks. Never put the token in a URL or argument.
  const env = { PATH: process.env.PATH, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1',
    GIT_CEILING_DIRECTORIES: dirname(cwd), GIT_TERMINAL_PROMPT: '0',
    GIT_ALLOW_PROTOCOL: process.env.GIT_ALLOW_PROTOCOL === 'file' ? 'file' : 'https' };
  if (token) {
    env.DISTRIBUTION_TOKEN = token;
    args = ['-c', 'http.followRedirects=false', '-c',
      'credential.helper=!f() { if test "$1" = get; then printf "username=x-access-token\\npassword=%s\\n" "$DISTRIBUTION_TOKEN"; fi; }; f', ...args];
  }
  const result = spawnSync('git', ['-c', 'user.name=github-actions[bot]', '-c',
    'user.email=41898282+github-actions[bot]@users.noreply.github.com', ...args], { cwd, env, input, encoding: 'utf8' });
  assert.ok(result.status === 0, `Distribution git ${token ? 'push' : args[0]} failed`);
  return result.stdout.trim();
}

// Read raw blobs, including dotfiles. Never check out a remote tree or run a package's Git filters.
function tree(repo, directory, tag) {
  assert.ok(lstatSync(directory).isDirectory(), 'Expected a package directory');
  git(repo, ['init', '--bare', '--template=', '.']);
  const index = [];
  for (const entry of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (entry.isDirectory()) continue;
    assert.ok(entry.isFile(), 'Unexpected link or special file');
    const path = join(entry.parentPath, entry.name);
    const name = relative(directory, path);
    assert.ok(!/(^|\/)\.git(hub)?(\/|$)/i.test(name), 'Unexpected Git files');
    const blob = git(repo, ['hash-object', '-w', '--stdin'], readFileSync(path));
    index.push(`100644 ${blob}\t${name}\0`);
  }
  const metadata = JSON.parse(readFileSync(join(directory, 'package.json')));
  assert.ok(metadata.name === 'moot-cloudflare' && metadata.version === tag.slice(1), 'Wrong Worker version');
  git(repo, ['update-index', '-z', '--index-info'], index.join(''));
  return git(repo, ['write-tree']);
}

export function prepare(directory, tag, expected) {
  assert.match(tag, version);
  const name = `moot-${tag.slice(1)}-cloudflare`;
  const archive = `${name}.tar.gz`;
  const file = join(directory, archive);
  const sha256 = createHash('sha256').update(readFileSync(file)).digest('hex');
  if (!expected) {
    const repo = mkdtempSync(join(directory, 'git-'));
    return { archive, sha256, tree: tree(repo, join(directory, 'repository'), tag) };
  }

  assert.equal(sha256, expected.sha256, 'Worker archive changed');
  const extract = mkdtempSync(join(directory, 'extract-'));
  execFileSync('tar', ['-xzf', file, '-C', extract], { env: { PATH: process.env.PATH } });
  assert.deepEqual(readdirSync(extract), [name], 'Unexpected Worker archive root');
  const repo = mkdtempSync(join(directory, 'git-'));
  assert.equal(tree(repo, join(extract, name), tag), expected.tree, 'Archive differs from generated repository');
  return { repo };
}

export function publish(repo, tag, expectedTree, remote, token) {
  assert.match(tag, version);
  if (token) assert.equal(remote, github);
  const run = (...args) => git(repo, args);
  assert.equal(run('write-tree'), expectedTree, 'Distribution tree changed');
  const refs = () => new Map(run('ls-remote', '--heads', '--tags', remote).split('\n').filter(Boolean)
    .map(line => line.split('\t').reverse()));
  const before = refs();
  const parent = before.get(main);
  const ref = `refs/tags/${tag}`;
  if (before.size) {
    const tags = [...before.keys()].filter(key => key.startsWith('refs/tags/') && !key.endsWith('^{}'))
      .map(key => key.slice('refs/tags/'.length));
    const compare = (a, b) => a.localeCompare(b, 'en', { numeric: true });
    const latest = tags.sort(compare).at(-1);
    assert.ok(parent && latest && tags.every(t => version.test(t)) && before.get(`refs/tags/${latest}^{}`) === parent,
      'Distribution main must be the latest annotated release');
    assert.ok(compare(tag, latest) >= 0, 'Refusing an older distribution');
    run('fetch', '--depth=1', '--no-tags', remote, main);
    assert.equal(run('rev-parse', 'FETCH_HEAD'), parent, 'Distribution main changed');
    if (tag === latest) {
      assert.equal(run('rev-parse', `${parent}^{tree}`), expectedTree, 'Existing distribution differs');
      return;
    }
  }
  const message = `moot ${tag.slice(1)}`;
  const commit = run('commit-tree', expectedTree, ...(parent ? ['-p', parent] : []), '-m', message);
  run('tag', '-a', tag, '-m', message, commit);
  git(repo, ['push', '--atomic', remote, `${commit}:${main}`, `${ref}:${ref}`], undefined, token);
  const after = refs();
  assert.ok(after.get(main) === commit && after.get(ref) === run('rev-parse', ref) && after.get(`${ref}^{}`) === commit,
    'Distribution refs do not match the generated commit');
}

if (import.meta.main) {
  const { GITHUB_REF_NAME: tag, WORKER_SHA256: sha256, WORKER_TREE: tree, MOOT_DISTRIBUTION_GITHUB_TOKEN: token } = process.env;
  const directory = resolve('target/cloudflare');
  const mode = process.argv[2];
  if (mode === 'publish') {
    assert.ok(token && process.env.GITHUB_REPOSITORY === 'helico-tech/moot', 'Missing distribution permission');
    publish(process.env.WORKER_REPO, tag, tree, github, token);
  } else {
    assert.ok(mode === 'build' || mode === 'verify');
    const outputs = prepare(directory, tag, mode === 'build' ? undefined : { sha256, tree });
    for (const [key, value] of Object.entries(outputs)) console.log(`${key}=${value}`);
  }
}
