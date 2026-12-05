import http from 'node:http';
import { setTimeout as sleep } from 'node:timers/promises';

const count = Number(process.argv[2]);
const mode = process.argv[3];
const duration = Number(process.argv[4]) * 1000;
const rate = Number(process.argv[5] || 0);
const agent = new http.Agent({ keepAlive: true, maxSockets: 128 });
const latencies = [];
const errors = {};
const tenants = Array(count).fill(0);
let bytes = 0;
let issued = 0;
let maxPending = 0;
const pending = new Set();
const articleSlugs = Array.from({ length: 100 }, (_, i) => i).filter(i => i % 10 !== 9);

function request(site, slug, expected) {
  return new Promise(resolve => {
    const start = performance.now();
    const req = http.get({ hostname: 'proxy', port: 8080, path: slug, agent,
      headers: { Host: `s${site}.bench.test` } }, response => {
      let size = 0;
      let body = '';
      response.on('data', chunk => {
        size += chunk.length;
        if (expected) body += chunk.toString();
      });
      response.on('error', err => resolve({ error: err.code || err.message }));
      response.on('end', () => {
        if (response.statusCode !== 200) return resolve({ error: `HTTP ${response.statusCode}` });
        if (!size || (expected && !body.includes(expected))) {
          return resolve({ error: `unexpected body (${size} bytes, title ${body.match(/<title>(.*?)<\/title>/s)?.[1]?.trim().slice(0, 150) ?? 'absent'})` });
        }
        resolve({ ms: performance.now() - start, size });
      });
    });
    req.on('error', err => resolve({ error: err.code || err.message }));
    req.setTimeout(5000, () => req.destroy(new Error('timeout')));
  });
}

if (mode === 'verify') {
  for (let from = 0; from < count; from += 16) {
    await Promise.all(Array.from({ length: Math.min(16, count - from) }, async (_, index) => {
      const site = from + index;
      for (const [path, expected] of [['/', `Tenant benchmark ${site}`], ['/articles/bench-article-0', 'Article 0:']]) {
        const result = await request(site, path, expected);
        if (result.error) throw new Error(`${site} ${path}: ${result.error}`);
      }
    }));
  }
  console.log(JSON.stringify({ verified: count }));
  agent.destroy();
  process.exit(0);
}

const began = performance.now();
const stop = began + duration;
async function send() {
  const n = issued++;
  const site = n % count;
  const visit = Math.floor(n / count) + site;
  const slug = visit % 5 === 0 ? '/' : `/articles/bench-article-${articleSlugs[(visit * 17) % articleSlugs.length]}`;
  const result = await request(site, slug);
  if (result.error) errors[result.error] = (errors[result.error] || 0) + 1;
  else {
    latencies.push(result.ms);
    tenants[site]++;
    bytes += result.size;
  }
}

let delayed = 0;
if (mode === 'fixed') {
  const spacing = 1000 / rate;
  const target = Math.round(duration / spacing);
  for (let i = 0; i < target; i++) {
    const scheduled = began + i * spacing;
    while (performance.now() < scheduled) await sleep(Math.max(1, scheduled - performance.now()));
    if (performance.now() - scheduled > 20) delayed++;
    const work = send().finally(() => pending.delete(work));
    pending.add(work);
    maxPending = Math.max(maxPending, pending.size);
  }
  await Promise.all(pending);
} else {
  await Promise.all(Array.from({ length: 64 }, async () => {
    while (performance.now() < stop) await send();
  }));
}
const elapsed = Math.max(performance.now() - began, duration) / 1000;
agent.destroy();
latencies.sort((a, b) => a - b);
const percentile = p => latencies[Math.ceil(latencies.length * p) - 1] ?? null;
console.log(JSON.stringify({ count, mode, rate, elapsed, issued, ok: latencies.length, errors,
  rps: latencies.length / elapsed, p50: percentile(0.5), p95: percentile(0.95),
  p99: percentile(0.99), minTenant: Math.min(...tenants), maxTenant: Math.max(...tenants),
  bytes, maxPending, delayed }));
