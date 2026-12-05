import csv
import json
from pathlib import Path
import statistics
import sys


path = Path(sys.argv[1])
events = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
environment = events[0]
print(f"{environment['revision']} {environment['imageId']}", file=sys.stderr)
print(f"{environment['cpu'].strip()}, {environment['docker']}", file=sys.stderr)


def med(rounds, key):
    return round(statistics.median(row[key] for row in rounds), 2)


rows = []
for size in environment["sizes"]:
    rounds = [row for row in events if row["type"] == "requests" and row["count"] == size]
    idle = [row for row in events if row["type"] == "stats" and row["size"] == size and row["phase"] == "idle"]
    load = [row for row in events if row["type"] == "stats" and row["size"] == size and row["phase"] == "load"]
    verified = [row for row in events if row["type"] == "verify" and row["verified"] == size]
    fixed = [row for row in rounds if row["mode"] == "fixed" and row["rate"] == 500]
    per_site = [row for row in rounds if row["mode"] == "fixed" and row["rate"] == size * 5]
    concurrent = [row for row in rounds if row["mode"] == "closed"]
    if len(idle) != 1 or len(load) != 2 or len(fixed) != 3 or len(per_site) != 3 or len(concurrent) != 3 or len(verified) != 1:
        continue
    max_memory = max(load, key=lambda row: row["totalMiB"])
    rows.append({
        "sites": size,
        "idle_mib": round(idle[0]["totalMiB"], 2),
        "idle_median_mib_per_site": round(idle[0]["medianMiB"], 2),
        "load_max_sample_mib": round(max_memory["totalMiB"], 2),
        "load_median_mib_per_site": round(max_memory["medianMiB"], 2),
        "proxy_at_load_mib": round(max_memory["proxyMiB"], 2),
        "fixed_5_per_site_achieved_rps": med(per_site, "rps"),
        "fixed_5_per_site_p95_ms": med(per_site, "p95"),
        "fixed_500_achieved_rps": med(fixed, "rps"),
        "fixed_500_p95_ms": med(fixed, "p95"),
        "fixed_500_p99_ms": med(fixed, "p99"),
        "concurrent_64_rps": med(concurrent, "rps"),
        "concurrent_64_p95_ms": med(concurrent, "p95"),
        "concurrent_64_p99_ms": med(concurrent, "p99"),
        "load_cms_cpu_pct": med(load, "totalCpuPct"),
        "load_proxy_cpu_pct": med(load, "proxyCpuPct"),
        "load_client_cpu_pct": med(load, "loaderCpuPct"),
        "ok": sum(row["ok"] for row in rounds),
        "errors": sum(sum(row["errors"].values()) for row in rounds),
        "fixed_500_delayed_over_20ms": sum(row["delayed"] for row in fixed),
    })

if not rows:
    raise SystemExit("No complete stages yet")

writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), lineterminator="\n")
writer.writeheader()
writer.writerows(rows)
