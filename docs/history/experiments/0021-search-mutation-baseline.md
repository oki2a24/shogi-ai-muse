---
id: EXP-0021
type: experiment
status: kept
date: 2026-12-05
tags: [testing, mutation]
keywords: [ミューテーションテスト, search.rs, 検出漏れ, ベースライン]
components: [rust/src/search.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [EXP-0013, EXP-0014]
revisit_when: "search.rs を変更する強さラウンドのとき"
---

# EXP-0021: search.rs ミューテーション再測定 — 検出漏れ 184/510、新規コードの弱点をテスト追加で補強

## TL;DR

2026-12-05 の整理作業（段階表の再構成、info 行、読み筋抽出）で
search.rs が変わったため、cargo-mutants 27.1.0 で再測定した。
ミュータント 510 個中、検出 281、**検出漏れ 184（36%）**、
タイムアウト 39（実質検出）、ビルド不可 6。前回ベースライン
175/465（38%）と漏れ率はほぼ同水準で、母集団が増えた中でも
悪化していない。

## 関数別の検出漏れ

| 関数 | 漏れ/総数 |
|---|---|
| negamax | 102/164 |
| quiescence | 25/44 |
| ordered_moves | 19/48 |
| search_root | 11/31 |
| extract_pv | 8/10 |
| search_bestmove_with_info | 4/9 |
| check_limit | 3/5 |
| pv_move_plausible | 0/13 |
| tt_store_value / tt_probe_value | 0/15 ずつ |
| difficulty_level | 0/2 |

探索本体（negamax 等）の漏れは、変異が強さの微妙な変化に
留まりユニットテストで捉えにくい既知の性質による。
一方 extract_pv は同日追加したコードで、読み筋の先頭しか
検証していなかった。

## 対応

安く足せるテストを4件追加した。

- 読み筋が置換表を辿って複数手続き、各手が合法であること
- 合法手なし局面が -MATE_SCORE を返すこと
- 十分な時間制限で深さに到達すること（締切計算の符号）
- ノード制限が到達前に探索を止めないこと

追加後の再測定は行っていない（次回ラウンドで測る）。

## 運用メモ

VM 再起動が2回あり、単一実行は中断した。行範囲で分割し、
完了済みシャードをスキップして再開する方式で全510個を
カバーした（名前で重複排除し、網羅を機械的に検証）。
長時間のミューテーションテストは最初から分割するのがよい。
