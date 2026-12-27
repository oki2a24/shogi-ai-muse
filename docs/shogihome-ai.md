# ShogiHome への接続（AI 用）

この文書は、AI エージェントが人間の PC で将棋エンジン
「shogi-ai-muse」をビルドし、将棋 GUI「ShogiHome」に登録する
作業のためのものです。

- 前半: 人間が AI に渡すプロンプト（そのままコピー＆ペーストする）
- 後半: プロンプトを受け取った AI が従う作業手順と制約

## 人間が AI に入れるプロンプト

ターミナル操作ができる AI（Claude Code、Codex、Muse など）に、
次をそのまま貼り付けてください。

```text
あなたは私のPCで作業できるAIです。将棋エンジン「shogi-ai-muse」を
ビルドして、将棋GUI「ShogiHome」で対局できるようにしてください。

リポジトリ: https://github.com/oki2a24/shogi-ai-muse （公開リポジトリ）

手順:
1. git でリポジトリを clone してください。clone 先は私のホーム
   ディレクトリ配下の安定した場所（例: ~/shogi-ai-muse）にし、
   既にある場合は git pull で最新化してください。
2. Rust のツールチェーン（cargo コマンド）がない場合は、
   インストール方法（https://rustup.rs/）を提示して、私の承認を
   得てからインストールしてください。
3. rust/ ディレクトリで `cargo build --release` を実行して
   ください。
4. エンジン本体は rust/target/release/shogi-ai-rs（Windows では
   shogi-ai-rs.exe）です。同フォルダの train / gen / tune などは
   開発用ツールなので、エンジンとして扱わないでください。
5. エンジン本体を実行し、標準入力に「usi」を送ると
   「id name shogi-ai-rs」と「usiok」が返ること、「isready」で
   「readyok」が返ることを確認してください。
6. ShogiHome が未インストールなら、公式GitHub
   （sunfish-shogi/shogihome）の Releases から私のOS用の
   インストール方法を案内してください。
7. ShogiHome へのエンジン登録はGUI操作です。あなたがGUIを操作
   できる場合は登録まで行ってください。できない場合は、エンジン
   本体の絶対パスと登録のクリック手順（エンジン設定→追加→
   ファイル選択でエンジン本体を選ぶ）を私に提示し、私が登録を
   終えるまで待ってください。
8. 完了したら、エンジン本体の絶対パスと、手順5の確認結果を
   報告してください。

制約:
- エンジンのソースコードは改変しないでください。
- エンジン本体の隣に nnue_weights_lv7.json や nnue_weights_lv6.json
  というファイルを置かないでください（対応する段階の評価が NNUE
  に切り替わってしまいます。人間がその段階用に置くよう明示した
  場合を除きます）。
- 管理者権限が必要な操作やソフトウェアのインストールは、
  実行前に私の承認を得てください。
```

## AI の作業手順

プロンプトを受け取った AI は、次の順序で作業し、各チェック
ポイントで結果を確認してから次に進んでください。

### 1. 環境の確認

- OS（Windows / macOS / Linux）を判定する。以後のパス表記と
  エンジン本体のファイル名（Windows のみ `.exe`）が変わる。
- `git --version` と `cargo --version` の有無を確認する。
- ShogiHome のインストール有無を確認する（アプリ一覧や
  インストール先パスの存在で判定する。断定できない場合は
  人間に尋ねる）。

チェックポイント: OS、git、cargo、ShogiHome の有無が判明している。

### 2. ソースコードの取得

```
git clone https://github.com/oki2a24/shogi-ai-muse.git ~/shogi-ai-muse
```

既に clone 済みなら、そのフォルダで `git pull` する。
clone 先を登録後に移動すると ShogiHome から参照できなくなるため、
一時フォルダ（/tmp など）には置かない。

チェックポイント: `~/shogi-ai-muse/rust/Cargo.toml` が存在する。

### 3. Rust ツールチェーン（cargo がない場合のみ）

https://rustup.rs/ の公式手順でインストールする。これはソフト
ウェアのインストールに当たるため、実行前に人間の承認を得ること。
インストール後は新しいシェルで `cargo --version` を確認する。

チェックポイント: `cargo --version` がバージョンを表示する。

### 4. ビルド

```
cd ~/shogi-ai-muse/rust
cargo build --release
```

外部クレートに依存しないため、ツールチェーン以外に必要なものは
ない。初回は数分かかることがある。

チェックポイント: `target/release/shogi-ai-rs`（Windows は
`shogi-ai-rs.exe`）が存在し、実行可能である。

### 5. USI ハンドシェイクの検証

エンジン本体を起動し、標準入力からコマンドを送って応答を確認する。

入力:

```
usi
isready
quit
```

期待する出力:

```
id name shogi-ai-rs
id author Muse
usiok
readyok
```

`usiok` と `readyok` の両方を確認できるまで、完了とは報告しない。
同フォルダの `train`、`gen`、`tune`、`relabel`、`nnue_eval`、
`evalprint` は開発用ツールであり、USI エンジンではない。

チェックポイント: `usiok` と `readyok` を受信した。

### 6. ShogiHome への登録

登録は ShogiHome の GUI 操作であり、プログラムから設定を書き換える
公式な方法はない。AI の能力に応じて分岐する。

- GUI 操作（コンピュータ操作）ができる AI: ShogiHome を起動し、
  「エンジン設定」→「追加」→ファイル選択でエンジン本体の絶対パス
  を選び、エンジン一覧に `shogi-ai-rs` が表示されることを確認する。
  公式手順: https://github.com/sunfish-shogi/shogihome/wiki/エンジン登録手順
- GUI 操作ができない AI: エンジン本体の絶対パスと上記のクリック
  手順を人間に提示し、人間が登録を終えたことを報告するまで待つ。
  登録できたかどうかを推測で「完了」と報告しない。

ShogiHome 自体が未インストールの場合は、公式 Releases
（https://github.com/sunfish-shogi/shogihome/releases）から
対象 OS 用のインストールを案内する。インストールの実行は
人間の承認を得てから行う。

チェックポイント: ShogiHome のエンジン一覧にこのエンジンが
表示されている（人間からの報告を含む）。

### 7. 完了報告

次を含めて報告する。

- エンジン本体の絶対パス
- 手順 5 のハンドシェイク確認結果（usiok / readyok の受信有無）
- ShogiHome への登録状態（AI が登録した / 人間が登録した）
- 対局時の強さ調整は ShogiHome 側の秒読み設定で行うこと
  （このエンジンは秒読みの 80% を使って考える。長くするほど強い）

## 制約（AI が守ること）

- エンジンのソースコードを改変しない。ビルドと登録だけを行う。
- エンジン本体の隣（`target/release/` 内）に `nnue_weights_lv7.json`
  や `nnue_weights_lv6.json` を置かない。置くと対応する段階の評価が
  NNUE に切り替わり、重みの内容次第で測定済みの構成と違う強さに
  なる。ただし人間がその段階（量子化 NNUE）を使うために
  `weights/` の重みのコピーを置くよう明示した場合は、その限りでは
  ない。
- 登録対象は `shogi-ai-rs`（Windows は `shogi-ai-rs.exe`）のみ。
  開発用ツールをエンジンとして登録しない。
- 管理者権限が必要な操作、ソフトウェアのインストールは、
  実行前に人間の承認を得る。
- 成功の判定は推測でなく観測可能な結果（ハンドシェイクの応答、
  エンジン一覧への表示）で行う。

## 補足: Difficulty オプション

このエンジンは USI オプション `Difficulty`（combo 型、既定は
`Lv24`、現在の最強）を持ち、ShogiHome のエンジン設定で強さの段階を選べます。

- 値: `Lv1`〜`Lv24`。数字が大きいほど強く、`Lv24` が現在の最強構成（Round 58で採用、Lv23と同じ探索構成で
  quiet Q1選別＋λ=1/6再学習の新しい重み）、`Lv23` がLv24採用前の最強構成（Round 57で採用、履歴キー分離とTT保存深さ整合化の束ね、
  重みはLv22のコピー）、`Lv22` がLv23採用前の最強構成（Round 55で採用、
  NNUE分布更新の新しい重み）、
  `Lv21` がLv22採用前の最強構成（Round 51で採用、静止探索TT＋
  SEE≤-200の非王手取る手の省略）、`Lv20` がLv21採用前の最強構成
  （Round 50で採用、LMP追加）、
  `Lv19` がLv20採用前の
  最強構成、`Lv18` がLv19採用前の最強構成、`Lv1` が
  剪定のない初期構成です（段階は開発の強化履歴に対応します）。
- `Lv24`・`Lv23`・`Lv22`・`Lv21`・`Lv20`・`Lv19`・`Lv18`・`Lv17`・`Lv16`・`Lv15`・`Lv14`・`Lv13`・`Lv12`・`Lv11`・`Lv10`・`Lv9`・`Lv8`・`Lv7`・`Lv6` は量子化NNUE評価です。それぞれエンジン本体の
  隣に専用の重みファイル（`nnue_weights_lv24.json` /
  `nnue_weights_lv23.json` /
  `nnue_weights_lv22.json` /
  `nnue_weights_lv21.json` /
  `nnue_weights_lv20.json` /
  `nnue_weights_lv19.json` /
  `nnue_weights_lv18.json` /
  `nnue_weights_lv17.json` /
  `nnue_weights_lv16.json` /
  `nnue_weights_lv15.json` /
  `nnue_weights_lv14.json` /
  `nnue_weights_lv13.json` /
  `nnue_weights_lv12.json` /
  `nnue_weights_lv11.json` /
  `nnue_weights_lv10.json` / `nnue_weights_lv9.json` / `nnue_weights_lv8.json` /
  `nnue_weights_lv7.json` / `nnue_weights_lv6.json`、リポジトリの
  `weights/` のコピー）が
  ある場合にのみ有効で、ない場合は `Lv5` と同じ挙動になります。
  `Lv1`〜`Lv5` は重みファイルがあっても手作り評価のままです
  （評価器は段階で決まります。計測用の上書きは環境変数
  `SHOGI_NNUE_MODE=quant|f32|off`）。
- 設定方法: `setoption name Difficulty value Lv3` のように送ります。
- エンジンは `usinewgame` を受けても段階を保持します。再送は
  不要です。
- 人間から段階の指定がない場合は、既定の `Lv24`（現在の最強）のままで構いません。

## トラブルシューティング（AI 向け）

| 症状 | 切り分けと対処 |
|---|---|
| `cargo` が見つからない | シェルを開き直して PATH を再読み込みする。それでも駄目なら手順 3 に戻る |
| ビルドが途中で失敗する | エラー全文を読み、`rustc --version` を確認する。古いツールチェーンは `rustup update` で更新する |
| エンジンが `usi` に応答しない | 実行したファイルが `shogi-ai-rs` 本体か確認する。実行権限（macOS / Linux では `chmod +x`）も確認する |
| macOS で「開けない」と言われる | ダウンロードしたアプリ（ShogiHome）側の Gatekeeper の場合は右クリック→「開く」。ローカルでビルドしたエンジン本体は通常対象にならない |
| 登録後に ShogiHome からエンジンが見えない | clone フォルダが移動・削除されていないか確認する。絶対パスが変わっていたら再登録する |
| パスに空白や日本語が含まれる | clone 先を英数字だけのパス（例: `~/shogi-ai-muse`）に変えて、ビルドからやり直す |
