#!/usr/bin/env node
// サンプルの LP「ひより予約」のページとお知らせを API で投入する。
// トップページ（固定ページ home。レイアウトは "landing" で、テーマ hiyori の landing.html）は home.html から作る。
// 既にある slug はスキップするので、何度実行してもよい。--force で home を home.html の内容に戻す。
// 依存パッケージは不要（Node.js 18 以上）。
//
//   node examples/landing-page/seed.mjs [--url http://127.0.0.1:8080] [--user owner] [--password ...] [--force]
//
// パスワードは --password か環境変数 AEGIS_SEED_PASSWORD（既定: sample-password）。

import { readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

function arg(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
}

const BASE = arg('url', 'http://127.0.0.1:8080').replace(/\/$/, '');
const USER = arg('user', 'owner');
const PASSWORD = arg('password', process.env.AEGIS_SEED_PASSWORD ?? 'sample-password');
const FORCE = process.argv.includes('--force');

// ---------------------------------------------------------------------------
// トップページ（home.html）をブロックに分ける
// ---------------------------------------------------------------------------

// 「block」の区切りごとに「カスタム HTML」ブロック、「contact-form」の位置にお問い合わせフォームのブロック。
// 先頭の説明のコメント（最初の区切りより前）は入れない
function homeBlocks(html) {
  const blocks = [];
  const parts = html.split(/<!--\s*(block|contact-form)\s*-->/);
  for (let i = 1; i < parts.length; i += 2) {
    if (parts[i] === 'contact-form') {
      blocks.push({ name: 'core/contact-form', attributes: { form: 'default' }, children: [] });
    }
    const text = parts[i + 1].trim();
    if (text) {
      blocks.push({ name: 'core/html', attributes: { mode: 'sanitized' }, children: [], text });
    }
  }
  return blocks;
}

// ---------------------------------------------------------------------------
// ほかの固定ページ（テーマの page.html で表示する）
// ---------------------------------------------------------------------------

const pages = [
  {
    slug: 'company',
    title: '運営会社',
    body: `ひより予約は、株式会社ひよりテック（架空の会社です）が運営しています。

## 会社概要

- 社名: 株式会社ひよりテック
- 所在地: 東京都千代田区ひより町 1-2-3
- 設立: 2021 年 4 月
- 事業内容: 小規模店舗向けの予約管理サービスの開発・運営

このサイトは AegisCMS のサンプルの LP です。サービス・会社・数値はすべて架空のものです。`,
  },
  {
    slug: 'privacy',
    title: 'プライバシーポリシー',
    body: `株式会社ひよりテック（以下「当社」）は、お申し込み・お問い合わせでお預かりした個人情報を、次のとおり取り扱います。

## 利用の目的

- 無料トライアルのご案内と、資料のお届け
- お問い合わせへの回答
- サービスの改善のための統計（個人を特定しない形）

## 第三者への提供

法令に基づく場合を除き、ご本人の同意なく第三者に提供しません。

## お問い合わせ

個人情報の開示・訂正・削除のご依頼は、お問い合わせフォームからご連絡ください。`,
  },
];

// お知らせ（記事）。LP の「お知らせ」に最新の 3 件が出る（queries/latest_news.yaml）。
// 一覧は新しい順なので、先頭に出したいものを最後に作る
const news = [
  {
    slug: 'maintenance-december',
    title: '12 月のメンテナンスのお知らせ',
    excerpt: 'サービスの安定のため、深夜に 30 分ほどのメンテナンスを行います。',
    body: `サービスの安定のため、次の日時にメンテナンスを行います。この間は、予約ページと管理画面が使えません。

- 日時: 12 月 10 日（水）2:00〜2:30
- 対象: すべてのプラン

メンテナンスの前後に入った予約は、そのまま残ります。`,
  },
  {
    slug: 'analytics-csv',
    title: '来店の分析を CSV で書き出せるようになりました',
    excerpt: 'プロプランで、曜日・時間帯ごとの予約数を CSV で書き出せます。',
    body: `プロプランの「来店の分析」で、曜日・時間帯ごとの予約数とリピート率を CSV ファイルで書き出せるようになりました。

Excel や Google スプレッドシートで開いて、月ごとの比較などにお使いください。`,
  },
  {
    slug: 'line-booking',
    title: 'LINE からの予約に対応しました',
    excerpt: 'お店の LINE 公式アカウントから、そのまま予約できるようになりました。',
    body: `お店の LINE 公式アカウントのメニューから、そのまま予約できるようになりました。前日のリマインドも LINE で届きます。

## 設定のしかた

管理画面の「連携」から LINE 公式アカウントをつなぎ、リッチメニューに予約ページのリンクを置くだけです。`,
  },
];

// Markdown（見出し・箇条書き・段落だけ）をブロックに変換する
function toBlocks(markdown) {
  const blocks = [];
  for (const chunk of markdown.trim().split(/\n\s*\n/)) {
    const lines = chunk.split('\n');
    const heading = lines[0].match(/^(#{2,4})\s+(.*)$/);
    if (heading && lines.length === 1) {
      blocks.push({ name: 'core/heading', attributes: { level: heading[1].length }, children: [], text: heading[2] });
    } else if (lines.every((l) => /^- /.test(l))) {
      blocks.push({
        name: 'core/list',
        attributes: { ordered: false },
        children: lines.map((l) => ({ name: 'core/list-item', attributes: {}, children: [], text: l.slice(2) })),
      });
    } else {
      blocks.push({ name: 'core/paragraph', attributes: {}, children: [], text: lines.join('') });
    }
  }
  return blocks;
}

// ---------------------------------------------------------------------------
// API
// ---------------------------------------------------------------------------

let token;

async function api(method, path, body) {
  const headers = { authorization: `Bearer ${token}` };
  let payload;
  if (body !== undefined) {
    headers['content-type'] = 'application/json';
    payload = JSON.stringify(body);
  }
  const res = await fetch(BASE + path, { method, headers, body: payload });
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;
  return { status: res.status, data };
}

async function find(type, slug) {
  const { status, data } = await api('GET', `/api/v1/contents/${type}/${encodeURIComponent(slug)}`);
  return status === 200 ? data : null;
}

// 固定ページを作る。既にあれば、replace のときだけ内容を置き換える
async function putPage({ slug, title, blocks, layout }, replace = false) {
  const body = { title, slug, status: 'published', blocks, fields: { layout: layout ?? null } };
  const existing = await find('page', slug);
  if (existing && !replace) {
    console.log(`  skip   page/${slug}（作成済み。置き換えるときは --force）`);
    return;
  }
  // 公開済みのページを更新するときは publish: true で、保存した版を公開版にする（送らないと前の版のまま）
  const { status, data } = existing
    ? await api('PUT', `/api/v1/contents/page/${encodeURIComponent(slug)}`, { ...body, publish: true })
    : await api('POST', '/api/v1/contents/page', body);
  if (status !== 200 && status !== 201) {
    throw new Error(`page/${slug} を保存できませんでした (${status}): ${JSON.stringify(data)}`);
  }
  console.log(`  ${existing ? 'update' : 'create'} page/${slug}`);
}

async function createArticle({ slug, title, excerpt, body }) {
  if (await find('article', slug)) {
    console.log(`  skip   article/${slug}（作成済み）`);
    return;
  }
  const payload = { title, slug, status: 'published', blocks: toBlocks(body), fields: { excerpt } };
  const { status, data } = await api('POST', '/api/v1/contents/article', payload);
  if (status !== 200 && status !== 201) {
    throw new Error(`article/${slug} を作成できませんでした (${status}): ${JSON.stringify(data)}`);
  }
  console.log(`  create article/${slug}`);
}

// ---------------------------------------------------------------------------

async function main() {
  const login = await fetch(`${BASE}/api/v1/auth/session`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ username: USER, password: PASSWORD }),
  }).catch((e) => {
    throw new Error(`${BASE} に接続できません。サーバーを起動してください (${e.message})`);
  });
  if (!login.ok) {
    throw new Error(`ログインできませんでした (${login.status})。--user / --password を確かめてください`);
  }
  token = (await login.json()).id;
  console.log(`${BASE} に ${USER} でログインしました`);

  console.log('トップページ（レイアウト landing）');
  const html = await readFile(join(here, 'home.html'), 'utf8');
  await putPage({ slug: 'home', title: 'ひより予約', blocks: homeBlocks(html), layout: 'landing' }, FORCE);

  console.log('固定ページ');
  for (const p of pages) {
    await putPage({ slug: p.slug, title: p.title, blocks: toBlocks(p.body) });
  }

  console.log('お知らせ');
  for (const [i, n] of news.entries()) {
    // 公開日時が同じ秒だと、新しい順に並べたときの順序が決まらないので、1 秒ずつあけて作る
    if (i > 0) await new Promise((resolve) => setTimeout(resolve, 1100));
    await createArticle(n);
  }

  console.log(`\n完了: ${BASE}/ を開いてください（管理画面は ${BASE}/admin/）`);
}

main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
