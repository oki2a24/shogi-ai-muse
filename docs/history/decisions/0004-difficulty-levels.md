---
id: ADR-0004
type: decision
status: accepted
date: 2026-11-29
tags: [difficulty, usi, shogihome]
keywords: [levels, searchconfig, difficulty_levels, lv1, lv5]
components: [rust/src/search.rs, rust/src/main.rs]
confidence: high
deciders: [oki2a24]
supersedes: null
superseded_by: null
related: [EXP-0001, EXP-0004]
revisit_when: "段階の仕組み自体を作り直す必要が生じたとき"
---

# ADR-0004: Difficulty — 過去の強さを USI オプションで選べるようにする

## TL;DR

ShogiHome で遊ぶとき過去の強さとも対局できるよう、USI コンボ
オプション `Difficulty`（Lv1〜Lv5、既定 Lv5）を追加した。
段階の定義は `rust/src/search.rs` の `DIFFICULTY_LEVELS` 表だけに
置き、新しい最強構成を採用したら末尾に 1 行追加する。

## 背景と問題

2026-11-29、ユーザーが自分の Mac で ShogiHome から対局できる
ようになった（docs/shogihome-human.md）。その際、強化の各段階の
強さで遊べるよう、過去の構成を選べる仕組みが求められた。
各レベルは強化の歴史の再現である： Lv1 = 初期構成（MVV-LVA
順序付け、剪定なし）、Lv2 = +NMP、Lv3 = +LMR（TT 修正を含む）、
Lv4 = +SEE 順序付け、Lv5 = +負 SEE の降格（現在の最強構成）。

## 判断の材料

- 実装方式は当初、Searcher のフラグへの閾値変換
  （`level >= k` で有効化）だった。しかしこれは「有効化が累積する
  真偽値の連鎖」を仮定しており、評価関数の差し替えのような
  フラグで表せない採用が来た時点で破綻する。そこで段階定義を
  `SearchConfig` 構造体と `DIFFICULTY_LEVELS` 表（各行 = BASE +
  上書き）に一本化し、USI の選択肢文字列も表から生成する形に
  リファクタリングした（29c373c、動作不変）。
- ShogiHome は対局ごとに usinewgame を送るため、レベル設定は
  Engine 側に保持して再適用しなければ既定値に戻ってしまう。
  これは実装上の必須条件だった。
- 検証： 既定値 = Lv5 と同一動作（verify.py ALL OK、同ベンチ）、
  Lv1 は中盤 depth 8 で約 21 倍遅く、usinewgame 後も維持される。
  ただし 10 局・300ms の確認対局（Lv5–Lv1 で 6–4、Lv5–Lv3 で
  4–5 と 1 分け）はノイズ範囲で、段階の裏付けは構成の再現と
  過去の 20 局計測に依っている。この限界は隠さない。

## 決定

- Difficulty を追加し、段階定義の置き場所を `DIFFICULTY_LEVELS`
  のみとする。追加は表への 1 行とドキュメント更新で行う
  （手順と追加方針は AGENTS.md に記載）。
- 既存レベルの変更・改番・削除はしない。

## 帰結

- 良い点： 過去の全段階が ShogiHome のエンジン設定から選べる。
  レベル追加が 1 行で済み、定義の重複が消えた。
- 悪い点： Searcher に構成の分岐が残り、探索コードの見通しは
  わずかに悪くなる。レベル間の強さ差は小さい対局数では
  実測で裏付けられていない。
- 中立： 既定値は常に最新の最強構成（表の最終行）。

## 再検討の条件

段階の仕組み自体を作り直す必要が生じたとき。

## リンク

- コミット： bfca4db（機能）、71f632b（説明）、29c373c（表への一本化）
- AGENTS.md「Difficulty（強さの段階）」
- docs/shogihome-human.md（レベル表と秒読みとの組み合わせ）
