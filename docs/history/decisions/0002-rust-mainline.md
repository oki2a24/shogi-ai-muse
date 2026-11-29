---
id: ADR-0002
type: decision
status: accepted
date: 2026-11-28
tags: [rust, python, cpp]
keywords: [port, mainline, oracle, verify]
components: [rust/, cpp/, shogi_ai/]
confidence: high
deciders: [oki2a24]
supersedes: null
superseded_by: null
related: []
revisit_when: "主力言語を変更する判断が必要になったとき"
---

# ADR-0002: 実装の系譜 — Python が原点、C++ が検証済み参照、Rust が主力

## TL;DR

エンジンは Python で書き始め、C++ へ移植して検証し、ユーザーの
指示で Rust に移植して以後は Rust が主力。Python 版は原点の実装で
あって、絶対の正解（オラクル）ではない。

## 背景と問題

開発は Python（標準ライブラリのみ）で始まった。速度の限界から
C++ へ移植し、`cpp/verify.py` で Python 版との一致を検証した。
その後ユーザーの指示で Rust へ移植し、Rust 版が約 800k nps で
Python 版に 0.3 秒/手で 10–0 と勝ったため、主力になった。

## 判断の材料

- Rust はユーザーの希望する実装言語であり、標準ライブラリのみで
  製品コードを書く方針（ADR-0001）とも両立する。
- C++ 版は検証済みの参照実装として残す価値がある。
- Python 版との完全一致は「移植の忠実さ」の検証には有効だが、
  Python 版自体が正しい保証はない。2026-11-29 にユーザーが
  この点を指摘し、「正しさの検証を Python 版との完全一致で見る
  ことが今後も正しいとは限らない」と確認した。

## 決定

- 新規開発は Rust で行う。C++ 版は参照実装として保持し、
  Python 版は原点として保持する。
- verify.py による一致確認は移植の忠実さの検証として使い、
  エンジンの正しさそのものの定義とはしない。正しさはテストと
  対局の実測で担保する。

## 帰結

- 良い点： 主力が高速で、以後の全ラウンドの計測が現実的な時間で
  回るようになった。
- 悪い点： 3 言語の実装が残り、参照実装との乖離が進むと
  verify の意味が薄れていく。
- 中立： Difficulty の Lv1 は初期構成の再現であり、Python 版を
  残す理由のひとつになっている（ADR-0004）。

## 再検討の条件

主力言語を変更する判断が必要になったとき。

## リンク

- `cpp/verify.py`（リポジトリルートから実行する）
