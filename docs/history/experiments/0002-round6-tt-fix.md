---
id: EXP-0002
type: experiment
status: kept
date: 2026-11-29
tags: [search, tt]
keywords: [transposition-table, mate-score, futility-pruning, evaluation-package]
components: [rust/src/search.rs, rust/src/evaluate.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [ADR-0003, LES-0003]
revisit_when: "置換表の実装を作り直したとき"
---

# EXP-0002: ラウンド6 — TT の詰みスコア正規化の修正を採用、評価パッケージと futility は却下

## TL;DR

置換表に保存する詰みスコアの正規化の不具合を直す修正
（1a195d6）だけを採用。評価関数のパッケージ変更と futility
pruning は対局で勝てず却下。このラウンドの教訓から、採用判定は
2 段階ゲートになった（ADR-0003）。

## 背景と問題

詰みスコアは「あと何手で詰むか」を含むため、探索深さに依存する。
置換表を経由すると深さの異なる局面間でスコアがずれ、誤った
枝刈りの原因になっていた。

## 判断の材料／実験の設計

- 固定ノード（60k、20 局）で選別し、通過したら 300ms/手・
  20 局で最終判断する運用をこのラウンドから採用。
- 理由： 固定ノードで勝っても、速度低下があると制限時間では
  負けうることがこのラウンドで判明したため。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| TT 詰みスコア正規化の修正 | 対局判定 | 採用 | コミット 1a195d6 |
| 評価パッケージ | 対局判定 | 却下（巻き戻し） | 開発記録 |
| futility pruning | 対局判定 | 却下（巻き戻し） | 開発記録 |

## 決定

TT 修正を採用する。他の 2 件は巻き戻す。

## 帰結

- 良い点： 詰み絡みの誤判定が減った。判定方法（2 段階ゲート）が
  確立した。
- 悪い点： 特になし。
- 中立： このラウンドでミューテーションテストを導入した
  （LES-0003）。

## 再検討の条件

置換表の実装を作り直したとき。

## リンク

- コミット： 1a195d6
