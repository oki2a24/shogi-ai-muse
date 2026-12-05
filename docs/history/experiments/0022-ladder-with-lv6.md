---
id: EXP-0022
type: experiment
status: kept
date: 2026-12-06
tags: [difficulty, benchmarking, elo]
keywords: [ラダー, Elo, Lv6, 逆転, 非単調]
components: [rust/src/search.rs, tools/match_usi.py]
confidence: medium
deciders: [Muse]
supersedes: null
superseded_by: null
related: [EXP-0012, EXP-0020]
revisit_when: "Lv7 が追加されたとき、または BOT の錨測定が終わったとき"
---

# EXP-0022: Lv6 を含むラダー再測定 — Lv3/Lv4 逆転が再現、Lv6 は Lv5 に +35

## TL;DR

隣接ペア5組と Lv1–Lv6 を各60局・1手300ms で測定した
（EXP-0012 と同条件）。Lv3/Lv4 の逆転は再現し（Lv4 が
−64）、段階は依然として単調な階段ではない。Lv6 は Lv5 に
33–27（+35）、Lv1 に 43–16・1分け（+168）。

## 結果

| ペア | 結果（下位−上位） | 上位の Elo 差 | EXP-0012 |
|---|---|---|---|
| Lv1–Lv2 | 22–38 | +95 | +95 |
| Lv2–Lv3 | 24–36 | +70 | +127 |
| Lv3–Lv4 | 35–24、1分け | −64 | −58 |
| Lv4–Lv5 | 19–41 | +134 | +41 |
| Lv5–Lv6 | 27–33 | +35 | — |
| Lv1–Lv6 | 16–43、1分け | +168 | （Lv1–Lv5 直接 +76） |

60局の Elo 差の95%区間は概算 ±90。隣接差の合計は +270
だが直接対決は +168 で、EXP-0012 と同様に非推移性と
測定誤差が大きい。段階は「過去の採用構成の再生」であって
保証された階段ではない、という位置づけを維持する。

## info 集計（match_usi.py の記録拡張）

平均深さは全段階とも約4（300ms、VM 上）。Lv6 の平均
ノード数は約59k で Lv5 の約79k に対し比0.74、量子化
NNUE の速度比（PST 比0.75、EXP-0020）と整合する。
info の記録率はほぼ100%だった。

## 運用メモ

VM 再起動が2回あり、ペア単位でスキップ再開する方式で
完了した。長時間対局はこの形が前提になる。
