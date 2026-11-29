---
id: ADR-0005
type: decision
status: accepted
date: 2026-11-29
tags: [documentation]
keywords: [agents-md, adr, madr, progressive-disclosure, memory]
components: [docs/history/, AGENTS.md]
confidence: medium
deciders: [oki2a24]
supersedes: null
superseded_by: null
related: []
revisit_when: "記録が数百件規模になり索引の走査が重くなったとき"
---

# ADR-0005: 開発履歴を docs/history に記録し、AGENTS.md には参照だけを置く

## TL;DR

プロジェクトの歴史（判断の経緯、試して却下した実験とその実測値、
教訓）は、リポジトリ内の `docs/history/` に構造化して記録する。
AGENTS.md には履歴そのものを書かず、参照と運用ルールだけを置く。

## 背景と問題

歴史的な経緯は当初、作業する AI（Muse）のメモリにだけ蓄積されて
いた。ユーザーの指摘は 2 点ある。第一に、AGENTS.md は「デフォルトの
AI が知らない知識・作法」を書く場所であり、基本的に変わらない
ことを書くべきで、歴史は性質が違う（2026-11-29）。第二に、
プロジェクトに関する歴史はドキュメントとして起こし、必要なときに
たどれるよう構造化してほしい。その際の整理方法は、生成 AI が
活用しやすい形のベストプラクティスを調べて適用すること。

## 判断の材料

2026-11-29 の調査で得た、根拠のある指針は次の通り。

- AGENTS.md / CLAUDE.md は短く保つ（Anthropic の指針では
  200 行未満）。毎回必要な決まりだけを置き、履歴のような
  場合により必要になる情報は外に出す。`@import` は読み込みを
  節約しない。
- 決定記録の標準形は ADR（Architecture Decision Records）で、
  1 判断 1 ファイル、番号は再利用しない、確定した記録は
  編集せず新しい記録で supersede する。MADR 4.0 は front matter
  （status、date など）と却下案の記録欄を持つ。
- AI の文脈は有限で、詰め込むほど想起が劣化する。必要なときに
  必要な分だけ取る「段階的開示」が推奨される： 索引（1 記録
  1 行）→ 該当する記録 → 生データへのリンク、の 3 層。
- front matter の項目を全記録で統一すると、本文を開かずに
  status やタグで絞り込める。`keywords` に却下した代替案の
  名前を含めると、「これから提案しようとしているもの」で
  検索が当たる。
- 落とし穴： 古い記録が更新されず残ると AI が自信を持って
  誤る。だから status と supersede の運用が要る。変更履歴
  （CHANGELOG の「何が変わったか」）と決定記録（「なぜ」）は
  混ぜない。

「AI が読みやすい履歴」の確立した標準はまだなく、AI 向けの
追加項目（confidence、revisit_when など）は実践者の統合案に
基づく。この点で confidence は medium とする。

## 決定

- `docs/history/` に `README.md`（索引と運用ルール）、
  `template.md`、`decisions/`、`experiments/`、`lessons/` を置く。
- 記録は MADR 由来の front matter と見出し構成で統一する。
- 既存の歴史（ラウンド 1〜15、方針の出自、計測の教訓）は
  2026-11-29 時点の開発記録から再構成して初期登録する。
- AGENTS.md には「履歴はここに書かない。docs/history を参照」
  という参照と運用ルールだけを置く。

## 帰結

- 良い点： 歴史がリポジトリに残り、誰の AI でも同じ根拠を
  たどれる。AI のメモリ側は要点と参照に軽量化できる。
- 悪い点： 判断のたびに記録を書く手間が増える。索引と記録の
  二重管理は、運用を守らないとすぐにずれる。
- 中立： 記録は過去の判断の証拠であり、現在の決まりは
  AGENTS.md と コードが正である。矛盾したら決まりを優先し、
  記録側を supersede する。

## 再検討の条件

記録が数百件規模になり索引の走査が重くなったとき
（年別・話題別の分割を検討する）。

## リンク

- 調査の出典： Anthropic の CLAUDE.md 指針
  （https://code.claude.com/docs/en/claude-md）、MADR 4.0
  （https://adr.github.io/madr/）、llms.txt の提案
  （索引＋リンク先に詳細、という形の借用）
