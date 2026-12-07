# AegisCMS TODO

> [!NOTE]
> 作業の再開時はここを読む。各作業の完了時に更新する。
> 完了したタスクは残さない。仕様は `docs/*.md`・`admin/README.md`、設計判断・注意点は [docs/architecture.ja.md](docs/architecture.ja.md)、開発手順は [docs/development.ja.md](docs/development.ja.md) に書いてから消す。
> **技術メモ・申し送り事項は変更ログ（CHANGELOG）を書く場所ではない**。単純な実装ログや変更履歴は記載せず、未解決の設計課題や既知の注意点のみを記録する。経緯は Git のコミットログや PR で追う。

---

## 直近の着手タスク

（なし）

---

## 技術メモ・申し送り事項

- 多言語対応の申し送り: 公開側の読み取りは `i18n::published` / `i18n::list_published` を通す。直接 DB を読む箇所のうち、oEmbed は原文の行を見たまま（6 のショップの残りと一緒に扱う）。

---

## 未着手タスク (Backlog)

- コンテンツの多言語対応（設計は [docs/i18n.ja.md](docs/i18n.ja.md)。番号ごとに 1 PR。順序と注意は同 9）
    - [ ] 6. ショップの残り（商品の翻訳・店頭・カート・注文の正規化・レビュー・購入権は実装済み）: 注文の言語（`orders` の列）と、その言語の明細名・注文確認ページ・顧客向けメール、会員の言語（登録時の URL の言語）と会員向けメール、バリエーションの名前・属性の表示名の言語ごとの値、Admin Studio の商品の画面（`ProductManager`）での翻訳の編集、oEmbed と商品の検索の言語
    - [x] 7. `translate` フック、ジョブ、SDK、自動公開、Admin Studio の「自動翻訳」ボタンとジョブの状態表示
    - [ ] 8. 公式の翻訳プラグイン
- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
