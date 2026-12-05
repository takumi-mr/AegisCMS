import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { appendFile, mkdir, readFile, writeFile, rm } from 'node:fs/promises';
import os from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { setTimeout as sleep } from 'node:timers/promises';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const outputDir = join(root, 'target', 'multitenant-benchmark');
const exec = promisify(execFile);
const image = process.argv[2] || 'aegiscms-multitenant-bench:0.13.0';
const sizes = (process.env.BENCH_COUNTS || '1,10,50,100').split(',').map(Number);
if (sizes.some((size, i) => !Number.isInteger(size) || size <= (sizes[i - 1] ?? 0) || size > 256)) {
  throw new Error('BENCH_COUNTS must be increasing positive integers up to 256');
}
const tag = `aegis-mt-${randomBytes(4).toString('hex')}`;
const seeded = `${tag}:seed`;
const data = join(outputDir, tag);
const outfile = join(outputDir, `${tag}.jsonl`);
const seed = `${tag}-seed`;
const loader = `${tag}-loader`;
const proxy = `${tag}-proxy`;
const sites = [];
let networkCreated = false;
let seedImageCreated = false;
const created = new Set();

async function docker(...args) {
  try {
    const result = await exec('docker', args, { maxBuffer: 8 * 1024 * 1024, timeout: 180000 });
    return (args[0] === 'logs' ? `${result.stdout}\n${result.stderr}` : result.stdout).trim();
  } catch (error) {
    // The argv can include the temporary seed credential.
    throw new Error(`docker ${args[0]} failed: ${error.stderr?.trim() || error.stdout?.trim() || error.code}`);
  }
}

async function record(entry) {
  await appendFile(outfile, `${JSON.stringify(entry)}\n`);
  console.log(JSON.stringify(entry));
}

async function start(name, args) {
  await docker('create', '--name', name, '--label', `aegis.benchmark=${tag}`, '--network', tag, ...args);
  created.add(name);
  await docker('start', name);
}

async function remove(name) {
  if (created.has(name)) {
    await docker('rm', '-f', '-v', name);
    created.delete(name);
  }
}

async function waitReady(site) {
  for (let attempt = 0; attempt < 90; attempt++) {
    try {
      await docker('exec', site, 'curl', '-fsS', '--max-time', '2', 'http://127.0.0.1:8080/api/v1/health');
      return;
    } catch {
      const state = await docker('inspect', '--format', '{{.State.Status}}', site);
      if (state !== 'running') break;
      await sleep(500);
    }
  }
  throw new Error(`${site} failed to start\n${(await docker('logs', '--tail', '15', site)).slice(-3000)}`);
}

async function runLoad(size, mode, seconds, rate) {
  const output = await docker('exec', loader, 'node', '/tmp/load.mjs', `${size}`, mode, `${seconds}`, `${rate}`);
  return JSON.parse(output);
}

const mib = units => {
  const match = units.trim().match(/^([\d.]+)\s*(B|KiB|MiB|GiB|TiB)$/);
  if (!match) throw new Error(`Unexpected Docker memory value ${units}`);
  return Number(match[1]) * 1024 ** (['B', 'KiB', 'MiB', 'GiB', 'TiB'].indexOf(match[2]) - 2);
};
function median(numbers) {
  const sorted = numbers.toSorted((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

async function snapshot(size, phase) {
  const result = await docker('stats', '--no-stream', '--format', '{{json .}}', ...sites, proxy, loader);
  const stats = result.split('\n').map(line => JSON.parse(line));
  const cms = stats.filter(item => sites.includes(item.Name));
  if (cms.length !== size) throw new Error(`Expected ${size} Docker metrics rows, got ${cms.length}`);
  const memory = item => mib(item.MemUsage.split('/')[0]);
  const cpu = item => Number.parseFloat(item.CPUPerc);
  const values = cms.map(memory);
  const proxyStats = stats.find(item => item.Name === proxy);
  const loadStats = stats.find(item => item.Name === loader);
  await record({ type: 'stats', size, phase, totalMiB: values.reduce((a, b) => a + b, 0),
    medianMiB: median(values), minMiB: Math.min(...values), maxMiB: Math.max(...values),
    totalCpuPct: cms.reduce((sum, item) => sum + cpu(item), 0), proxyMiB: memory(proxyStats),
    proxyCpuPct: cpu(proxyStats), loaderCpuPct: cpu(loadStats), containers: stats });
}

async function setProxy() {
  await remove(proxy);
  const upstreams = sites.map((_, i) => `upstream u${i} { server t${i}:8080; keepalive 8; }`).join('\n');
  const mappings = sites.map((_, i) => `s${i}.bench.test u${i};`).join('\n');
  const nginx = `worker_processes 4;\nevents { worker_connections 4096; }\nhttp {
    access_log off;
    ${upstreams}
    map $host $tenant { default ''; ${mappings} }
    server {
      listen 8080;
      location / {
        if ($tenant = '') { return 404; }
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header Connection '';
        proxy_pass http://$tenant;
      }
    }
  }\n`;
  const path = join(data, 'nginx.conf');
  await writeFile(path, nginx);
  await docker('create', '--name', proxy, '--label', `aegis.benchmark=${tag}`, '--network', tag,
    '--network-alias', 'proxy', 'nginx:stable-alpine');
  created.add(proxy);
  await docker('cp', path, `${proxy}:/etc/nginx/nginx.conf`);
  await docker('start', proxy);
  await docker('exec', proxy, 'nginx', '-t');
  await sleep(1000);
}

try {
  await mkdir(data, { recursive: true });
  await record({ type: 'environment', tag, image, revision: (await exec('git', ['rev-parse', 'HEAD'], { cwd: root })).stdout.trim(),
    imageId: await docker('image', 'inspect', '--format', '{{.Id}}', image),
    docker: JSON.parse(await docker('info', '--format', '{"cpus":{{.NCPU}},"memory":{{.MemTotal}},"kernel":{{json .KernelVersion}},"version":{{json .ServerVersion}}}')),
    cpu: os.cpus()[0]?.model, sizes });
  await docker('network', 'create', '--internal', '--label', `aegis.benchmark=${tag}`, tag);
  networkCreated = true;
  await start(loader, ['node:24-bookworm-slim', 'sleep', 'infinity']);
  await docker('cp', join(here, 'load.mjs'), `${loader}:/tmp/load.mjs`);
  await docker('cp', join(root, 'scripts', 'seed-benchmark.mjs'), `${loader}:/tmp/seed-benchmark.mjs`);
  await start(seed, ['--network-alias', 'seed', '--no-healthcheck', image]);
  await waitReady(seed);
  const configPath = join(data, 'docker.toml');
  await docker('cp', `${seed}:/app/config/docker.toml`, configPath);
  const baseConfig = await readFile(configPath, 'utf8');
  if (!/^site_title\s*=\s*".*"/m.test(baseConfig)) throw new Error('The Docker config has no site_title');
  const password = `BenchAa1!${randomBytes(18).toString('hex')}`;
  await docker('exec', seed, 'aegis-server', 'init', '--admin-user', 'bench', '--admin-password', password,
    '--sample-data', 'false', '--non-interactive');
  const seededOutput = await docker('exec', '-e', `AEGIS_BENCH_PASSWORD=${password}`, loader, 'node', '/tmp/seed-benchmark.mjs',
    '--url', 'http://seed:8080', '--user', 'bench', '-n', '100', '--categories', '10', '-c', '4');
  await docker('stop', '-t', '10', seed);
  const db = join(data, 'aegis.db');
  await docker('cp', `${seed}:/app/data/aegis.db`, db);
  const dbCheck = await exec('python', ['-c', 'import sqlite3,sys; db=sqlite3.connect(sys.argv[1]); db.execute("DELETE FROM _aegis_settings WHERE name = ?", ("site.title",)); db.commit(); db.execute("PRAGMA journal_mode=DELETE"); assert db.execute("PRAGMA quick_check").fetchone()==("ok",); print(db.execute("SELECT status, COUNT(*) FROM content_article WHERE slug GLOB ? GROUP BY status", ("bench-article-*",)).fetchall())', db]);
  if (!dbCheck.stdout.includes("('published', 90)")) throw new Error(`Unexpected seed rows: ${dbCheck.stdout}`);
  await record({ type: 'seed', version: await docker('exec', loader, 'node', '--version'),
    seed: seededOutput.split('\n').at(-1), articleCounts: dbCheck.stdout.trim() });
  await remove(seed);
  const dockerfile = join(data, 'Dockerfile');
  await writeFile(dockerfile, `FROM ${image}\nCOPY --chown=aegis:aegis aegis.db /app/data/aegis.db\n`);
  await docker('build', '--network', 'none', '--file', dockerfile, '--tag', seeded, data);
  seedImageCreated = true;
  for (const size of sizes) {
    for (let from = sites.length; from < size; from += 10) {
      const added = Array.from({ length: Math.min(10, size - from) }, (_, offset) => from + offset);
      const starts = await Promise.allSettled(added.map(async i => {
        const name = `${tag}-t${i}`;
        const conf = join(data, `site${i}.toml`);
        await writeFile(conf, baseConfig.replace(/^site_title\s*=\s*".*"/m, `site_title = "Tenant benchmark ${i}"`));
        await docker('create', '--name', name, '--label', `aegis.benchmark=${tag}`, '--network', tag,
          '--network-alias', `t${i}`, '--no-healthcheck', '-e', 'AEGIS_CONFIG=/app/tenant.toml', seeded);
        created.add(name);
        await docker('cp', conf, `${name}:/app/tenant.toml`);
        await docker('start', name);
        await waitReady(name);
        sites[i] = name;
      }));
      const failed = starts.find(start => start.status === 'rejected');
      if (failed) throw failed.reason;
    }
    await setProxy();
    const siteVolumes = (await docker('inspect', '--format', '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}', ...sites)).split('\n');
    if (siteVolumes.length !== size || new Set(siteVolumes).size !== size || siteVolumes.some(volume => !volume.trim())) {
      throw new Error(`Expected ${size} distinct SQLite data volumes`);
    }
    await record({ type: 'verify', ...(await runLoad(size, 'verify', 0, 0)), dataVolumes: siteVolumes.length });
    if (process.env.BENCH_VERIFY_ONLY === '1') continue;
    await sleep(3000);
    await snapshot(size, 'idle');
    await runLoad(size, 'fixed', 3, Math.max(size * 5, 50));
    for (const rate of [size * 5, 500]) {
      for (let round = 1; round <= 3; round++) {
        await record({ type: 'requests', phase: 'fixed', round, ...(await runLoad(size, 'fixed', 8, rate)) });
      }
      if (rate === 500) break;
    }
    for (let round = 1; round <= 3; round++) {
      await record({ type: 'requests', phase: 'concurrent64', round, ...(await runLoad(size, 'closed', 8, 0)) });
    }
    const probe = runLoad(size, 'closed', 12, 0);
    try {
      await sleep(2500);
      await snapshot(size, 'load');
      await sleep(1000);
      await snapshot(size, 'load');
    } finally {
      await record({ type: 'instrumented', ...(await probe) });
    }
  }
} finally {
  const cleanup = await Promise.allSettled([...created].map(name => remove(name)));
  for (const result of cleanup) if (result.status === 'rejected') console.error(result.reason.message);
  if (networkCreated) {
    try { await docker('network', 'rm', tag); } catch (error) { console.error(error.message); }
  }
  if (seedImageCreated) {
    try { await docker('image', 'rm', seeded); } catch (error) { console.error(error.message); }
  }
  // Keep generated configs for inspection and discard the DB containing the seed admin.
  await rm(join(data, 'aegis.db'), { force: true });
}
