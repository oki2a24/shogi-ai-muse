# ShogiHome で遊ぶ（人間用）

このエンジン（Rust 版）を自分の PC でビルドし、将棋 GUI「ShogiHome」に
登録して対局できるようにするまでの手順です。

AI エージェントに作業させたい場合は、AI 用ドキュメント
（`docs/shogihome-ai.md`）にコピー＆ペースト用のプロンプトがあります。

## 必要なもの

- ShogiHome（無料の将棋 GUI）
- Rust ツールチェーン（`cargo` コマンド）
- git

対応 OS は ShogiHome と Rust が動く環境（Windows / macOS / Linux）です。

## 手順 1: ShogiHome をインストールする

公式 GitHub の Releases から、自分の OS 用のインストーラーを
ダウンロードしてインストールします。

- https://github.com/sunfish-shogi/shogihome/releases

macOS では、初回起動時に「開発元を確認できない」と表示されることが
あります。その場合は ShogiHome を右クリック（または Control+クリック）
して「開く」を選んでください。

## 手順 2: Rust をインストールする

公式の rustup を使います。

- https://rustup.rs/

インストール後、ターミナル（Windows ではコマンドプロンプトや
PowerShell）で確認します。

```
cargo --version
```

バージョンが表示されれば OK です。表示されない場合は、ターミナルを
開き直してください（PATH の反映に再起動が必要なことがあります）。

## 手順 3: ソースコードを取得してビルドする

clone 先は、後で移動しない安定した場所（ホームディレクトリ配下など）
にしてください。ShogiHome はエンジンのファイルパスを参照するため、
登録後にフォルダを移動・削除すると対局できなくなります。

```
git clone https://github.com/oki2a24/shogi-ai-muse.git
cd shogi-ai-muse/rust
cargo build --release
```

このエンジンは外部クレートに依存しないため、ツールチェーンさえ
あればビルドできます。初回は数分かかることがあります。

ビルドが成功すると、エンジン本体が生成されます。

- macOS / Linux: `rust/target/release/shogi-ai-rs`
- Windows: `rust/target/release/shogi-ai-rs.exe`

同じフォルダに `train`、`gen`、`tune`、`relabel`、`nnue_eval`、
`evalprint` という実行ファイルも生成されますが、これらは開発用
ツールです。ShogiHome に登録するのは `shogi-ai-rs` だけです。

## 手順 4: エンジンの動作を確認する

エンジン本体を直接実行し、USI の挨拶ができるか確認します。

```
./target/release/shogi-ai-rs
```

起動したら、次の 2 行を 1 行ずつ入力してください。

```
usi
isready
```

次のように返れば正常です。

```
id name shogi-ai-rs
id author Muse
usiok
readyok
```

`quit` と入力すると終了します。

## 手順 5: ShogiHome に登録する

1. ShogiHome を起動します。
2. メニューから「エンジン設定」を開き、「追加」を押します。
3. ファイル選択画面で、手順 3 のエンジン本体
   （`shogi-ai-rs` / `shogi-ai-rs.exe`）を選びます。
4. 名前は自動で入ります（`shogi-ai-rs`）。分かりやすい名前に
   変えても構いません。
5. 一覧にエンジンが表示されれば登録完了です。

公式の登録手順（画面写真付き）はこちらです。

- https://github.com/sunfish-shogi/shogihome/wiki/エンジン登録手順

## 手順 6: 対局する

対局設定でプレイヤーにこのエンジンを選び、対局を開始します。

強さの調整は、持ち時間・秒読みの設定で行います。このエンジンは
秒読みの 80% を使って考えるため、秒読みを長くするほど強くなり、
短くすると弱くなります（例: 秒読み 1 秒 = 気軽な相手、秒読み
10 秒 = 本気の相手）。

## エンジンを更新するには

新しい版が出たら、clone したフォルダで次を実行するだけです。
エンジン本体のパスは変わらないため、ShogiHome への再登録は不要です。

```
git pull
cd rust
cargo build --release
```

## 注意点

- エンジン本体の隣（同じフォルダ）に `nnue_weights.json` という
  ファイルを置かないでください。実験用の評価関数に切り替わって
  しまいます（通常の clone では存在しないファイルです）。
- 序盤の定跡は最小限（矢倉と横歩取りの出だし）しか入っていません。
  序盤から自分で探索して指します。

## トラブルシューティング

| 症状 | 対処 |
|---|---|
| `cargo` が見つからない | ターミナルを開き直す。それでも駄目なら手順 2 の Rust インストールをやり直す |
| ビルドでエラーが出る | `rustc --version` が表示されるか確認する。古い場合は `rustup update` を実行する |
| ShogiHome でエンジンが応答しない | 手順 4 の確認をやり直す。登録したファイルが `train` など開発用ツールでないかも確認する |
| 登録したのに急に対局できなくなった | clone フォルダを移動・削除していないか確認する。した場合は元の場所に戻すか、再登録する |
| macOS でエンジンが開けない | ターミナルでエンジン本体に実行権限があるか確認する（`chmod +x target/release/shogi-ai-rs`） |
