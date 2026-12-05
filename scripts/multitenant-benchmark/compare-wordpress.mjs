import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { appendFile, mkdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { setTimeout as sleep } from 'node:timers/promises';

const here = dirname(fileURLToPath(import.meta.url));
const outputDir = resolve(here, '../../target/multitenant-benchmark');
const exe = promisify(execFile);
const count = Number(process.env.BENCH_BLOGS || 100);
if (count < 1 || count > 100 || !Number.isInteger(count)) throw new Error('BENCH_BLOGS must be an integer from 1 to 100');
const tag = `aegis-wp-${randomBytes(4).toString('hex')}`;
const names = Object.fromEntries(['wp', 'db', 'proxy', 'loader', 'cli'].map(key => [key, `${tag}-${key}`]));
const folder = join(outputDir, tag);
const output = join(outputDir, `${tag}.jsonl`);
const containers = new Set();
const dbPassword = randomBytes(20).toString('hex');
const dbRootPassword = randomBytes(20).toString('hex');
const adminPassword = randomBytes(20).toString('hex');
const dbEnv = ['-e', 'WORDPRESS_DB_HOST=db', '-e', 'WORDPRESS_DB_NAME=bench', '-e', 'WORDPRESS_DB_USER=bench', '-e', `WORDPRESS_DB_PASSWORD=${dbPassword}`];

async function docker(...args) {
  try {
    const result = await exe('docker', args, { timeout: 480000, maxBuffer: 4 * 1024 * 1024 });
    return args[0] === 'logs' ? `${result.stdout}\n${result.stderr}` : result.stdout.trim();
  } catch (error) {
    const message = `${error.stderr || ''}\n${error.stdout || ''}`.replaceAll(dbPassword, '[credential]').replaceAll(dbRootPassword, '[credential]').replaceAll(adminPassword, '[credential]');
    throw new Error(`docker ${args[0]} failed (${error.code}): ${message.trim().slice(-6000)}`);
  }
}

async function create(key, ...args) {
  await docker('create', '--name', names[key], '--label', `aegis.benchmark=${tag}`, '--network', tag, '--network-alias', key, ...args);
  containers.add(names[key]);
}

async function start(key) {
  await docker('start', names[key]);
}

async function waitFor(action) {
  let last;
  for (let i = 0; i < 60; i++) {
    try { await action(); return; } catch (error) { last = error; await sleep(500); }
  }
  throw last;
}

async function cli(...args) {
  return docker('exec', names.cli, 'wp', ...args);
}

async function record(entry) {
  await appendFile(output, JSON.stringify(entry) + '\n');
  console.log(JSON.stringify(entry));
}

async function load(mode, seconds, rate) {
  return JSON.parse(await docker('exec', names.loader, 'node', '/tmp/load.mjs', `${count}`, mode, `${seconds}`, `${rate}`));
}

async function stats(phase) {
  const raw = await docker('stats', '--no-stream', '--format', '{{json .}}', names.wp, names.db, names.proxy, names.loader);
  await record({ type: 'stats', phase, containers: raw.split('\n').map(line => JSON.parse(line)) });
}

let networkCreated = false;
try {
  await mkdir(folder, { recursive: true });
  await docker('network', 'create', '--internal', '--label', `aegis.benchmark=${tag}`, tag);
  networkCreated = true;
  const images = ['wordpress:6-php8.3-fpm', 'mariadb:11', 'nginx:stable-alpine', 'wordpress:cli', 'node:24-bookworm-slim'];
  const imageIds = await docker('image', 'inspect', '--format', '{{json .RepoTags}} {{.Id}}', ...images);
  await record({ type: 'environment', tag, count, fpmWorkers: 32, imageIds: imageIds.split('\n') });
  await create('db', '-e', `MARIADB_ROOT_PASSWORD=${dbRootPassword}`, '-e', 'MARIADB_DATABASE=bench', '-e', 'MARIADB_USER=bench',
    '-e', `MARIADB_PASSWORD=${dbPassword}`, images[1], '--innodb-flush-log-at-trx-commit=2');
  await start('db');
  await waitFor(() => docker('exec', names.db, 'healthcheck.sh', '--connect', '--innodb_initialized'));
  await create('wp', ...dbEnv, images[0]);
  const pool = join(folder, 'zzz-bench.conf');
  await writeFile(pool, '[www]\npm = static\npm.max_children = 32\n');
  await docker('cp', pool, `${names.wp}:/usr/local/etc/php-fpm.d/zzz-bench.conf`);
  await start('wp');
  await waitFor(() => docker('exec', names.wp, 'test', '-s', '/var/www/html/wp-config.php'));
  await create('cli', '--volumes-from', names.wp, '--user', '33:33', ...dbEnv, '-e', `BENCH_BLOGS=${count}`,
    '--entrypoint', 'sleep', images[3], 'infinity');
  await start('cli');
  await docker('cp', join(here, 'seed-wordpress.php'), `${names.cli}:/tmp/seed-wordpress.php`);
  await cli('core', 'multisite-install', '--url=http://bench.test', '--title=Benchmark Network', '--subdomains',
    '--admin_user=bench', `--admin_password=${adminPassword}`, '--admin_email=bench@example.test', '--skip-email');
  const seedOutput = await cli('eval-file', '/tmp/seed-wordpress.php', '--url=http://bench.test');
  await docker('exec', names.db, 'sh', '-c', 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" mariadb --user=root -e "SET GLOBAL innodb_flush_log_at_trx_commit = 1"');
  await record({ type: 'seed', version: await cli('core', 'version'), theme: await cli('option', 'get', 'stylesheet', '--url=http://s0.bench.test'),
    php: (await docker('exec', names.wp, 'php', '-v')).split('\n')[0],
    db: await docker('exec', names.db, 'mariadb', '--version'), seed: seedOutput.split('\n').at(-1) });
  await docker('restart', names.wp);
  await create('proxy', '--volumes-from', `${names.wp}:ro`, images[2]);
  const conf = join(folder, 'nginx.conf');
  await writeFile(conf, `worker_processes 4;
events { worker_connections 4096; }
http {
  access_log off;
  upstream php { server wp:9000; }
  server {
    listen 8080;
    server_name .bench.test;
    root /var/www/html;
    index index.php;
    location / { try_files $uri $uri/ /index.php?$args; }
    location ~ \\.php$ {
      include /etc/nginx/fastcgi_params;
      fastcgi_param HTTP_HOST $host;
      fastcgi_param SERVER_PORT 80;
      fastcgi_param SERVER_NAME $host;
      fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
      fastcgi_pass php;
    }
  }
}
`);
  await docker('cp', conf, `${names.proxy}:/etc/nginx/nginx.conf`);
  await start('proxy');
  await docker('exec', names.proxy, 'nginx', '-t');
  await create('loader', images[4], 'sleep', 'infinity');
  await start('loader');
  await docker('cp', join(here, 'load.mjs'), `${names.loader}:/tmp/load.mjs`);
  try {
    await record({ type: 'verify', ...(await load('verify', 0, 0)) });
  } catch (error) {
    const rewrite = await cli('eval', '$p=get_page_by_path("bench-article-0", OBJECT, "post"); echo get_permalink($p), "\n"; echo implode("\n", array_slice(array_keys(get_option("rewrite_rules") ?: []), -20));', '--url=http://s0.bench.test');
    throw new Error(`${error.message}\nWordPress permalink diagnostics:\n${rewrite}`);
  }
  if (process.env.BENCH_VERIFY_ONLY !== '1') {
    await stats('idle');
    await load('closed', 4, 0);
    const closed = [];
    for (let round = 1; round <= 3; round++) {
      const result = await load('closed', 8, 0);
      closed.push(result.rps);
      await record({ type: 'requests', round, ...result });
    }
    // Measure a stable fixed rate even if the 64-way run cannot sustain 500 req/s.
    const median = closed.toSorted((a, b) => a - b)[1];
    for (const rate of median > 500 ? [100, 500] : [Math.max(10, Math.min(100, Math.floor(median * 0.6)))]) {
      for (let round = 1; round <= 3; round++) {
        await record({ type: 'requests', round, ...(await load('fixed', 8, rate)) });
      }
    }
    const probe = load('closed', 12, 0);
    await sleep(2500);
    await stats('load');
    await record({ type: 'instrumented', ...(await probe) });
  }
} finally {
  for (const name of [names.loader, names.proxy, names.cli, names.wp, names.db]) {
    if (containers.has(name)) {
      try { await docker('rm', '-f', '-v', name); } catch (error) { console.error(error.message); }
    }
  }
  if (networkCreated) {
    try { await docker('network', 'rm', tag); } catch (error) { console.error(error.message); }
  }
}
