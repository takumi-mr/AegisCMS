#!/usr/bin/env node
// 各フロントエンドの `coverage/coverage-summary.json`（`npm run test:coverage` が作る）から、
// プロジェクトごととディレクトリごとのカバレッジの表（Markdown）を作る。
//
//   node scripts/frontend-coverage-summary.mjs
//
// 表は標準出力へ。CI では `$GITHUB_STEP_SUMMARY` に追記する。しきい値で落とすことはしない（計測だけ）。

import { existsSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const projects = ["admin", "plugin-builder", "theme-builder"];
const metrics = ["lines", "branches", "functions"];

const empty = () => Object.fromEntries(metrics.map((m) => [m, { total: 0, covered: 0 }]));
const add = (sum, entry) => {
  for (const m of metrics) {
    sum[m].total += entry[m].total;
    sum[m].covered += entry[m].covered;
  }
  return sum;
};
const percent = ({ total, covered }) =>
  total === 0 ? "-" : `${((covered / total) * 100).toFixed(1)}%`;
const row = (name, sum) =>
  `| ${name} | ${sum.lines.covered} / ${sum.lines.total} | ${metrics.map((m) => percent(sum[m])).join(" | ")} |`;
const header = (first) => [
  `| ${first} | Covered lines | Lines | Branches | Functions |`,
  "| --- | ---: | ---: | ---: | ---: |",
];

const totals = [];
const directories = [];
for (const project of projects) {
  const file = join(root, project, "coverage", "coverage-summary.json");
  if (!existsSync(file)) {
    console.error(
      `${relative(root, file)} not found: run "npm --prefix ${project} run test:coverage"`,
    );
    process.exit(1);
  }
  const { total, ...files } = JSON.parse(readFileSync(file, "utf8"));
  totals.push(row(project, total));
  for (const [filename, summary] of Object.entries(files)) {
    // `src` からの相対パスの、先頭のディレクトリでまとめる
    const parts = relative(join(root, project, "src"), filename).split(sep);
    const name = `${project}/src${parts.length > 1 ? `/${parts.slice(0, -1).join("/")}` : ""}`;
    let group = directories.find((d) => d.name === name);
    if (!group) directories.push((group = { name, sum: empty() }));
    add(group.sum, summary);
  }
}

const ratio = ({ sum }) => (sum.lines.total === 0 ? 1 : sum.lines.covered / sum.lines.total);
console.log(
  [
    "## Frontend coverage",
    "",
    ...header("Project"),
    ...totals,
    "",
    "### By directory",
    "",
    ...header("Directory"),
    ...directories
      .filter((d) => d.sum.lines.total > 0)
      .sort((a, b) => ratio(a) - ratio(b))
      .map((d) => row(d.name, d.sum)),
    "",
    "Unit tests (and Storybook tests for admin); Playwright E2E is not included.",
    "Sorted from the lowest. This only measures: it does not fail the build.",
  ].join("\n"),
);
