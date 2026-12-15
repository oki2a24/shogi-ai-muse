---
id: EXP-0047
type: experiment
status: rejected
date: 2026-12-15
tags: [search, ordering, sprt, mate]
keywords: [continuation history, df-pn, 小さい改良, ADR-0017]
components: [rust/src/search.rs, rust/src/mate.rs]
confidence: high
deciders: [oki2a24, Muse]
supersedes: null
superseded_by: null
related: [EXP-0045, EXP-0046]
revisit_when: "continuation historyの索引・更新量・malus併用など別構成を測るとき、本結果（+1 Elo級・上限未達）を比較材料にする"
---

# EXP-0047: ラウンド38 continuation history（小さい改良段2件目）＋df-pn並行 → 棄却

## TL;DR

直前の手との組み合わせで静かな手の良さを覚えるcontinuation
historyをADR-0017「小さい改良」段で判定した。一次判定（固定60k）は
上限3,000局でUNDECIDED（1,482勝42分1,476敗、LLR -2.572、
推定+1 Elo）となり棄却した。最強はLv14のまま。小さい採用群は
1件のまま（2件目にはならなかった）。並行実装したdf-pn詰み探索は
解析専用道具として採用し、対局探索と強さ判定には混ぜていない。

## 背景と問題

EXP-0046でhistory減衰＋malusは+5 Elo級・上限未達だった。
continuation historyはEXP-0005でH1=+35の物差しでは棄却済みだが、
+15級の効果は未測定だった。直前手で条件付けることで、単独history
では捉えられない応手の型を手順序付けに使えるかが仮説である。

## 判断の材料／実験の設計

- 仮説（事前宣言）: 直前手キー×候補手キーで条件付けた履歴を
  静かな手の順序付けへ加えると、固定ノード条件で+15 Elo級の
  改善が測れる。単一構成、パラメータ釣りなし。
- 索引: 着手後の駒種（成り後を含む14種）×行き先81マス=1,134キー。
  打ち駒は打つ駒種×打つマスで同じ索引に入れる。取る手は直前手
  キーにはなるが、得点加算と更新は静かな手（打ち駒を含む）だけ。
  βカット時は既存historyとcontinuation表へ同じ深さ²を加える。
  malusと減衰はEXP-0046との分離のため入れない。
- 変更: SearchConfigに use_continuation_history フラグ
  （BASE=false、既存Lv1〜14不変）。候補はLv15行（探索=Lv14構成+
  フラグ、重みはLv14重みのコピー nnue_weights_lv15.json）。
- 判定区分: 小さい改良（結果を見る前に宣言）。選別60k×20 →
  一次 small-primary（固定60k、H0=0/H1=+15、α=β=0.05、上限3,000）→
  通過時 二次 small-secondary（300ms非劣性）。相手Lv14、ペア序盤。
- TDD（レッド確認後に実装）、make check通過。ミューテーション
  テスト（search.rs差分154件）は、全searchテストで35件時点
  caught28/missed5/timeout2、対象テスト限定ではcaught29/missed114で
  /tmp容量不足により停止した。見逃しの大半は署名変更・整形で
  触れた既存search_root/negamax/quiescence行であり、新規ロジックの
  見逃し（索引算術、直前手キー境界）には直接テストを追加した。

## 並行作業（df-pn詰み探索）

判定対象と分離して、解析専用のdf-pn詰み探索（rust/src/mate.rs、
CLIは mate "<SFEN>" [node_limit]）を実装した。攻め方は王手のみ、
受け方は全合法手を展開し、結果は詰み（PV付き）／詰みなし証明／
ノード上限で不明の3値。経路上の繰り返しは攻め方失敗として扱い、
経路依存の値は置換表へ保存しない。1手詰み、連続王手3手詰み、
詰みなし2件、ノード上限不明のテストが通過している。対局探索
Searcherへは組み込んでおらず、強さ判定には影響していない。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| 選別 | 固定60k×20局 | 9勝0分11敗（決定的負けでなく通過） | round38/screening.jsonl |
| 一次判定 | small-primary | 上限3,000局でUNDECIDED、1,482勝42分1,476敗、LLR -2.572、推定+1 Elo（95%CI -12〜+13） | round38/primary.jsonl |
| 平均深さ（一次） | 固定60k | 候補3.206 対 Lv14 3.214 | primary-info.log |

VM再起動等による中断は一次判定で複数回（481／2,006／2,573局
時点など）。いずれもstateから再開し喪失なし。

## 決定

棄却する。候補行・フラグ・重みファイルは差し戻し（コミット
d6a232b）、最強はLv14のまま。二次判定は実施しない。df-pnは
解析専用道具として残す（コミット e546064）。

## 帰結

- 良い点: +15級の物差しでもcontinuation history単体は上限未達と
  分かり、EXP-0046（+5 Elo級）と合わせて、history系の単純な
  拡張はこの探索・評価構成では採用証拠に届かないことが固まった。
  df-pnにより、振り返りで詰み筋を証明として示せる道具が増えた。
- 悪い点: 一次判定に上限3,000局を要し、効果の点推定+1 Eloは
  ゼロと区別できない。平均深さも候補がわずかに浅く、手順序付け
  の改善は深さにも表れなかった。
- 中立: 小さい採用群は1件（Lv14）のまま。群再検証は3件到達時。

## 再検討の条件

continuation historyの索引・更新量・malus併用など別構成を測る
とき、本結果を比較材料にする。同じ構成の再判定はしない。

## リンク

- ADR-0017、docs/adoption-procedure.md
- 実装コミット 6c3547c、df-pnコミット e546064、差し戻しコミット d6a232b
