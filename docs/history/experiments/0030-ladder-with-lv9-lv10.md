---
id: EXP-0030
type: experiment
status: kept
date: 2026-12-07
tags: [difficulty, benchmarking, elo]
keywords: [ラダー, Elo, Lv9, Lv10, 非推移性]
components: [rust/src/search.rs, tools/match_usi.py]
confidence: medium
deciders: [Muse]
supersedes: null
superseded_by: null
related: [EXP-0022, EXP-0028, EXP-0029]
revisit_when: "Lv11 が追加されたとき"
---

# EXP-0030: Lv9・Lv10 を含むラダー再測定 — Lv8〜Lv10 は 60 局では分離できず、非推移な三角形

## TL;DR

Lv9・Lv10 が関係する4ペアを各60局・1手300ms で測定した
（EXP-0022 と同条件）。Lv10 は Lv9 に −89、Lv8 に +12、
Lv5 に +120。Lv9 は Lv8 に −23 で、Lv8〜Lv10 の3者は
非推移な三角形をなし、60局の測定誤差（95%区間 ±90 程度）の
範囲で分離できなかった。教師ファインチューニング世代の
利得が逓減しているという EXP-0029 の観察と整合する。

## 結果

| ペア | 結果（下位−上位） | 上位の Elo 差 |
|---|---|---|
| Lv9–Lv10 | 36–21、3分け（Lv9 の勝ち越し） | −89 |
| Lv8–Lv10 | 29–31 | +12 |
| Lv8–Lv9 | 31–27、2分け（Lv8 の勝ち越し） | −23 |
| Lv5–Lv10 | 20–40 | +120 |

Elo 差は EXP-0022 と同じ計算（勝率から換算、引き分けは
0.5 勝）。隣接差を Lv8→Lv9→Lv10 と合算すると Lv10 は
Lv8 の −112 と予測されるが、直接対決は +12 で、EXP-0012・
EXP-0022 と同様に非推移性と測定誤差が大きい。総幅の主値は
直接対決の Lv5–Lv10 = +120 とする。

採用記録（EXP-0028・EXP-0029）はそれぞれの判定対局で
決めたものであり、本測定は段階定義を変更しない。段階は
「過去の採用構成の再生」という位置づけを維持する。

## 計測条件と注入の実証

- 対局: tools/match_usi.py、各60局・1手300ms、エンジンは
  リリースバイナリ（afcd1a6 時点）。段階注入は
  engine_lv_match.py（LES-0005 の検証済み方式）。
- NNUE 段階の重みは実行ファイルの隣に無いため、段階ごとに
  diag/lv<N>_eng.sh（SHOGI_NNUE_WEIGHTS 指定）経由で読み
  込ませた（EXP-0023・EXP-0025 の判定対局と同じ方式）。
- 開始局面 eval で注入を実証: Lv5=0、Lv9=52、Lv10=−39
  （採用時の記録と一致）。

## info 集計

平均深さは全段階とも約4.0〜4.2（300ms、VM 上）。平均
ノード数は Lv5 が約77k、Lv8〜Lv10 は約64k〜67k で同水準。
info の記録率はほぼ100%。

## 運用メモ

VM 再起動が1回あり、Lv9–Lv10 の9局分を失ったが、
ペア単位のスキップ再開（RESULT のあるペアは再実行しない）
で完了した。ログと状態は ~/workspace/diag/ladder-20261207/
に保全。
