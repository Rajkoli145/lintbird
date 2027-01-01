'use strict';

// Shared launcher for the npm `agent-lint` and `agent-lint-mcp` commands.
// It downloads the release archive for this platform once, caches the
// binaries, and then runs them with the same arguments.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const pkg = require('../package.json');

function repoName() {
  if (process.env.AGENT_LINT_REPO) return process.env.AGENT_LINT_REPO;
  const url = (pkg.repository && pkg.repository.url) || '';
  const m = url.match(/github\.com[/:]([^/]+)\/([^/.]+)/);
  if (m) return `${m[1]}/${m[2]}`;
  return 'Rajkoli145/agent-lint';
}

function platformInfo() {
  const key = `${process.platform}-${process.arch}`;
  if (key === 'darwin-arm64') {
    return { key, asset: 'agent-lint-macos-arm64.tar.gz' };
  }
  if (key === 'linux-x64') {
    return { key, asset: 'agent-lint-linux-x86_64.tar.gz' };
  }
  if (key === 'linux-arm64') {
    return { key, asset: 'agent-lint-linux-arm64.tar.gz' };
  }
  throw new Error(
    `unsupported platform ${key}. Supported: macOS arm64, Linux x86_64, Linux arm64.`,
  );
}

async function downloadFile(url, dest) {
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) {
    throw new Error(`download failed (${res.status}) for ${url}`);
  }
  const data = Buffer.from(await res.arrayBuffer());
  fs.writeFileSync(dest, data);
}

async function ensureBinaries() {
  const { key, asset } = platformInfo();
  const cacheRoot = process.env.AGENT_LINT_CACHE_DIR || path.join(os.homedir(), '.cache', 'agent-lint');
  const dir = path.join(cacheRoot, `v${pkg.version}`, key);
  const cliPath = path.join(dir, 'agent-lint');
  const mcpPath = path.join(dir, 'agent-lint-mcp');
  if (fs.existsSync(cliPath) && fs.existsSync(mcpPath)) {
    return { cliPath, mcpPath };
  }
  const repo = repoName();
  if (repo.startsWith('OWNER/')) {
    throw new Error(
      'set AGENT_LINT_REPO to your GitHub repository (owner/name), or edit package.json repository.url',
    );
  }
  fs.mkdirSync(dir, { recursive: true });
  const url = `https://github.com/${repo}/releases/download/v${pkg.version}/${asset}`;
  const tmpArchive = path.join(dir, `${asset}.${process.pid}.tmp`);
  const tmpExtract = path.join(dir, `.extract-${process.pid}`);
  try {
    await downloadFile(url, tmpArchive);
    fs.mkdirSync(tmpExtract, { recursive: true });
    const res = spawnSync('tar', ['-xzf', tmpArchive, '-C', tmpExtract], { stdio: 'inherit' });
    if (res.error) throw res.error;
    if (res.status !== 0) throw new Error('tar could not extract the release archive');
    if (!fs.existsSync(path.join(tmpExtract, 'agent-lint'))) {
      throw new Error('release archive has no agent-lint binary');
    }
    if (!fs.existsSync(path.join(tmpExtract, 'agent-lint-mcp'))) {
      throw new Error('release archive has no agent-lint-mcp binary');
    }
    fs.chmodSync(path.join(tmpExtract, 'agent-lint'), 0o755);
    fs.chmodSync(path.join(tmpExtract, 'agent-lint-mcp'), 0o755);
    fs.renameSync(path.join(tmpExtract, 'agent-lint'), cliPath);
    fs.renameSync(path.join(tmpExtract, 'agent-lint-mcp'), mcpPath);
  } finally {
    fs.rmSync(tmpArchive, { force: true });
    fs.rmSync(tmpExtract, { recursive: true, force: true });
  }
  return { cliPath, mcpPath };
}

async function main() {
  const invoked = path.basename(process.argv[1] || '').replace(/\.js$/, '');
  const isMcp = invoked.includes('mcp');
  const { cliPath, mcpPath } = await ensureBinaries();
  const bin = isMcp ? mcpPath : cliPath;
  const res = spawnSync(bin, process.argv.slice(2), { stdio: 'inherit' });
  if (res.error) {
    console.error(`agent-lint: ${res.error.message}`);
    process.exit(1);
  }
  if (res.signal) {
    process.kill(process.pid, res.signal);
  }
  process.exit(res.status === null ? 1 : res.status);
}

main().catch((err) => {
  console.error(`agent-lint: ${err.message}`);
  process.exit(1);
});
