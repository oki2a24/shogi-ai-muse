---
id: EXP-0011
type: experiment
status: follow-up
date: 2026-12-01
tags: [difficulty, lishogi, matches]
keywords: [ladder, elo, anchor, keyerror, speed, model.py, byoyomi, oki2a24bot1]
components: [tools/match_usi.py]
confidence: medium
deciders: [Muse]
supersedes: null
superseded_by: EXP-0012
related: [ADR-0006, ADR-0004, EXP-0004]
revisit_when: "ラダー全ペアの完了、または BOT の rated 対局が 30 局を超えたとき"
---

# EXP-0011: Lishogi 実測による棋力推定の実施記録（測定中）

## TL;DR

ADR-0006 の方式で測定を実施中。相対ラダーは 3 ペア完了し、
Elo 差は Lv2 が Lv1 の +95、Lv3 が Lv2 の +127、Lv4 が Lv3 の
−58（点推定では非単調、区間は 0 を含む）。錨となる Lishogi の
レーティングは BOT を稼働させたが対局待ちで、まだ測れていない。

## 背景と問題

Difficulty Lv1〜Lv5（ADR-0004）の棋力を級・段の目安で示す
ための測定である。方式の決定は ADR-0006。この記録には、
再現できる形で設計・手順・途中結果・起きた問題を残す。

## 実験の設計

- 仮説： 隣接レベルの Elo 差は単調に積み上がり、Lv5 の錨と
  換算表で全レベルの級・段の目安が得られる。
- 相対ラダー： `tools/match_usi.py` と Difficulty 指定ラッパ
  （`~/workspace/diag/engine_lv.py`、match_usi は setoption を
  送れないため）で、隣接 4 ペア＋加算性チェックの Lv1–Lv5 を
  各 60 局、1 手 300ms で対戦させる。序盤 4 手はランダム、
  先後は交互、千日手は引き分け、256 手で打ち切り。
  nnue_weights.json の存在しないディレクトリから実行する
  （LES-0001 の落とし穴）。Elo 差 = 400·log10(score/(1−score))、
  score = (勝ち + 0.5·引き分け) / 60。95% 区間はスコアの
  正規近似による概算。
- 錨： Lishogi-Bot（TheYoBots）で専用アカウント oki2a24bot1 を
  BOT 化し、ユーザーの Mac で常駐させる。受付条件は rated、
  通常将棋、blitz / rapid / classical、対人のみ
  （accept_bot: false）。エンジンは Mac でビルドした
  shogi-ai-rs で、棋力構成は 890c40c と同一（既定値 = Lv5 の
  ため Difficulty の指定は不要）。usi_options は空にする
  （エンジンが知らないオプション名を書くとブリッジが起動時に
  エラーになるため）。
- アカウントとトークンの手順で起きたこと（再現時の注意）：
  - 登録ページでは Chrome の別拡張機能が干渉し、自動操作で
    登録できなかった。最終的にユーザーが手作業で作成した。
  - メールアドレスは、Gmail の +別名アドレスが Lishogi 側で
    本アドレスと同一と判定され使えなかった。別のメール
    アドレスで作成した。
  - トークンは bot:play 権限で発行し、ユーザーの Mac 上にのみ
    保持する（この記録やチャットには残さない）。トークンは
    Lishogi 上で二度と表示されない。
  - BOT 化（`python3 lishogi-bot.py -u`）は専用アカウントに
    対してのみ実行した。

## 証拠／結果

ラダー（2026-12-01、各 60 局・1 手 300ms）：

| ペア | 結果（左−右、引き分け） | 上位レベルの Elo 差 | 出典 |
|---|---|---|---|
| Lv1–Lv2 | 22–38、分 0 | Lv2: +95（区間 +4〜+186） | diag/ladder-lv1-lv2.log |
| Lv2–Lv3 | 19–40、分 1 | Lv3: +127（区間 +39〜+234） | diag/ladder-lv2-lv3.log |
| Lv3–Lv4 | 34–24、分 2 | Lv4: −58（区間 −154〜+29） | diag/ladder-lv3-lv4.log |
| Lv4–Lv5 | 測定中（本記録の作成時点で 46/60 局） | — | diag/ladder-lv4-lv5.log |
| Lv1–Lv5 | 未実施 | — | — |

- 累積の点推定（Lv1 基準）： Lv2 +95、Lv3 +222、Lv4 +164。
  Lv3–Lv4 が非単調だが、区間は 0 を含んでおり、この局数と
  持ち時間では差が解像できていない。EXP-0004（SEE 順序付けの
  採用根拠は 20 局の 300ms 決定戦）との緊張関係は未解決の
  まま残す。
- 錨： 2026-12-01 に BOT 化と接続を確認した（title: BOT、
  online、レーティングは暫定 1500 で 0 局）。実測値はまだない。
- ブリッジの不具合と対処： 初回起動の直後、対局申し込みの
  データに `speed` 項目がなく、`model.Challenge` の初期化で
  `KeyError: 'speed'` が発生してプロセスが終了した。
  申し込みを辞退すべき形式でも落ちるのが本質的な欠陥。
  `model.py` の初期化を防御的に書き換えるパッチで対処し、
  再起動後は申し込み待ち受けを継続できている。パッチの要点：
  - `rated` / `variant` / `perf` を `.get()` 化し、欠落しても
    落ちないようにする（未知の variant は受付対象外として
    辞退される）。
  - `speed` が欠落した場合は `timeControl` から推定する：
    correspondence / unlimited は "correspondence"、それ以外は
    推定総時間（limit + 40 × (increment または byoyomi)）を
    30 / 180 / 480 / 1500 秒の境界で ultraBullet / bullet /
    blitz / rapid / classical に区分する。
- 付随事象： 終了した初回プロセスの子プロセス
  （correspondence ping 用）が残存し、後になって接続先不在の
  エラーを出した。本体（再起動後のプロセス）には影響が
  ないことを、プロセスが 1 つだけ残っている形で確認した。

## 決定

測定を継続する。ラダーの全ペア完了と錨の安定後に、級・段の
換算を含む続報の記録を作り、この記録を supersede する。
対局が集まらず錨が安定しない場合は、その事実自体を結果として
続報に記録する。

## 帰結

- 良い点： 手順と途中結果が再現可能な形で残った。ブリッジの
  欠陥（想定外の申し込み形式で全体が落ちる）を特定し、
  対処できた。
- 悪い点： 60 局の解像度では Lv3–Lv4 のような小さい差を
  確定できない。錨は申し込みの集まり具合に依存し、所要時間を
  見通せない。パッチはブリッジ側のローカル変更のため、
  ブリッジを入れ直すと失われる（この記録が唯一の控え）。
- 中立： この測定は本リポジトリのコードを変更しない。

## 再検討の条件

ラダー全ペアの完了、または BOT の rated 対局が 30 局を超えた
時点で続報を作る。

## リンク

- ADR-0006（方式の決定）
- ADR-0004（Difficulty の仕組み）
- EXP-0004（Lv4 の構成要素である SEE 順序付けの採用記録）
- BOT アカウント： https://lishogi.org/@/oki2a24bot1
