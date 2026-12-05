---
id: LES-0007
type: lesson
status: active
date: 2026-12-05
tags: [difficulty, evaluation, usability]
keywords: [評価器選択, 重みファイル, 過去の強さの再現]
components: [rust/src/main.rs]
confidence: high
deciders: [oki2a24, Muse]
supersedes: null
superseded_by: null
related: [EXP-0020]
revisit_when: "Difficulty に新しい段階を追加するとき"
---

# LES-0007: 評価器の選択は段階で決める — 重みファイルの有無で下位段階の強さを変えない

## TL;DR

EXP-0020 で Lv6（量子化 NNUE）を追加した際、重み
ファイルがあると Lv1〜Lv5 まで NNUE 評価（f32）に
切り替わる実装になっていた。過去の強さを再現するには
ファイルを移動する必要があり、Difficulty の目的
（過去の強さをいつでも選べること）に反する。評価器の
選択を段階で決まる形に直した：最終段階だけが量子化
NNUE、それ以外は重みがあっても手作り評価。

## 経緯

- Lv6 追加時（EXP-0020）の実装は「重みが読み込めれば
  NNUE 評価器を設定し、量子化するかどうかだけを段階で
  決める」形だった。これは NNUE が未採用だった時代の
  「重みを置けば実験できる」運用の名残である。
- ユーザーが「Lv1 で対局したい場合は JSON ファイルを
  移動し、Lv6 では戻す手間が必要か」と指摘し、設計の
  欠陥として確定した。

## 決めた規則

- 既定では、最終段階のみ量子化 NNUE（重みがある場合。
  なければ手作り評価）、それ以外の段階は重みがあっても
  手作り評価。重みファイルは置きっぱなしでよい。
- 計測用の上書きは環境変数 `SHOGI_NNUE_MODE=quant|f32|off`
  で行い、段階によらず強制できる。旧指定
  `SHOGI_NNUE_QUANT=1` は quant の別名として残す
  （計測用ラッパが使っているため）。
- 新しい段階を追加するときは、その段階の評価器が
  段階だけで決まることを確認する。ファイルの有無や
  起動方法で過去段階の強さが変わってはならない。
