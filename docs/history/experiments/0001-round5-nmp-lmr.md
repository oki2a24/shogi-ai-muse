---
id: EXP-0001
type: experiment
status: kept
date: 2026-11-28
tags: [search, nmp, lmr]
keywords: [null-move-pruning, late-move-reductions, nnue]
components: [rust/src/search.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [ADR-0004]
revisit_when: "探索の前提（評価関数の速度など）が大きく変わったとき"
---

# EXP-0001: ラウンド5 — NMP と LMR の採用

## TL;DR

Null Move Pruning（f722adc）と Late Move Reductions（9f920d9）を
採用。中盤の固定 depth 9 探索が 44.4 秒→0.78 秒（約 57 倍）に
なり、300ms 対局でも 15–5 で勝った。同ラウンドの NNUE 再学習は
0–20 で却下。

## 背景と問題

Rust 移植直後の探索は剪定が弱く、固定深さの探索に時間が
かかりすぎて、強さの計測自体が回らなかった。

## 判断の材料／実験の設計

- 仮説： 定石的な剪定（NMP、LMR）は将棋でも木を大きく削り、
  同じ時間でより深く読めるようになる。
- 計測： ベンチ局面（中盤 SFEN）の固定深さ時間と、現行構成との
  300ms/手・20 局。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| NMP + LMR | 中盤 depth 9 の時間 | 44.23 秒 → 0.78 秒（最善手は同一） | コミット f722adc、9f920d9 |
| NMP + LMR | 300ms 対局 20 局 | 15–5 で勝ち | 対局計測 |
| NNUE 再学習 | 相関 0.929、採用対局 | 0–20 で負け | 未採用（重みは git 管理外） |

## 決定

NMP と LMR を採用する。NNUE は採用しない。

## 帰結

- 良い点： 以後の全ラウンドの計測が現実的な時間で回るように
  なった。Difficulty の Lv2（+NMP）、Lv3（+LMR）の基礎。
- 悪い点： 特になし。
- 中立： NNUE の初敗北。原因の切り分けはラウンド 11 以降。

## 再検討の条件

探索の前提が大きく変わったとき。

## リンク

- コミット： f722adc、9f920d9
