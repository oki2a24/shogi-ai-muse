---
id: EXP-0005
type: experiment
status: discarded
date: 2026-11-29
tags: [search]
keywords: [countermove, history-malus, razoring, singular-extensions, continuation-history, killer]
components: [rust/src/search.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [EXP-0004]
revisit_when: "評価関数や規模が変わり、探索の前提が動いたとき"
---

# EXP-0005: ラウンド9〜10 — 探索の小改良 7 件が連続で却下

## TL;DR

countermove 順序付け、killer の LMR 免除、history malus、
razoring、LMR の式の変更、singular extensions、continuation
history の 7 件を順に試し、すべて却下した。ラウンド 8 の構成は、
この規模での探索の小改良については局所最適にあると判断した。

## 背景と問題

ラウンド 8 の到達点から、定石的な探索の小改良をひとつずつ
積み増せるかを検証した。

## 判断の材料／実験の設計

- 各変更は単独で実装し、ADR-0003 の 2 段階ゲートで判定。
  却下したら巻き戻してから次に進む。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| countermove 順序付け | 対局 | 7–13 で負け | 開発記録 |
| killer の LMR 免除 | 対局 | 8–11、1 分け | 開発記録 |
| history malus | 対局 | 10–10（引き分け扱いで不採用） | 開発記録 |
| razoring | 検証 | 平手初期局面のパリティが崩れ却下 | 開発記録 |
| LMR の式の変更 | 対局 | 10–10（不採用） | 開発記録 |
| singular extensions | 対局 | 8–11、1 分け | 開発記録 |
| continuation history | 対局 | 8–12 で負け | 開発記録 |

## 決定

7 件すべて採用しない。

## 帰結

- 良い点： 「この方向の小改良は打ち止め」という判断の根拠が
  実測で揃った。以後のラウンドは NNUE と評価関数の基盤に
  向かった。
- 悪い点： 7 件分の実装と計測のコストがかかった。
- 中立： 10–10 の 2 件は「差なし」であって「悪化」ではない。
  判定粒度（20 局）の限界でもある。

## 再検討の条件

評価関数や規模が変わり、探索の前提が動いたときは、同じ変更でも
結論が変わりうる。

## リンク

- EXP-0004（到達点の構成）
