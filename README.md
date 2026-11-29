# shogi-ai

将棋AIエンジン。USIプロトコルに対応し、将棋GUI（将棋所・ShogiGUIなど）から利用できることを目標に開発する。

## ShogiHome で遊ぶ（Rust 版が主力）

現在いちばん強いのは Rust 版（`rust/`）です。自分の PC でビルドして
ShogiHome で対局する手順を、対象別に用意しています。

- 人間用: `docs/shogihome-human.md` — ビルドから ShogiHome への
  エンジン登録、対局、更新、トラブルシューティングまで
- AI 用: `docs/shogihome-ai.md` — AI エージェントに作業させるための
  コピー＆ペースト用プロンプトと、AI が従う作業手順・制約

## 構成

- `shogi_ai/board.py` — 盤面表現、SFENの読み書き、合法手生成
- `shogi_ai/evaluate.py` — 静的評価関数
- `shogi_ai/search.py` — 探索（αβ探索、静止探索、置換表）
- `shogi_ai/usi.py` — USIプロトコルの入出力と対局ループ
- `tests/` — ユニットテスト

## 使い方（USIエンジンとして）

```
python3 -m shogi_ai.usi
```

将棋GUI（将棋所・ShogiGUIなど）のエンジン登録で上記コマンドを指定すると
対局できる。対応コマンドは usi / isready / usinewgame / position / go /
quit で、go では depth・nodes・movetime・秒読み・持ち時間に対応する。
探索は同期実行のため、探索中の stop には対応しない。
序盤は小さな定跡データ（矢倉と横歩取りの出だし）を参照し、
定跡にない局面から探索に切り替える。

## テストの実行

```
python3 -m unittest discover -s tests -v
```

外部ライブラリには依存しない（Python標準ライブラリのみ）。

## 開発の原則

ユーザーの開発原則（`~/workspace/user/development-principles.md`）に従う。
docstringとテストの `why:` コメントは日本語で記述し、コミットは関心ごと単位で
Conventional Commits形式とする。
