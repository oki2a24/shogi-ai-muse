# shogi-ai

将棋AIエンジン。USIプロトコルに対応し、将棋GUI（ShogiHomeなど）から
利用できる。すべて自前実装で、既存の将棋ライブラリや他のエンジンの
コードは使わない。教師データも自己対局と自前エンジンの探索ラベル
のみを使う。

## ShogiHome で遊ぶ（Rust 版が主力）

現在いちばん強いのは Rust 版（`rust/`）です。自分の PC でビルドして
ShogiHome で対局する手順を、対象別に用意しています。

- 人間用: `docs/shogihome-human.md` — ビルドから ShogiHome への
  エンジン登録、対局、更新、トラブルシューティングまで
- AI 用: `docs/shogihome-ai.md` — AI エージェントに作業させるための
  コピー＆ペースト用プロンプトと、AI が従う作業手順・制約

## 強さの段階（Difficulty）

USI オプション `Difficulty` で Lv1〜Lv11 を選べます。段階は開発の
強化履歴に1つずつ対応し、過去の強さをそのまま再現します。既定は
最強の Lv11（量子化NNUE評価、第1層の幅256）です。

Lv11・Lv10・Lv9・Lv8・Lv7・Lv6 で学習型評価を使うには、それぞれの重みファイル
`weights/nnue_weights_lv11.json` / `weights/nnue_weights_lv10.json` /
`weights/nnue_weights_lv9.json` /
`weights/nnue_weights_lv8.json` /
`weights/nnue_weights_lv7.json` / `weights/nnue_weights_lv6.json`
をエンジン本体の隣に同じ名前でコピーしてください。重みファイルが
ない場合は Lv5 と同じ挙動になります。Lv1〜Lv5 は手作り評価で、
重みファイルがあっても影響を受けません。

## 構成

- `rust/` — 主力。USIエンジン本体と、学習・データ生成ツール
  （`rust/src/bin/`）。標準ライブラリのみで、外部クレートは使わない
- `weights/` — 採用されたNNUE重み（段階別ファイル名
  `nnue_weights_lv<N>.json`）
- `docs/history/` — 判断・試行・教訓の記録。索引は
  `docs/history/README.md`
- `tools/match_usi.py` — USIエンジン同士の対局計測
- `shogi_ai/`（Python版）と `cpp/`（C++版）— 起源と検証用参照。
  **凍結済み**で、Rust版との同等性は期待しない（Difficulty や
  量子化NNUEなどは未対応）

## ビルドと実行

```
cd rust && cargo build --release
./target/release/shogi-ai-rs
```

対応コマンドは usi / isready / usinewgame / setoption / position /
go / quit で、go では depth・nodes・movetime・秒読み・持ち時間に
対応する。探索は同期実行のため、探索中の stop には対応しない。
序盤は小さな定跡データ（矢倉と横歩取りの出だし）を参照し、
定跡にない局面から探索に切り替える。

## テストの実行

```
make check
```

整形（rustfmt）・静的解析（clippy）・全テストを実行する。
凍結済み Python 版のテストは
`python3 -m unittest discover -s tests` で確認できる。

## 開発の原則

ユーザーの開発原則（`~/workspace/user/development-principles.md`）に従う。
docstringとテストの `why:` コメントは日本語で記述し、コミットは関心ごと単位で
Conventional Commits形式とする。
