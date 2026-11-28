# shogi-ai

将棋AIエンジン。USIプロトコルに対応し、将棋GUI（将棋所・ShogiGUIなど）から利用できることを目標に開発する。

## 構成

- `shogi_ai/board.py` — 盤面表現、SFENの読み書き、合法手生成
- `shogi_ai/evaluate.py` — 静的評価関数
- `shogi_ai/search.py` — 探索（αβ探索、静止探索、置換表）
- `shogi_ai/usi.py` — USIプロトコルの入出力と対局ループ
- `tests/` — ユニットテスト

## テストの実行

```
python3 -m unittest discover -s tests -v
```

外部ライブラリには依存しない（Python標準ライブラリのみ）。

## 開発の原則

ユーザーの開発原則（`~/workspace/user/development-principles.md`）に従う。
docstringとテストの `why:` コメントは日本語で記述し、コミットは関心ごと単位で
Conventional Commits形式とする。
