---
id: EXP-0057
type: experiment
status: in-progress
date: 2026-12-20
tags: [search, sprt, revalidation]
keywords: [群再検証, Lv18対Lv15, 小さい採用群]
components: [rust/src/search.rs, tools/match_sprt.py]
confidence: medium
deciders: [oki2a24, Muse]
supersedes: null
superseded_by: null
related: [EXP-0053, EXP-0054, EXP-0056]
revisit_when: "群再検証の結果確定時"
---

# EXP-0057: 群再検証（Lv18対Lv15）

## 事前宣言（2026-12-20、測定開始前）

小さい採用群はLv15起点で3件に達した（EXP-0053候補EでLv16、
EXP-0054候補1でLv17、EXP-0056 V9でLv18）。ADR-0017の群再検証が
発動するため、群全体を適用前ベースラインに対して大きい試みの
基準で再検証する。

### 判定条件

- 対象: Lv18（群全体＝静止探索入口の駒打ち詰み1手検出＋
  盤上駒詰み1手検出＋V9緩和）対Lv15構成。
- 現在のLv15構成は高速化済みコードでLv15設定を動かしたもので
  あり、歴史上のLv15バイナリそのものではない。両者に同じく
  効くため公平性は保たれるが、ここに明記する。ルール盲点解消
  （連続王手千日手・入玉宣言、EXP-0056）は両構成に同じく効く。
- 選別: 固定60kノード、20局、序盤プール1,024局面。
  勝ち越しまたは互角で通過、はっきり負けたら却下扱いとして
  本判定へ進まず報告する。
- 本判定: 300ms/手、SPRT H0: 0／H1: +35 Elo、α=β=0.05、
  境界±2.944、上限1,000局、序盤プール1,024局面
  （tools/match_sprt.py --preset large）。
- 結果の扱い: H1なら群確定・ベースラインをLv18へ前進。
  UNDECIDEDなら群保持・ベースライン据え置き（Lv15）。
  H0なら群を巻き戻す（巻き戻し実施は結果報告後にユーザー判断。
  追加済みのDifficultyレベルは履歴として表に残す）。
- 実行場所: 300ms時間条件のためMac museアカウントのherdr
  セッションで逐次実行する（並列化なし、1プロセス）。
  kanameマージン300対局判定は本再検証の終了まで開始しない
  （CPU競合で時間条件を歪めないため）。Lishogiボットに触れない。
  状態は `~/workspace/diag/round46/STATE.md` に残し、状態ファイル
  から再開可能にする。
