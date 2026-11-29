---
id: EXP-0000
type: experiment # decision | experiment | lesson
status: discarded # decision: proposed | accepted | deprecated | superseded
# experiment: kept | discarded | follow-up
# lesson: active | superseded
date: 2026-01-01 # ISO 形式、判断した日
tags: [search] # 1〜5 個。このプロジェクトの語彙から選ぶ
keywords: [] # 同義語と、却下した代替案の名前（検索でここに当てるため）
components: [rust/src/search.rs]
confidence: medium # low | medium | high
deciders: [Muse] # 判断に責任を持つ者。ユーザーの指示による場合は oki2a24
supersedes: null
superseded_by: null
related: []
revisit_when: ""
---

# EXP-0000: タイトル（何を決めた／試したか）

## TL;DR

結論を 1〜2 文で。採用か却下かと、決め手になった数値を書く。

## 背景と問題

何が課題だったか。価値判断を含めず、状況を 2〜5 文で。

## 判断の材料／実験の設計

- 実験の場合：仮説（結果を見る前に書く）、ベースライン、主要指標と
  成功の閾値、計測方法（コマンド、コミット、局面、環境）。
- 決定の場合：重視した条件を箇条書きで。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| | | | コミット SHA、計測条件 |

測れていない範囲があれば、その旨を明示する。

## 決定

能動態で 1〜3 文。

## 帰結

- 良い点：
- 悪い点：（必須。欠点のない記録は検討不足）
- 中立：

## 再検討の条件

この記録が失効する条件（指標の閾値、状況の変化、時期）。

## リンク

関連する記録、コミット、外部資料。
