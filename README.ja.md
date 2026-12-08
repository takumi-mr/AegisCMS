# AegisCMS

[English](README.md) | **日本語**

AegisCMS は、Rust 製のセキュアな CMS です。1 つのバイナリで動き、プラグインは WebAssembly のサンドボックス内で実行します。コンテンツの型などの設定はファイルに書き、Git で管理できます。

- 最初は SQLite だけで動き、必要に応じて PostgreSQL・MySQL を使えます
- ブラウザの管理画面（Admin Studio）で、ブロックを並べて記事を書けます
- プラグインは、許可した操作しか実行できません

## 試してみる

Docker で起動して、最初の管理者を作ります。

```bash
docker run -d --name aegiscms -p 8080:8080 -v aegis-data:/app/data ghcr.io/takumi-mr/aegiscms:latest
docker exec -it aegiscms aegis-server user add admin --role admin
```

起動したら <http://localhost:8080/admin/> を開きます。

## くわしく知る

ドキュメントは英語です。

- [README（英語）](README.md): 特徴、動作環境、全体の設計
- [インストール](docs/install.md): Docker、Linux、Windows での導入
- [ドキュメント一覧](docs/README.md): 運用、テーマとプラグインの開発、API

## 質問・不具合の報告

[Issues](https://github.com/takumi-mr/AegisCMS/issues) は日本語で書いても構いません。脆弱性は公開の Issue に書かず、[非公開の報告フォーム](https://github.com/takumi-mr/AegisCMS/security/advisories/new)から知らせてください。

## ライセンス

[MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) のいずれかを選べます。
