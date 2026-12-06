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

- 多言語対応の 3 以降の申し送り:
    - 公開側の読み取り（一覧・取得・検索・クエリ・フィード・サイトマップ）は、今は原文の行だけを見る（`LocaleFilter::Source` が既定）。言語の URL を入れるとき、見る言語を明示する。
    - ページの slug と言語の接頭辞の衝突検査（設計 2）、`default_locale` を変えたときの起動時の検査（`i18n.default_locale` の設定との照合）はまだない。
    - ヘッドレス API・MCP に `locale` はまだない（コンテンツ API だけ）。
    - 翻訳版の公開は「翻訳版と原文の両方が公開中」が条件（設計 3.3）。公開の読み取りを足すときに判定する。API 側は今、原文が下書きでも翻訳版を公開にできる。
    - 共通の値の複写（`mirror_shared_fields`）は原文の保存とは別の処理で、途中で止まっても次の原文の保存で追いつく。ショップの在庫は 6 で、原文の行だけを読む形にする。
    - 版の復元（`restore`）は言語を保つが、翻訳版の `source_revision` は更新しない（古いまま）。

---

## 未着手タスク (Backlog)

- コンテンツの多言語対応（設計は [docs/i18n.ja.md](docs/i18n.ja.md)。番号ごとに 1 PR。順序と注意は同 9）
    - [ ] 3. 公開側（URL、テーマ、サイトマップ、フィード、検索、クエリ、キャッシュ）
    - [ ] 4. Admin Studio の手動翻訳
    - [ ] 5. カテゴリ・タグ・メニュー・サイト名
    - [ ] 6. ショップ
    - [ ] 7. `translate` フック、ジョブ、SDK、自動公開
    - [ ] 8. 公式の翻訳プラグイン
- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
