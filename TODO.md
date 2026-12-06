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

- 多言語対応の 2（翻訳版の API）を始めるとき: `get_content`・公開の記録の参照・`ensure_slug_free` は言語を指定していない。バックアップの復元前の検査（`aegis-backup` の `preflight.rs`）は slug を型の中で一意とみなすので、翻訳版を書けるようにする前に言語ごとにする。バックアップは `i18n_*` の列をまだ書き出さない。

---

## 未着手タスク (Backlog)

- コンテンツの多言語対応（設計は [docs/i18n.ja.md](docs/i18n.ja.md)。番号ごとに 1 PR。順序と注意は同 9）
    - [ ] 2. コンテンツ API の翻訳版
    - [ ] 3. 公開側（URL、テーマ、サイトマップ、フィード、検索、クエリ、キャッシュ）
    - [ ] 4. Admin Studio の手動翻訳
    - [ ] 5. カテゴリ・タグ・メニュー・サイト名
    - [ ] 6. ショップ
    - [ ] 7. `translate` フック、ジョブ、SDK、自動公開
    - [ ] 8. 公式の翻訳プラグイン
- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
