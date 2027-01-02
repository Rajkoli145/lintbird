'use strict';

// Shared launcher for the npm `lintbird` and `lintbird-mcp` commands.
// It downloads the release archive and SHA256SUMS.txt for this platform once,
// verifies the archive checksum, caches the binaries, and runs them.

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const pkg = require('../package.json');

function repoName() {
  if (process.env.LINTBIRD_REPO) return process.env.LINTBIRD_REPO;
  const url = (pkg.repository && pkg.repository.url) || '';
  const m = url.match(/github\.com[/:]([^/]+)\/([^/.]+)/);
  if (m) return `${m[1]}/${m[2]}`;
  return 'Rajkoli145/lintbird';
}

function platformInfo() {
  const key = `${process.platform}-${process.arch}`;
  if (key === 'darwin-arm64') {
    return { key, asset: 'lintbird-macos-arm64.tar.gz' };
  }
  if (key === 'linux-x64') {
    return { key, asset: 'lintbird-linux-x86_64.tar.gz' };
  }
  if (key === 'linux-arm64') {
    return { key, asset: 'lintbird-linux-arm64.tar.gz' };
  }
  throw new Error(
    `unsupported platform ${key}. Supported: macOS arm64, Linux x86_64, Linux arm64.`,
  );
}

async function downloadBuffer(url) {
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) {
    throw new Error(`download failed (${res.status}) for ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

function verifyChecksum(archiveBuf, sumsText, asset) {
  const lines = sumsText.split(/\r?\n/);
  let expected = null;
  for (const line of lines) {
    const m = line.match(/^([a-fA-F0-9]{64})\s+\*?(.+)$/);
    if (m && m[2].trim() === asset) {
      expected = m[1].toLowerCase();
      break;
    }
  }
  if (!expected) {
    throw new Error(`checksum for ${asset} was not found in SHA256SUMS.txt`);
  }
  const actual = crypto.createHash('sha256').update(archiveBuf).digest('hex');
  if (actual !== expected) {
    throw new Error(`checksum mismatch for ${asset}: expected ${expected}, got ${actual}`);
  }
}

async function ensureBinaries() {
  const { key, asset } = platformInfo();
  const cacheRoot = process.env.LINTBIRD_CACHE_DIR || path.join(os.homedir(), '.cache', 'lintbird');
  const dir = path.join(cacheRoot, `v${pkg.version}`, key);
  const cliPath = path.join(dir, 'lintbird');
  const mcpPath = path.join(dir, 'lintbird-mcp');
  if (fs.existsSync(cliPath) && fs.existsSync(mcpPath)) {
    return { cliPath, mcpPath };
  }
  const repo = repoName();
  if (repo.startsWith('OWNER/')) {
    throw new Error(
      'set LINTBIRD_REPO to your GitHub repository (owner/name), or edit package.json repository.url',
    );
  }
  fs.mkdirSync(dir, { recursive: true });
  const baseUrl = (process.env.LINTBIRD_BASE_URL || `https://github.com/${repo}/releases/download/v${pkg.version}`).replace(/\/$/, '');
  const archiveUrl = `${baseUrl}/${asset}`;
  const sumsUrl = `${baseUrl}/SHA256SUMS.txt`;
  const tmpArchive = path.join(dir, `${asset}.${process.pid}.tmp`);
  const tmpExtract = path.join(dir, `.extract-${process.pid}`);
  try {
    const [archiveBuf, sumsBuf] = await Promise.all([
      downloadBuffer(archiveUrl),
      downloadBuffer(sumsUrl),
    ]);
    verifyChecksum(archiveBuf, sumsBuf.toString('utf8'), asset);
    fs.writeFileSync(tmpArchive, archiveBuf);
    fs.mkdirSync(tmpExtract, { recursive: true });
    const res = spawnSync('tar', ['-xzf', tmpArchive, '-C', tmpExtract], { stdio: 'inherit' });
    if (res.error) throw res.error;
    if (res.status !== 0) throw new Error('tar could not extract the release archive');
    if (!fs.existsSync(path.join(tmpExtract, 'lintbird'))) {
      throw new Error('release archive has no lintbird binary');
    }
    if (!fs.existsSync(path.join(tmpExtract, 'lintbird-mcp'))) {
      throw new Error('release archive has no lintbird-mcp binary');
    }
    fs.chmodSync(path.join(tmpExtract, 'lintbird'), 0o755);
    fs.chmodSync(path.join(tmpExtract, 'lintbird-mcp'), 0o755);
    fs.renameSync(path.join(tmpExtract, 'lintbird'), cliPath);
    fs.renameSync(path.join(tmpExtract, 'lintbird-mcp'), mcpPath);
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
    console.error(`lintbird: ${res.error.message}`);
    process.exit(1);
  }
  if (res.signal) {
    process.kill(process.pid, res.signal);
  }
  process.exit(res.status === null ? 1 : res.status);
}

main().catch((err) => {
  console.error(`lintbird: ${err.message}`);
  process.exit(1);
});
