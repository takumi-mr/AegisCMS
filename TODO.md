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

- S3/CDN を使う既存環境の本番切り替え時に、既存オブジェクトの Content-Type とキャッシュ、および問い合わせ添付の `contact/` を公開ポリシーから除外していることを確認する。 [メディア API](docs/media.ja.md) · [問い合わせ](docs/contact.ja.md)

---

## 未着手タスク (Backlog)

- TypeScript 7.1 の安定版が出たら、`admin/package.json` の併置（`typescript` は TypeScript 6 の互換パッケージ、`@typescript/native` は `tsc` に使う 7）を `typescript` 1 つに戻す。併置は Storybook の docgen が TypeScript 7.0 の API を使えないため。戻すときは `build-storybook` に TypeScript の警告が出ず、Controls に props が出ることを確認し、ライセンス一覧を作り直す（`task licenses:generate`）。
- バックアップの復元を適用する前に衝突とスキーマ適合性を確認し、途中失敗時の復旧手順を整える。
- 宣言的クエリが参照先の公開状態やタイトルの変更でも再計算されるようにする。
- 宣言的クエリの副表の再構築とローリング更新を両立する手順を決める。
