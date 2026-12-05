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

- `admin/package.json` の `overrides`（`glob` → `minimatch ^11.0.5`）は、Dependabot の minimatch の警告（11.0.1 未満が対象）を避けるための一時的なもの。`@storybook/react-vite` が固定する `@joshwooding/vite-plugin-react-docgen-typescript@0.7` が `glob@13`（`minimatch ^10`）に依存するため。react-vite が新しい docgen プラグイン（`glob` に依存しない 0.9 系）に上がったら外す。`npm audit` に残る `glob` の警告（moderate）は、修正が react-vite のメジャーダウングレードになるため対応しない。

- S3/CDN を使う既存環境の本番切り替え時に、既存オブジェクトの Content-Type とキャッシュ、および問い合わせ添付の `contact/` を公開ポリシーから除外していることを確認する。 [メディア API](docs/media.ja.md) · [問い合わせ](docs/contact.ja.md)

---

## 未着手タスク (Backlog)

- バックアップの復元を適用する前に衝突とスキーマ適合性を確認し、途中失敗時の復旧手順を整える。
- イベントバスの再同期に宣言的クエリ、リダイレクト、お知らせを含める。
- 宣言的クエリが参照先の公開状態やタイトルの変更でも再計算されるようにする。
- 宣言的クエリの副表の再構築とローリング更新を両立する手順を決める。
