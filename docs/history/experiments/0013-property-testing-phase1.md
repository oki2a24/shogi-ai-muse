---
id: EXP-0013
type: experiment
status: kept
date: 2026-12-02
tags: [testing, board, mutation]
keywords: [property-based testing, cargo-mutants, missed-mutants, testutil]
components: [rust/src/board.rs, rust/src/testutil.rs, rust/src/lib.rs]
confidence: high
deciders: [Muse]
supersedes: null
superseded_by: null
related: [ADR-0007, LES-0004]
revisit_when: "Phase 2（evaluate の対称性、search の並び替え不変性）を行うと決めたとき、または board を変更してミューテーションを再実施したとき"
---

# EXP-0013: プロパティテスト Phase 1（board）の実施と効果測定

## TL;DR

ADR-0007 の Phase 1 を実施した。自前ハーネス（testutil）と
board の性質 5 件で、ミューテーションの検出漏れが 139/802 から
118/802 に減った（−21 件、再発 0 件）。テスト時間の増加は
数秒以内。Phase 1 は採用（kept）とし、board の基準値を
118/802 に更新する。

## 背景と問題

ADR-0007 で、プロパティテストの段階導入と「効果は cargo-mutants
の検出漏れ数の前後比較で測る」ことを決めた。本記録はその
Phase 1（ハーネス＋board の性質）の実施と測定結果である。

## 判断の材料／実験の設計

- 仮説（結果を見る前に設定）： 具体例でしか検証されていない
  性質（SFEN 往復、make/unmake 復元、ハッシュ一致）をランダム
  対局の全局面に一般化すれば、board の検出漏れは減り、
  テスト時間の増加は数秒以内に収まる。
- 実装（コミット f151731）： ハーネス `rust/src/testutil.rs`
  （決定的シードのランダム対局生成、局面ごとの逐次検証、
  失敗時はシード・手数・SFEN・最短手順を報告）と性質 5 件
  （シード 8 件×最大 200 手）。SFEN 往復、make/unmake 復元、
  全手戻し復元、増分ハッシュと再計算の一致、合法手の健全性
  （自玉を王手に晒さない・玉を取らない）。
- 測定： `cargo mutants --file src/board.rs`（全 802 件、
  47 分）。基準値は LES-0004 の board 最終値 139/802
  （2026-11-29 の検証実行 mutants-out-verify-board-20261129）。
  変異の総数が同じ 802 件であることを確認した。行番号は
  その後の整形でずれているため、比較は行番号を除いた
  「関数＋変異内容」で行った。
- 補助検証： 別コピーに意図的なバグ（取る手の持ち駒ハッシュ
  更新の破壊）を注入し、性質が SFEN と手順付きで失敗する
  ことを確認した。逆に、ハッシュ種への一貫した反転は等価
  変異（実質無害）であり検出対象外であることも確認した。

## 証拠／結果

| 対象 | 指標 | 結果 | 出典 |
|---|---|---|---|
| board 検出漏れ | 導入前（LES-0004） | 139/802 | mutants-out-verify-board-20261129 |
| board 検出漏れ | 導入後 | 118/802（caught 650、unviable 15、timeout 19） | mutants-out-board-prop-20261202b |
| 内訳の変化 | 新規に検出できた変異 | 21 件（再発 0 件） | missed.txt の正規化比較 |
| テスト時間 | lib 全体 | 3.14 秒（従来 59 件→64 件） | cargo test（コミット f151731） |
| ゲート | fmt / clippy / test | clean / 警告ゼロ / 64 件全通過 | コミット f151731 |

新規に検出できた 21 件の内訳： compute_hash の変異 9 件
（`^=` の置換、関数全体の 0/1 置換など。性質「増分ハッシュと
再計算の一致」の直接の効果）、is_attacked の変異 10 件
（合法手の健全性が全局面で利き判定を踏むため）、demote_to と
step_moves が各 1 件。

残る 118 件の集中先： append_board_move 31 件、
is_attacked 20 件、pseudo_legal_moves 13 件、step_moves 9 件、
ZOBRIST 表生成まわり（splitmix64 と生成条件）15 件ほど。
timeout は 25 件→19 件で増えていない。

## 決定

Phase 1 を採用する。board のミューテーション基準値を
118/802 に更新する（他ファイルの基準値は LES-0004 のまま）。
Phase 2（evaluate の対称性、search の並び替え不変性）に
進むかは、本結果を材料に別途判断する。

## 帰結

- 良い点： 狙った領域（ハッシュの増分更新、利き判定）の
  検出漏れを、具体例の追加なしに一般化で潰せた。再発は
  0 件で、既存テストとの干渉もない。失敗報告（シード・
  SFEN・最短手順）は再現手順としてそのまま使える。
- 悪い点： append_board_move を中心とする手生成の形状の
  変異（31 件）には届かなかった。ADR-0007 で予見した
  自己参照の限界どおりで、一貫して間違った手生成は内部
  整合性の性質では検出できない。この領域は従来通り
  行き先集合の具体例テストや perft の領分である。
  また board だけでも測定に 47 分かかる。
- 中立： ZOBRIST 表生成まわりの残存は、ハッシュ値が一貫して
  変わるだけの等価変異とみられるものが多い（個別に証明
  し切れていないものも含む）。

## 再検討の条件

Phase 2 を行うと決めたとき、または board を変更して
ミューテーションを再実施したとき。その際は本記録の
118/802 を基準値として増減を判断する。

## リンク

- ADR-0007（導入の決定と理由）
- LES-0004（従来の基準値）
- コミット： 917d10f（ADR-0007）、f151731（実装）
- 測定結果： ~/workspace/diag/mutants-out-board-prop-20261202b
  （初回実行は実行環境の再起動で 332/802 件で中断し、
  再実行した。途中結果は mutants-out-board-prop-20261202）
