# AegisCMS TODO

> [!NOTE]
> 作業の再開時はここを読む。各作業の完了時に更新する。
> 完了したタスクは残さない。仕様は `docs/*.md`・`admin/README.md`、設計判断・注意点は [docs/architecture.md](docs/architecture.md)、開発手順は [docs/development.md](docs/development.md) に書いてから消す。
> **技術メモ・申し送り事項は変更ログ（CHANGELOG）を書く場所ではない**。単純な実装ログや変更履歴は記載せず、未解決の設計課題や既知の注意点のみを記録する。経緯は Git のコミットログや PR で追う。

---

## 直近の着手タスク

（なし）

---

## 技術メモ・申し送り事項

- 公式の翻訳プラグイン（AegisCMS-Plugin の `official-translate`）は、Claude で長い記事を訳したときに 1 回の HTTP の 10 秒に収まるかを実機で測っていない。収まらなければ、`translate` フックだけ HTTP の上限を延ばすかを決める（[docs/i18n.md の 6.3](docs/i18n.md#63-jobs)）。

---

## 未着手タスク (Backlog)

- （後回し）問い合わせフォームの、設定ファイルに書いた見出し・項目名を言語ごとに書けるようにする。今は組み込みの既定だけがページの言語になる。当面はこのままにする（作り込みすぎず、足りないサイトは外部のフォームサービスを使う方針。[docs/i18n.md の 8](docs/i18n.md#8-apis-and-related-features)）。
- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
