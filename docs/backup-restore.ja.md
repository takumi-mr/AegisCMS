[← ドキュメント一覧へ戻る](README.ja.md)

[English](backup-restore.md) | **日本語**

# バックアップと復元

## 何がバックアップされるか

`aegis-server dump` は、次を 1 つの ZIP ファイルにまとめます。

- データベース: コンテンツとその版の履歴、設定、アカウント（パスワードのハッシュを含む）
- アップロードしたファイル

設定ファイル、スキーマ、テーマ、プラグインは**含まれません**。これらは Git で管理してください。ZIP にはアカウントが入っているので、秘密情報として保管します。

形式はデータベースに依存しないので、バックアップを使って SQLite から PostgreSQL や MySQL へ移すこともできます。

## バックアップを取る

サーバーを動かしたままで実行できます。

```bash
# バイナリ（展開したフォルダで）
./aegis-server dump --output backup.zip

# Docker: コンテナの中に作り、外へコピーする
docker exec aegiscms aegis-server dump --output /app/data/backup.zip
docker cp aegiscms:/app/data/backup.zip ./backup-$(date +%F).zip
docker exec aegiscms rm /app/data/backup.zip
```

データベースだけなら `--no-storage`、アップロードだけなら `--no-database` を付けます。

**[更新](upgrade.ja.md)の前には必ず**取ります。運用中のサイトでは、cron などで定期的にも取ってください。コピーは別のマシンにも置きます。

`deploy/` の複数サイト構成では、サイトのデータボリュームのバックアップを [deploy/README.ja.md の運用](../deploy/README.ja.md#5-運用) で確認してください。

## バックアップを検証する

```bash
./aegis-server restore --input backup.zip --verify-only
```

何も変更せずに、ファイルのチェックサムを確かめます。検証したことのないバックアップは、バックアップとは言えません。

## 復元する

できれば、新しい空のデータフォルダ（または新しい Docker ボリューム）に復元します。

```bash
# バイナリ: 同じ config・schemas・themes・plugins を置いた空のフォルダで
./aegis-server restore --input backup.zip

# Docker: まだ一度も起動していない新しいボリュームへ
docker run --rm -v aegis-data:/app/data -v "$PWD:/backup" \
  ghcr.io/takumi-mr/aegiscms:latest restore --input /backup/backup.zip
```

そのあとは、いつもどおりサーバーを起動します。

### 書き込む前の検査

`restore` は、レコードやファイルを書き込む前に、バックアップ全体を復元先と照らし合わせます。

- すでにあるレコードやファイル（`--overwrite` を付けないとき）
- 別のレコードが使っている一意の値（slug、公開中の slug、一意のフィールド、メールアドレス、注文番号など。`--overwrite` では解決しません）
- コンテンツの表が受け付けないレコード（必須の値が無い、列より長い文字列、スキーマのフィールドと合わない列の型）

問題があると `Restore stopped before writing any records or files` と出て、問題の一覧（最初の 20 件と残りの件数）を示して止まります。原因を直して、もう一度実行してください。この検査より前に行うのは、現在のスキーマに合わせた表と列の追加だけです。

### すでに起動したサイトに復元する

一度でも起動したサーバーは、いくつかの設定をすでに持っています。そのため、そのまま復元すると `already exists (use overwrite option to replace)` のような問題が報告されて止まります。誤ってデータを壊さないための確認です。今ある内容を本当に置き換えたいときだけ、`--overwrite` を付けます。

上書きする前に、サーバーを止めて、今の内容のバックアップを取ってください。

```bash
./aegis-server dump --output before-restore.zip
./aegis-server restore --input backup.zip --overwrite
```

`--overwrite` は、同じ ID やキーのものを置き換えます。バックアップに無いものは消しません。注文、掲示板の通報、送信済みのニュースレターは、すでにあればそのまま残します。

### 復元が途中で失敗したとき

復元は 1 つのトランザクションではありません。書き込みの途中でデータベースやストレージが失敗すると（接続の切断、ディスクの空き不足など）、そこまでに書いたものは残り、`Restore failed partway while restoring ...` と、止まった場所と原因が示されます。その状態のままサイトを動かさないでください。原因を取り除いてから、次のどれかで復旧します。

- **空の復元先だった場合**: 復元先（データフォルダ、ボリューム、データベース）を作り直して、もう一度復元します。
- **やり直して完了させる場合**: 同じバックアップを `--overwrite` で復元し直します。書き込み済みのコンテンツは、版の履歴に同じ版がもう一度追加されます。
- **復元前の状態に戻す場合**: データベースそのもののバックアップ（SQLite のファイルのコピー、`pg_dump`、`mysqldump`）があれば、それを戻すのが確実です。`before-restore.zip` を `--overwrite` で復元すると、上書きされた内容は戻りますが、失敗した復元が新しく追加したものは残ります。

### スキーマを変えたとき

カスタムフィールドは、バックアップ時点のスキーマではなく、`schemas` フォルダにある**現在の**スキーマに合わせて復元されます。使いたいスキーマは、復元の**前に**置いてください。スキーマにもうないフィールドは捨てられ、`Warning:` の行でどれかが示されます。標準のフィールド（タイトル、本文、日付）が黙って捨てられることはありません。

## 必要になる前に復元を試す

一度、予備のフォルダかボリュームにバックアップを復元して、開いてみてください。手順が通ることと、かかる時間が分かります。
