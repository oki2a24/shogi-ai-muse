---
id: EXP-0003
type: experiment
status: discarded
date: 2026-11-29
tags: [evaluation, texel, nnue]
keywords: [aspiration-windows, tuned-weights, retraining]
components: [rust/src/evaluate.rs, rust/src/nnue.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [LES-0002]
revisit_when: "評価関数の表現力を上げる別アプローチを試すとき"
---

# EXP-0003: ラウンド7 — 重み調整・aspiration・NNUE 再学習をすべて却下

## TL;DR

評価関数のリファクタリング（83aec6a）と調整ツール（6e44458）は
基盤として残したが、Texel 調整した重み、aspiration windows、
NNUE 再学習（相関 0.900）は対局で勝てず、すべて却下した。

## 背景と問題

手作業で決めた評価の重みは、これまで計測による最適化を
されていなかった。大規模な自己対局データ（2,000 局＋派生
データ）を作り、重みの系統的な最適化と NNUE の再学習を試した。

## 判断の材料／実験の設計

- 仮説： データに合わせて重みを調整すれば、静的指標の改善が
  そのまま対局の強さになる。
- 判定は ADR-0003 の 2 段階ゲート。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| Texel 調整した重み | 対局判定 | 却下 | 開発記録 |
| aspiration windows | 対局判定 | 却下 | 開発記録 |
| NNUE 再学習 | 相関 0.900、採用対局 | 0–20 で負け | 未採用（重みは git 管理外） |

## 決定

いずれも採用しない。リファクタリングと調整ツールだけが残った。

## 帰結

- 良い点： 「静的指標の改善は対局の強さを保証しない」という
  証拠がまたひとつ積まれた（LES-0002）。
- 悪い点： 大規模データ生成のコストが回収できなかった。
- 中立： 調整ツールはラウンド 14 の PST 調整でも使われた。

## 再検討の条件

評価関数の表現力を上げる別アプローチを試すとき。

## リンク

- コミット： 83aec6a（評価のリファクタリング）、6e44458（調整ツール）
