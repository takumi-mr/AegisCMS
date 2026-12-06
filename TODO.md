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
    - 公開側は、リクエストの言語を `i18n::current()`（URL の接頭辞で決まるタスクローカル）で持つ。読み取りは `i18n::published` / `i18n::list_published` を通す。直接 DB を読む箇所のうち oEmbed は原文の行を見たまま（ショップの残りと一緒に扱う）。
    - 宣言的クエリ（`queries`）は言語ごとではない（原文の結果だけ。翻訳版は集計に入らない）。結果と計算のキャッシュを言語ごとにする。
    - ページの slug と言語の接頭辞の衝突検査（設計 2）、`default_locale` を変えたときの起動時の検査（`i18n.default_locale` の設定との照合）はまだない。
    - アカウント・コメント・問い合わせなど、投稿後のリダイレクトは言語の接頭辞を外した URL へ行く。
    - タグの翻訳版の絞り込み・名前は DB の `i18n_source_id` を通して引く（翻訳版にタグは付かない）。関連記事（`list_related_by_tags`）は原文だけを対象にしていて、翻訳版では関連が出ない。タグの付け外しの監査ログ・検索の索引は原文の `id` で動く。カテゴリの関係は `localize_relations` で差し替えるが、`target` が `slug` の関係は言語をまたいで一致しうる。
    - 翻訳版の検索の索引は、原文を保存するとき（`search::refresh`）に翻訳版も読み直す。タグは原文のもの（5 で扱う）。
    - ヘッドレス API・MCP に `locale` はまだない（コンテンツ API だけ）。
    - 共通の値の複写（`mirror_shared_fields`）は原文の保存とは別の処理で、途中で止まっても次の原文の保存で追いつく。翻訳版のページに出る在庫は、`i18n::show_translation` が原文の行の今の値を読む。
    - Admin Studio の一覧は原文だけを並べ、言語ごとの状態（未翻訳・下書き・公開中・訳が古い）はまだ出さない（一覧の API が行ごとに翻訳の状態を返す必要がある）。翻訳版のタグ・コメントの受付は 5 で原文に従わせる。編集中に別の言語へ切り替えても未保存の変更の確認はない（記事の編集全般で未保存の確認がまだない）。

---

## 未着手タスク (Backlog)

- コンテンツの多言語対応（設計は [docs/i18n.ja.md](docs/i18n.ja.md)。番号ごとに 1 PR。順序と注意は同 9）
    - [ ] 6. ショップの残り（商品の翻訳・店頭・カート・注文の正規化・レビュー・購入権は実装済み）: 注文の言語（`orders` の列）と、その言語の明細名・注文確認ページ・顧客向けメール、会員の言語（登録時の URL の言語）と会員向けメール、バリエーションの名前・属性の表示名の言語ごとの値、Admin Studio の商品の画面（`ProductManager`）での翻訳の編集、oEmbed と商品の検索の言語
    - [x] 7. `translate` フック、ジョブ、SDK、自動公開、Admin Studio の「自動翻訳」ボタンとジョブの状態表示
    - [ ] 8. 公式の翻訳プラグイン
- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
