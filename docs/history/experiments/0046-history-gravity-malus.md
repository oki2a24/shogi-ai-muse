---
id: EXP-0046
type: experiment
status: rejected
date: 2026-12-15
tags: [search, ordering, sprt]
keywords: [history heuristic, gravity, malus, 小さい改良, ADR-0017]
components: [rust/src/search.rs]
confidence: high
deciders: [oki2a24, Muse]
supersedes: null
superseded_by: null
related: [EXP-0045]
revisit_when: "history系の別軸（continuation history等）を小さい改良段で測るとき、本結果（+5 Elo級・上限未達）を比較材料にする"
---

# EXP-0046: ラウンド37 history減衰＋malus（小さい改良段2件目）→ 棄却

## TL;DR

history heuristicのgravity型減衰更新と、先に試した静かな手への
malusをADR-0017「小さい改良」段で判定した。一次判定（固定60k）は
上限3,000局でUNDECIDED（1,492勝56分1,452敗、LLR -1.088、
推定+5 Elo）となり棄却した。最強はLv14のまま。小さい採用群は
1件のまま（2件目にはならなかった）。

## 背景と問題

現行のhistoryは減衰・上限なく単調増加し、古い成功が手順序付けに
残り続ける欠落があった。EXP-0005でmalusはH1=+35の物差しで棄却
済みだが、+15級の効果は未測定だった。

## 判断の材料／実験の設計

- 仮説（事前宣言）: gravity型の飽和更新（h += bonus - h*|bonus|/16384、
  bonus=深さ²）と、βカット前に試した静かな手への同量malusで、
  固定ノード条件で+15 Elo級の改善が測れる。単一構成、パラメータ
  釣りなし。
- 変更: SearchConfigに use_history_gravity_malus フラグ（BASE=false、
  既存Lv1〜14不変）。候補はLv15行（探索=Lv14構成+フラグ、重みは
  Lv14重みのコピー nnue_weights_lv15.json）。
- 判定区分: 小さい改良（結果を見る前に宣言）。選別60k×20 →
  一次 small-primary（固定60k、H0=0/H1=+15、α=β=0.05、上限3,000）→
  通過時 二次 small-secondary（300ms非劣性）。相手Lv14、ペア序盤。
- TDD（レッド確認後に実装）、make check通過。ミューテーションテスト
  （search.rs差分）初回29件中20 caught / 9 missed（履歴更新の配線）、
  切り出し＋直接テスト追加後28件中26 caught / 2 missed（malus記録
  条件）、さらに切り出し＋直接テストを追加した。重み読み込み確認:
  初期局面eval Lv14=-30 / Lv15=-30 / Lv5=0。

## 並行作業（ビット正確な速度底上げ）

判定対象と分離して、繰り返し判定の走査削減（全履歴走査から
2手刻みの後方走査＋早期終了）を試した。固定200kノード×10序盤で
info行（time除く）とbestmoveが完全一致しビット正確を確認したが、
実測速度は39.42s→40.16s（30探索）、長履歴条件でも改善が測れ
なかったため、採用手順（全体で改善が測れなければ採用しない、
EXP-0038前例）に従い不採用とし、差分は破棄した。判定条件には
影響していない。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| 選別 | 固定60k×20局 | 9勝0分11敗（決定的負けでなく通過） | round37/screening.jsonl |
| 一次判定 | small-primary | 上限3,000局でUNDECIDED、1,492勝56分1,452敗、LLR -1.088、推定+5 Elo（95%CI -8〜+17） | round37/primary.jsonl |
| 平均深さ（一次） | 固定60k | 候補3.24 対 Lv14 3.22 | primary-info.jsonl |

VM再起動による中断は一次判定で4回（186/855/1,340/2,030局時点。
ほかに2,702局時点でも1回）。いずれもstateから再開し喪失なし。

## 決定

棄却する。候補行・フラグ・重みファイルは差し戻し（コミット
3c1b86d）、最強はLv14のまま。二次判定は実施しない。

## 帰結

- 良い点: +15級の物差しでもhistory減衰＋malusは上限未達と分かり、
  EXP-0005の棄却が小さい改良段でも追認された。勝ち越し
  （1,492対1,452）でも証拠線に届かなければ採用しない、という
  判定の規律がそのまま働いた。
- 悪い点: 一次判定に上限3,000局（約10時間）を要し、判定コストは
  ラウンド36より大きい。効果の点推定+5 Eloはゼロと区別できない。
- 中立: 小さい採用群は1件（Lv14）のまま。群再検証は3件到達時。

## 再検討の条件

history系の別軸（continuation history等）を小さい改良段で測るとき、
本結果を比較材料にする。同じ構成の再判定はしない。

## リンク

- ADR-0017、docs/adoption-procedure.md
- 実装コミット 7b13890、差し戻しコミット 3c1b86d
