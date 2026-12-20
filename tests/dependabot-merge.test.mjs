import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

test('Dependabot workflow requests a rebase only for a conflicting, current PR', t => {
  let bash = 'bash';
  if (process.platform === 'win32') {
    const git = spawnSync('git', ['--exec-path'], { encoding: 'utf8' });
    const root = git.status === 0 && resolve(git.stdout.trim(), '../../..');
    bash = root && [join(root, 'bin/bash.exe'), join(root, 'usr/bin/bash.exe')].find(existsSync);
  }
  if (!bash || spawnSync(bash, ['--version']).status !== 0) {
    return t.skip('Requires Bash or Git for Windows Bash to exercise the workflow shell.');
  }

  const workflow = readFileSync(new URL('../.github/workflows/dependabot_merge.yml', import.meta.url), 'utf8');
  const script = workflow.replaceAll('\r\n', '\n').split('        run: |\n')[1]?.replace(/^          /gm, '');
  assert.ok(script);
  const mock = `
    exec 3<<< "$VIEWS"
    sleep() { :; }
    gh() {
      case "$*" in
        "pr view "*"--json comments,commits "*) echo "$REQUESTED" ;;
        "pr view "*) read -r view <&3 || return 2; echo "$view" ;;
        "pr merge "*) echo "$*" >&2; return "$MERGE_EXIT" ;;
        *) echo "$*" >&2 ;;
      esac
    }
  `;
  const url = 'https://github.com/example/repo/pull/109';
  function run(views, options = {}, status = 0) {
    const result = spawnSync(bash, ['--noprofile', '--norc', '-s'], {
      input: mock + script, encoding: 'utf8',
      env: {
        ...process.env, BASH_ENV: '', GH_TOKEN: 'mock', PR_URL: url, PR_HEAD_SHA: 'abc', DEFAULT_BRANCH: 'main',
        VIEWS: views.join('\n'), HAS_REBASE_TOKEN: 'true', REQUESTED: 'false', MERGE_EXIT: '0', ...options,
      },
    });
    assert.equal(result.status, status, result.error?.message || result.stdout + result.stderr);
    return result.stderr.trim().split('\n').filter(Boolean);
  }

  const unknown = 'OPEN false main abc UNKNOWN';
  const conflict = 'OPEN false main abc CONFLICTING';
  const clean = 'OPEN false main abc MERGEABLE';
  const rebase = `pr comment ${url} --body @dependabot rebase`;
  const approve = `pr review --approve ${url}`;
  const merge = `pr merge --auto --squash --match-head-commit abc ${url}`;

  assert.deepEqual(run([unknown, conflict]), [rebase]);
  assert.deepEqual(run([conflict], { REQUESTED: 'true' }), []);
  assert.deepEqual(run([conflict], { HAS_REBASE_TOKEN: 'false' }), []);
  assert.deepEqual(run(['OPEN false main newer CONFLICTING']), []);
  assert.deepEqual(run([unknown, clean]), [approve, merge]);
  assert.deepEqual(run([`${clean} APPROVED`]), [merge]);
  assert.deepEqual(run([clean, conflict], { MERGE_EXIT: '1' }), [approve, merge, rebase]);
  assert.deepEqual(run([clean, clean], { MERGE_EXIT: '1' }, 1), [approve, merge]);
  assert.deepEqual(run(Array(5).fill(unknown), {}, 1), []);
});
