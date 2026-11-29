---
id: EXP-0004
type: experiment
status: kept
date: 2026-11-29
tags: [search, see, ordering]
keywords: [static-exchange-evaluation, move-ordering, qsearch-pruning, late-move-pruning]
components: [rust/src/search.rs, rust/src/board.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [ADR-0004]
revisit_when: "指し手順序付けの前提が変わる変更を入れるとき"
---

# EXP-0004: ラウンド8 — SEE による順序付けと負 SEE の降格を採用

## TL;DR

SEE（静的駒交換評価）による取る手の順序付け（09d4404）と、
SEE が負の取る手を killer や静かな手より後ろへ降格する変更
（21d51c6）を採用。ラウンド 7 の最終構成との対局は 14–6。
これが現在の最強構成の到達点である。一方、SEE による
静止探索の枝刈りと late move pruning は却下した。

## 背景と問題

取る手の順序付けは MVV-LVA（取られる駒の価値−取る駒の価値）
だけで、損な交換と得な交換を区別できていなかった。

## 判断の材料／実験の設計

- 盤面に attackers_to（あるマスを利かせている駒の列挙）を
  実装し（0bd8625）、SEE を計算できるようにした。
- 判定は ADR-0003 の 2 段階ゲート。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| SEE 順序付け | 固定ノード 20 局 | 11–9 で勝ち | コミット 09d4404 |
| SEE 順序付け | 300ms 対局 | 12–6、2 分け | 同上 |
| 負 SEE の降格 | 固定ノード／300ms | 13–7／11–9 で勝ち | コミット 21d51c6 |
| ラウンド8 最終 vs ラウンド7 最終 | 300ms 対局 | 14–6 | 開発記録 |
| SEE による静止探索の枝刈り | 対局判定 | 却下 | 開発記録 |
| late move pruning | 対局判定 | 却下 | 開発記録 |

## 決定

SEE 順序付けと負 SEE の降格を採用する。Difficulty では Lv4 が
SEE 順序付けまで、Lv5 が降格を含む現行構成に対応する。

## 帰結

- 良い点： 駒の取り合いの読みが効率化され、現在の最強構成の
  中核になった。
- 悪い点： 特になし。
- 中立： 以後のラウンド 9〜15 は、この構成を上回れていない。

## 再検討の条件

指し手順序付けの前提が変わる変更を入れるとき。

## リンク

- コミット： 0bd8625、09d4404、21d51c6
