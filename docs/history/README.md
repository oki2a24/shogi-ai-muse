# 開発履歴の索引

このプロジェクトの判断・試行・教訓の記録置き場です。
常時読み込むための文書ではありません。「なぜこうしたのか」
「それは試したことがあるか」を調べるときに、この索引を検索し、
該当する記録だけを開いてください。

## 運用ルール

1. 採用・却下の判断をしたら、その変更と同じコミット系列の中で、
   `template.md` に従って記録を追加し、この索引にも 1 行足す。
2. 確定した記録は編集しない（誤字とリンクの修正を除く）。
   覆す場合は新しい記録を作り、旧記録の `status` と
   `superseded_by`、新記録の `supersedes` を相互に更新する。
3. 見出しと front matter の項目名は template.md と完全に一致させる。
4. 「なぜ／試したか」への回答は、この索引と記録を根拠にし、
   記録 ID を引用する。記憶や推測で答えない。

## 決定（decisions）

| ID | 日付 | 状態 | タグ | 要約 |
|---|---|---|---|---|
| [ADR-0001](decisions/0001-from-scratch-no-external-assets.md) | 2026-11-28 | accepted | policy, training-data | ゼロから作る。他エンジンのコード・将棋ライブラリ・外部棋譜・外部クレートを使わない |
| [ADR-0002](decisions/0002-rust-mainline.md) | 2026-11-28 | accepted | rust, python, cpp | 実装の系譜： Python が原点、C++ が検証済み参照、Rust が主力。Python は絶対の正解（オラクル）ではない |
| [ADR-0003](decisions/0003-adoption-by-measured-matches.md) | 2026-11-29 | superseded by ADR-0016 | evaluation, matches | 採用は対局の実測で決める。静的指標では採用しない。2 段階ゲートはその運用形（運用形は ADR-0016 が継承・置換） |
| [ADR-0004](decisions/0004-difficulty-levels.md) | 2026-11-29 | accepted | difficulty, usi, shogihome | Difficulty Lv1〜Lv5 で過去の強さを選べるようにした。定義は DIFFICULTY_LEVELS 表に一本化 |
| [ADR-0005](decisions/0005-history-archive.md) | 2026-11-29 | accepted | documentation | 開発履歴をこのアーカイブに記録する。AGENTS.md には参照だけを置く |
| [ADR-0006](decisions/0006-lishogi-strength-measurement.md) | 2026-12-01 | accepted | difficulty, lishogi, matches | Difficulty の棋力を級・段の目安で示すため、相対ラダー＋Lishogi 実測の錨＋換算表の方式を採用 |
| [ADR-0007](decisions/0007-property-based-testing.md) | 2026-12-02 | accepted | testing, board, mutation | ユニットテストにプロパティテストを段階導入する。ハーネスは外部クレートを使わず自前実装とし、効果は検出漏れ数で測る |
| [ADR-0008](decisions/0008-lishogi-stopping-rule.md) | 2026-12-02 | accepted | lishogi, matches | Lishogi 錨測定に段階制の打ち切りルールを設けた（受動は 2026-12-16 まで、能動策を挟み、2027-01-31 に到達度で評価を確定） |
| [ADR-0009](decisions/0009-mac-sleep-handling.md) | 2026-12-02 | accepted | lishogi, matches | ADR-0008 の補完: Mac のスリープは対局中以外なら可とし、宣言した長期オフラインの日数だけ打ち切りを最大 +2 週間（2027-02-14 上限）ずらせる |
| [ADR-0010](decisions/0010-nnue-retry-entry-conditions.md) | 2026-12-03 | superseded by ADR-0015 | nnue, evaluation, policy | NNUE の再挑戦は入口条件（頭打ちの合図・探索木ゲート・データ予算の事前決定）を満たしたときだけ独立ラウンドとして行う |
| [ADR-0011](decisions/0011-nnue-tree-growth-countermeasure-design.md) | 2026-12-03 | accepted | nnue, evaluation, search, training | NNUE 再挑戦の対処案： 学習の前に既存 r13 重みで膨張を分解する診断（Phase 0）を置き、結果で探索側の再調整か学習の作り直しかに分岐する |
| [ADR-0012](decisions/0012-staged-nnue-corpus-expansion.md) | 2026-12-04 | accepted | nnue, training-data, policy | NNUE コーパスの段階的拡大： ADR-0010 の条件 3 を段階式予算（累計 10 万→100 万→300 万局面）で満たし、各段階で測って継続を判断する。生成は Mac と VM で分担 |
| [ADR-0013](decisions/0013-keep-lishogi-bot-engine-until-anchor-ends.md) | 2026-12-05 | accepted | lishogi, measurement, policy | Lishogi ボットのエンジンは錨測定の終了まで現状（重みなし・実質 Lv5 相当）に固定する。Lv6 採用（EXP-0020）を受けても測定対象を途中で変えない |
| [ADR-0014](decisions/0014-adopted-weights-in-repo.md) | 2026-12-05 | accepted | difficulty, nnue, distribution, policy | 採用されたNNUE重みは段階別ファイル名（weights/nnue_weights_lv<N>.json）でリポジトリに置く。段階定義が評価器と重みファイル名を持ち、旧汎用名 nnue_weights.json は廃止 |
| [ADR-0015](decisions/0015-close-nnue-retry-framework.md) | 2026-12-05 | accepted | nnue, policy | NNUE 再挑戦の入口条件枠組み（ADR-0010）を閉じる。NNUE が Lv6 として採用され役目を終えたため。以後の NNUE 改善は通常の強さラウンドとして扱う |
| [ADR-0016](decisions/0016-adoption-testing-with-sprt.md) | 2026-12-07 | superseded by ADR-0017 | evaluation, matches, sprt | 採用判定の運用形をペア序盤＋SPRT に改める（H0: 0／H1: +35、α=β=0.05、上限1,000局）。ADR-0003 の原則は継承し、運用形のみ supersede。手順の正は docs/adoption-procedure.md |
| [ADR-0017](decisions/0017-tiered-adoption-testing.md) | 2026-12-10 | accepted | evaluation, matches, sprt | 採用判定を変更の種類で3段に分ける：大きい試みは従来基準（H1: +35）、小さい改良は固定ノード一次判定（H1: +15）＋300ms非劣性確認、ビット一致最適化は等価性＋速度実測。α=β=0.05 は全段維持（証拠ではなく感度の改訂）。小さい採用3件ごとに厳しい基準で再検証 |

## 実験（experiments、却下を含む）

| ID | 日付 | 状態 | タグ | 要約 |
|---|---|---|---|---|
| [EXP-0001](experiments/0001-round5-nmp-lmr.md) | 2026-11-28 | kept | search, nmp, lmr | ラウンド5： NMP と LMR を採用。中盤 depth 9 が 44.4 秒→0.78 秒、300ms 対局 15–5 |
| [EXP-0002](experiments/0002-round6-tt-fix.md) | 2026-11-29 | kept | search, tt | ラウンド6： TT の詰みスコア正規化の修正を採用。評価パッケージと futility は却下 |
| [EXP-0003](experiments/0003-round7-tuning-nnue.md) | 2026-11-29 | discarded | evaluation, texel, nnue | ラウンド7： Texel 調整した重み、aspiration、NNUE 再学習（相関 0.900）をすべて却下 |
| [EXP-0004](experiments/0004-round8-see-ordering.md) | 2026-11-29 | kept | search, see, ordering | ラウンド8： SEE による指し手順序付けと負 SEE の降格を採用。これが現在の最強構成の到達点 |
| [EXP-0005](experiments/0005-rounds9-10-search-tweaks.md) | 2026-11-29 | discarded | search | ラウンド9〜10： 探索の小改良 7 件が連続で却下。この規模での局所最適と判断 |
| [EXP-0006](experiments/0006-round11-nnue-diagnosis.md) | 2026-11-29 | discarded | nnue, evaluation | ラウンド11： NNUE の障害は探索木の膨張（約 2.9 倍）と診断。スケール補正は 0–20 で却下 |
| [EXP-0007](experiments/0007-round12-deep-labels.md) | 2026-11-29 | discarded | nnue, training-data | ラウンド12： 30,000 局面を 100k ノードで付け直しても NNUE は固定ノードで 0–20 |
| [EXP-0008](experiments/0008-round13-output-scale.md) | 2026-11-29 | discarded | nnue, training | ラウンド13： 出力圧縮の原因（目標クランプ ±1556）を直し相関 0.981 でも 0–20。木の膨張は不変 |
| [EXP-0009](experiments/0009-round14-pst-refactor.md) | 2026-11-29 | kept | evaluation, pst | ラウンド14： 評価関数の PST 化（強さ中立の基盤整備）を採用。調整した PST 重みは 3–17 で却下 |
| [EXP-0010](experiments/0010-round15-giving-check-extension.md) | 2026-11-29 | discarded | search, extensions | ラウンド15： 王手をかける側の延長はベンチ段階で爆発（終盤 depth 8 が 300 秒で終わらない）。対局に進まず却下 |
| [EXP-0011](experiments/0011-lishogi-strength-estimation.md) | 2026-12-01 | follow-up | difficulty, lishogi, matches | 棋力推定の実施記録（開始・途中経過）。ラダーの最終結果は EXP-0012 に続報 |
| [EXP-0012](experiments/0012-ladder-final-results.md) | 2026-12-01 | follow-up | difficulty, lishogi, matches | 相対ラダーの最終結果： 隣接差は非単調（+95/+127/−58/+41）、合算 +204 に対し直接対戦は +76。60局では解像できず、総幅は直接対戦を主値にする |
| [EXP-0013](experiments/0013-property-testing-phase1.md) | 2026-12-02 | kept | testing, board, mutation | プロパティテスト Phase 1（board）： 検出漏れ 139→118/802（新規検出21件・再発0件）。board の基準値を 118 に更新 |
| [EXP-0014](experiments/0014-property-testing-phase2.md) | 2026-12-02 | kept | testing, evaluate, search, mutation | プロパティテスト Phase 2： evaluate 対称性は成立、search スコア不変性はデルタ剪定で不成立のため順列性に作り替え。検出漏れ evaluate 13→11/337、search 186→175/465 |
| [EXP-0015](experiments/0015-round16-nnue-retry.md) | 2026-12-03 | discarded | nnue, evaluation, search, training | ラウンド16： NNUE 再挑戦。主因は評価の局所的なギザギザと特定し差分損失で探索木ゲートを通過したが、固定ノード選別 0–20 で却下 |
| [EXP-0016](experiments/0016-staged-corpus-stage1.md) | 2026-12-04 | follow-up | nnue, evaluation, training, training-data | ADR-0012 Stage 1： コーパスを累計 99,932 局面へ拡大。ゲート 1.05、選別 4–16 と初めて勝利し 0–20 から脱却。採用せず Stage 2 へ継続 |
| [EXP-0017](experiments/0017-staged-corpus-stage2.md) | 2026-12-04 | follow-up | nnue, evaluation, training, training-data, benchmarking | ADR-0012 Stage 2： 累計 1,069,767 局面。ゲート 0.94、選別 14–6 と初勝利も、300ms 本測定 7–13 で不採用。律速は木の大きさからノード単価（推論速度 0.7〜0.8 倍）へ移った |
| [EXP-0018](experiments/0018-correction-accumulator-already-incremental.md) | 2026-12-04 | follow-up | nnue, evaluation, benchmarking | EXP-0017 の訂正： アキュムレータ増分更新は実装済みだった。残るノード単価は尾部の層（約 5,150 回の積和/ノード）であり、改善対象は尾部の量子化・ベクトル化 |
| [EXP-0019](experiments/0019-staged-corpus-stage3.md) | 2026-12-05 | follow-up | nnue, evaluation, training, training-data, benchmarking | ADR-0012 Stage 3： 累計 2,990,367 局面。ゲート 1.10、選別 10–10、300ms 本測定 9–11 で不採用。データ拡大は 300 万局面まで試して採用に届かず、段階計画はここで完了。次手は尾部の量子化・ベクトル化 |
| [EXP-0020](experiments/0020-nnue-tail-quantization.md) | 2026-12-05 | kept | nnue, evaluation, benchmarking, performance | NNUE尾部の量子化（重み int8・活性 int16・固定小数点の再量子化）。速度は f32 の 1.48 倍（PST 比 0.75）になり、300ms で PST に 12–8、f32 NNUE に 13–6 と勝ち越し。NNUE 系の初採用として Difficulty に Lv6 を追加 |
| [EXP-0021](experiments/0021-search-mutation-baseline.md) | 2026-12-05 | kept | testing, mutation | search.rs ミューテーション再測定： 検出漏れ 184/510（36%、前回 175/465 と同水準）。同日追加の extract_pv が 8/10 漏れていたため、読み筋の合法性などテスト4件を追加 |
| [EXP-0022](experiments/0022-ladder-with-lv6.md) | 2026-12-06 | kept | difficulty, benchmarking, elo | Lv6 を含むラダー再測定（各60局・300ms）： Lv3/Lv4 逆転が再現（Lv4 が −64）、Lv6 は Lv5 に +35、Lv1 に +168。段階は単調な階段ではない位置づけを維持 |
| [EXP-0023](experiments/0023-lv6-teacher-finetune.md) | 2026-12-06 | kept | nnue, evaluation, training | Lv6自身を教師にリラベルした476,892局面で Stage 3 重みをファインチューニング。選別 10–10、300ms で Lv6 に 12–8 と勝ち越し、Lv7 として採用。推論速度は量子化形のまま不変 |
| [EXP-0024](experiments/0024-l1-width-128.md) | 2026-12-06 | rejected | nnue, evaluation, training, capacity | L1幅 64→128：固定60kノードでは Lv7 に 13–7 と勝ち越したが、300ms では 6–13・1分と敗れ棄却。質は上がるが推論コスト（ノード数 約22%減）が実時間で上回った。幅の実行時化の基盤は残す |
| [EXP-0025](experiments/0025-avx2-tail-and-width128-rejudge.md) | 2026-12-06 | kept | nnue, evaluation, performance, capacity | 尾部の内積を AVX2 化（幅64: 1274→698ns、幅128: 2255→1014ns、評価値はビット一致）。幅128を再判定し 300ms で Lv7 に 13–7 と勝ち越し、Lv8 として採用。高速化だけの新旧Lv7対決は 10–10（ノード数 約10%増） |
| [EXP-0026](experiments/0026-vnni-rejection-and-quantized-accumulator.md) | 2026-12-06 | kept | nnue, evaluation, performance | VNNI（VPDPWSSD）はビット一致したがこの VM では AVX2 の約1.8倍遅く棄却。量子化アキュムレータ（i32 維持）は評価誤差 平均0.27cp、ベンチ約1割高速化、60局で有意差なしのため基盤改善として採用 |
| [EXP-0027](experiments/0027-search-mutation-audit-round20.md) | 2026-12-06 | kept | testing, mutation | search.rs 監査（2回とも再起動で中断、約710行まで）。変更範囲の実質的な検出漏れ4件にテストを追加（acc_push_copy、TT空エントリ、同種持ち駒での取り×2）、等価変異3件を確定。残りは未変更の探索中核の従来水準と711行以降の未検証（既知の盲点） |
| [EXP-0028](experiments/0028-lv8-teacher-finetune.md) | 2026-12-07 | kept | nnue, evaluation, training | EXP-0023 のレシピを Lv8 に再適用：Lv8 で 120,000 局面をリラベルし Lv8 重みからファインチューニング。選別 11–9、300ms で Lv8 に 14–5・1分と勝ち越し、Lv9 として採用 |
| [EXP-0029](experiments/0029-lv9-teacher-finetune-selfplay.md) | 2026-12-07 | kept | nnue, evaluation, training | 世代交代の2世代目：Lv9 の自己対局 94,529 局面を Lv9 でリラベルしファインチューニング。選別 11–9、300ms で Lv9 に 12–8 と勝ち越し、Lv10 として採用。利得は逓減傾向 |
| [EXP-0030](experiments/0030-ladder-with-lv9-lv10.md) | 2026-12-07 | kept | difficulty, benchmarking, elo | Lv9・Lv10 を含むラダー再測定（各60局・300ms）： Lv10 は Lv9 に −89・Lv8 に +12・Lv5 に +120、Lv9 は Lv8 に −23。Lv8〜Lv10 は非推移な三角形で 60 局では分離できず |
| [EXP-0031](experiments/0031-lv10-teacher-finetune-1.2m.md) | 2026-12-07 | rejected | nnue, evaluation, training | ラウンド23（Lv11 挑戦）： Lv10 教師の 120 万局面でファインチューニング。選別 13–6 も 300ms 判定は合計120局で 61–59（Elo +6、区間 −57〜+69）と拮抗し不採用。教師ファインチューニングは頭打ちと判断 |
| [EXP-0032](experiments/0032-paired-openings-sprt-foundation.md) | 2026-12-07 | kept | evaluation, matches, sprt | ラウンド24（検証基盤）： ペア序盤＋SPRT を導入（ADR-0016）。検証では Lv10 vs Lv5 が 128 局で H1（82–46、ラダー +120 と整合）、Lv9 vs Lv10 が 133 局で H0（55–78）。再起動からの再開も実証 |
| [EXP-0033](experiments/0033-fused-avx2-tail-kernel.md) | 2026-12-07 | kept | nnue, evaluation, performance | ラウンド25（推論速度の余力）： 尾部の固定費（760 ns 中約500 ns）を profiling で特定し、転置ペアインターリーブ配置の融合AVX2カーネルで尾部 760→約350 ns（2.2倍）。ビット単位で等価（10局面の探索出力が完全一致）。幅256の尾部は約339 ns で現行の最適化前より速く、容量ラウンドの余力を確保 |
| [EXP-0034](experiments/0034-width-256-expansion.md) | 2026-12-08 | kept | nnue, evaluation, training, capacity | ラウンド26（容量）： L1幅 128→256。Lv10重みを関数保存的に拡張（初期関数＝Lv10 を実測で確認）し、EXP-0031 と同一データ・同一レシピで学習。SPRT 本判定 162局で 98勝3分61敗（LLR +2.962）で H1、Lv11 採用。平均ノードは約16%減でも質が上回った |
| [EXP-0035](experiments/0035-lv11-teacher-data-mixing.md) | 2026-12-08 | rejected | nnue, evaluation, training | ラウンド27（データ混合・レシピ刷新）： Lv11 教師で新規自己対局 171,600 局面＋未使用スライス 120,000 局面を全量リラベルして混合し、Lv11 からファインチューニング。選別 10–10、SPRT 本判定 619 局で 307勝7分305敗（LLR −2.968）で H0、却下。Elo 推定 +1 で実質互角。自己教師レシピは Lv11 でも収束済みと判断。Mac コーパスは未到着のため候補Bは構成せず |
| [EXP-0036](experiments/0036-nmp-base-reduction-retune.md) | 2026-12-08 | discarded | search, nmp | ラウンド28（探索の再調整）： NMP の基本削減量を 2→3 に上げる候補。固定深さベンチでは同深さのノード数 −13〜30%（評価値・最善手同一）を確認したが、SPRT 本判定 749 局で 372勝13分364敗（LLR −3.042）で H0、却下。Elo 推定 +4 で実質互角。実装は巻き戻し、合意済み5軸は一巡 |
| [EXP-0037](experiments/0037-width-512-data-5m.md) | 2026-12-10 | rejected | nnue, evaluation, training, capacity | ラウンド29（容量512＋データ大規模化）： Lv11重みを関数保存的に幅512へ拡張し、新規500万局面（Lv11・30kノードのラベル）で同一レシピ学習。holdout は 1.9177→1.7607 と大きく改善し選別も 11–9 で通過したが、SPRT 本判定 226 局で 103勝2分121敗（LLR −2.985）で H0、却下。Elo 推定 −28。候補の平均ノードは約21%少なく、現行の推論速度では容量の軸は飽和。Lv11 が最強のまま |
| [EXP-0038](experiments/0038-accumulator-speedup-gate.md) | 2026-12-10 | kept | nnue, evaluation, performance | ラウンド30（推論高速化）： EXP-0037 の先行条件だったアキュムレータ側を最適化（行更新AVX2化・1パス融合・prefetch・尾部入口の飽和パック化、すべてビット一致で旧バイナリと全 info 行一致）。部品は速くなった（行更新 約−50%、refresh 約−35%）が、エンジン全体の幅512 nps は平均 約+1.4% で宣言ゲート（3%）未達のため、幅512重みの SPRT 再判定は見送り。溝の主因は尾部本体とメモリレイテンシ。最適化は基盤として採用、Lv11 が最強のまま |
| [EXP-0039](experiments/0039-probcut.md) | 2026-12-10 | discarded | search, probcut | ラウンド31（探索：ProbCut）： 浅い／深い探索のスコア差を自前コーパスで実測し、削減量3・深さ下限6・マージン280cp の1構成で実装。固定深さ8局面の合計ノード数は −22.7% と機構は観測できたが、選別 8–12、SPRT 本判定 329 局で 156勝4分169敗（LLR −3.013）で H0、却下。Elo 推定 −14。実戦では平均ノード・平均深さとも改善せず、実装は巻き戻し、Lv11 が最強のまま |
| [EXP-0040](experiments/0040-w1-i16-storage.md) | 2026-12-11 | kept | nnue, evaluation, performance | ラウンド32フェーズB（w1行のi16格納＋幅512再判定）： 量子化w1行の格納をi32→i16にし重み表のメモリ交通量を半減。ビット一致（幅256/512とも旧バイナリと全info行一致）でnpsは幅256約+4%、幅512約+6.6%向上し、ADR-0017ビット一致段で採用（670b6dd）。ゲート通過により訓練済み幅512重みを大きい試み段で再判定したが、選別11–9、SPRT上限1,000局でUNDECIDED（507勝11分482敗、LLR −2.576、推定+9 Elo）で棄却。メモリ交通量削減は計算側最適化（EXP-0038）と違いエンジン全体に効いた |
| [EXP-0041](experiments/0041-width-256-data-5m.md) | 2026-12-11 | kept | nnue, evaluation, training | ラウンド32フェーズA（幅256・5Mコーパス再学習）： 事前確認で評価スケールのずれなし・レシピ欠陥なしを確認し、EXP-0034系レシピのままLv11初期値から5Mコーパスでfine-tune。holdout 1.9177→1.7598。選別14–6、SPRT 653局でH1到達（353勝9分291敗、LLR +2.979、推定+33 Elo）し**Lv12を採用**。EXP-0037の棄却要因はデータでなく幅512の推論コストだったことが帰属分離で確定 |
| [EXP-0042](experiments/0042-outcome-mixed-training.md) | 2026-12-12 | kept | nnue, evaluation, training | ラウンド33（勝敗混合学習）： round26-macから実勝敗をSFEN結合で復元（500万件完全一致）し、較正からscale=1400を決め、WDL損失（λ=1/3、sigmoid空間MSE）でLv12初期値からfine-tune。選別13–7、SPRT 739局でH1到達（397勝11分331敗、LLR +2.949、推定+31 Elo）し**Lv13を採用**。スコアのみ損失は悪化しBrierは改善、静的指標と強さが逆向きに動いた |

| [EXP-0043](experiments/0043-generational-iteration.md) | 2026-12-13 | rejected | nnue, evaluation, training | ラウンド34（世代反復）： 未使用局面から新規500万を選別（round29と重複なし・列一致検証）し、MacのmuseアカウントでLv13教師リラベル（約17.5時間）＋勝敗結合、WDL学習でLv13初期値からfine-tune。選別11勝1分8敗、SPRT上限1,000局でUNDECIDED（514勝14分472敗、LLR -0.847、推定+15 Elo）で棄却。教師更新と局面新規化だけでは+35級に届かず、世代fine-tuneの利得逓減を再確認 |

| [EXP-0044](experiments/0044-feature-expansion-v2.md) | 2026-12-13 | rejected | nnue, evaluation, training, features | ラウンド35（特徴量の小拡張）： 持ち駒枚数の区別上限を物理上限まで引き上げ（歩4→18枚等）＋手番特徴を追加した特徴量v2を、Lv13重みの関数保存拡張を初期値に既存500万局面でWDL再学習。選別9勝0分11敗、SPRT 353局でH0到達（168勝6分179敗、LLR -2.947、推定-11 Elo）で棄却しコードも差し戻し。holdoutは前候補より良かったが対局では逆転 |

| [EXP-0045](experiments/0045-root-prev-best-ordering.md) | 2026-12-14 | kept | search, ordering, sprt | ラウンド36（小さい試み段の初使用：ルート手順序付け）： 反復深化の前深さ最善手をルート先頭に置く変更をADR-0017小さい改良段で判定。選別9勝0分11敗、一次判定（固定60k）1,580局でH1到達（827勝28分725敗、LLR +2.985、推定+22 Elo）、二次判定（300ms非劣性）220局でH1到達（117勝4分99敗、LLR +2.982）し**Lv14を採用**。同ノードで平均深さ3.21対2.99と機構も観測。小さい採用群の1件目 |

| [EXP-0046](experiments/0046-history-gravity-malus.md) | 2026-12-15 | rejected | search, ordering, sprt | ラウンド37（history減衰＋malus、小さい改良段2件目）： gravity型飽和更新と静かな手へのmalusをADR-0017小さい改良段で判定。選別9勝0分11敗、一次判定（固定60k）上限3,000局でUNDECIDED（1,492勝56分1,452敗、LLR -1.088、推定+5 Elo）で棄却し差し戻し。最強はLv14のまま、小さい採用群は1件のまま。並行の繰り返し判定走査削減はビット正確だが速度改善が測れず不採用 |
| [EXP-0047](experiments/0047-continuation-history.md) | 2026-12-15 | rejected | search, ordering, sprt, mate | ラウンド38（continuation history、小さい改良段2件目）＋df-pn並行： 直前手×候補手で条件付けた履歴をADR-0017小さい改良段で判定。選別9勝0分11敗、一次判定（固定60k）上限3,000局でUNDECIDED（1,482勝42分1,476敗、LLR -2.572、推定+1 Elo）で棄却し差し戻し。最強はLv14のまま、小さい採用群は1件のまま。並行のdf-pn詰み探索は解析専用道具として採用（対局探索・判定とは分離） |
| [EXP-0048](experiments/0048-correction-history.md) | 2026-12-15 | rejected | search, evaluation, sprt, board | ラウンド39（correction history、大きい試み段）＋入玉宣言判定並行： 歩配置表と持ち駒構成表で静的評価の誤差を学習補正する候補をADR-0017大きい試み段で判定。選別12勝0分8敗、本判定（300ms、H1=+35）792局でH0到達（396勝11分385敗、LLR -2.945、推定+5 Elo）で棄却し差し戻し。最強はLv14のまま、小さい採用群は1件のまま。並行の入玉宣言勝ち（27点法）条件判定は判定のみ残し、探索・USIへの組み込みは別途判断 |

| [EXP-0049](experiments/0049-see-promotion-gain.md) | 2026-12-16 | rejected | search, see, ordering, sprt, performance | ラウンド40（段階0ビット一致高速化＋SEE成り増分、小さい改良段）： 静止探索専用の駒取り生成は等価性確認のうえ全体nps約+2.85%で採用（基盤改善）。本命SEE成り増分は選別10勝0分10敗、一次判定（固定60k）上限3,000局でUNDECIDED（1,509勝46分1,445敗、LLR -0.032、推定+7 Elo）で棄却し差し戻し。最強はLv14のまま、小さい採用群は1件のまま。並行診断で候補2（SEE持ち駒価値）符号反転2.3%、候補6（TT深さ保護）は追い出し0.03%と優先度低 |
| [EXP-0050](experiments/0050-drop-lmr.md) | 2026-12-18 | rejected | search, lmr, drop, sprt, performance | ラウンド41（段階0ビット一致高速化＋駒打ちLMR、小さい改良段）： 非王手局面での歩以外の駒打ち合法性判定省略は等価性確認のうえ全体nps約+6.08%で採用（基盤改善）。本命駒打ちLMRは事前診断（対象部分木14.8%、見逃し率0.049%、ノード削減67.7%）を通過し選別8勝1分11敗、一次判定（固定60k）上限3,000局でUNDECIDED（1,523勝48分1,429敗、LLR 1.284、推定+11 Elo）で棄却し差し戻し。勝ち越しでも証拠線に届かなければ採用しない。最強はLv14のまま、小さい採用群は1件のまま。並行診断デルタ剪定はα更新率1.34%で実装せず |
| [EXP-0051](experiments/0051-bundle-drop-lmr-see-promotion.md) | 2026-12-19 | kept | search, lmr, see, sprt, performance | ラウンド42（段見直し＋段階0 SEE局所化＋束ねL+S、小さい改良段）： 一次上限6,000局・序盤1,024局面へ事前宣言で見直し、段階0 SEE攻撃駒列挙の局所化は等価性確認のうえ全体nps約+5.48%で採用（基盤改善）。診断ゲートで候補BはElo換算+10.39が基準+12に届かず本命は束ねL+S（駒打ちLMR＋SEE成り増分）。選別12勝0分8敗、一次判定（固定60k、Mac 4並列）1,099局でH1（583勝24分492敗、LLR +2.970、推定+29 Elo）、二次判定（300ms非劣性、VM逐次）195局でH1（107勝1分87敗、LLR +3.018、推定+36 Elo）し**Lv15を採用**。小さい採用群は部品数で3件に達し群再検証が発動（適用前ベースラインLv13構成かLv14構成かの矛盾を記録し、実施はユーザー判断待ち） |

| [EXP-0053](experiments/0053-qsearch-mate1-drop.md) | 2026-12-19 | kept | search, quiescence, mate, sprt | ラウンド43 候補E（静止探索入口の駒打ち詰み1手検出、小さい改良段）： 推奨設計（金・銀・桂の持ち駒あり＋相手玉の安全な逃げ場2以下、打ち手は相手玉近傍のみ、歩打ち除外）を実装。速度実測（Mac）は追加コスト1.74%で上限5%以下、ミューテーションは差分300件中59件検出漏れを既知の盲点として記録。選別14勝0分6敗、一次（固定60k SPRT H1+15上限6,000局、Mac 4並列）165局でH1（118勝1分46敗、LLR +2.973、推定+163 Elo）、二次（300ms非劣性 H0-35/H1 0上限600局、Mac逐次）91局でH1（57勝2分32敗、LLR +3.047、推定+98 Elo）し**Lv16として採用**。小さい採用群はLv15起点の数え直しで1件目 |
| [EXP-0052](experiments/0052-group-revalidation-candidate-e-diagnosis.md) | 2026-12-19 | kept | search, sprt | ラウンド43 群再検証＋候補E診断ゲート： 群再検証はベースラインLv13構成（ラウンド42宣言のLv14表記は誤りと記録）で選別13勝0分7敗、本判定（300ms、H0:0/H1:+35上限1,000局、Mac逐次）136局でH1（85勝2分49敗、LLR +2.982）し群確定・ベースラインはLv15へ前進。候補E診断は推奨設計が捕捉率66.7%・追加コスト4.84%・偽報告0件で事前基準を満たし、EXP-0053で判定へ進んだ |
| [EXP-0054](experiments/0054-round44-mate1-extension-diagnosis.md) | 2026-12-19 | kept | search, quiescence, mate, sprt, performance | ラウンド44（段階0診断＋詰み1手検出拡張、小さい改良段）： 残存見落とし400.6件/10万入口、複合案（現行駒打ち検出＋盤上駒検出・安全な逃げ場1以下）捕捉率59.3%・偽報告0で事前基準を満たし、相手の詰み脅威1,947件/10万入口は次ラウンド本命へ。速度実測（Mac）追加コスト約+3.7%で上限5%以下（逃げ場2以下版は約+6.5%で不採用）、ミューテーション69件中64件検出・5件は等価変異と判断。選別13勝0分7敗、一次（固定60k SPRT H1+15上限6,000局、Mac 4並列）629局でH1（351勝8分270敗、LLR +2.949、推定+45 Elo）、二次（300ms非劣性 H0-35/H1 0上限600局、Mac逐次）454局でH1（229勝3分222敗、LLR +3.025、推定+5 Elo）し**Lv17として採用**。小さい採用群はLv15起点で2件目。段階0速度改善3件（試作消失）は候補判定に混ぜず、等価性＋速度実測で後日判定（置換表16バイト化は深さ254以下前提を明記） |
| [EXP-0055](experiments/0055-round45-opponent-mate-threat.md) | 2026-12-20 | kept | search, quiescence, mate, sprt, performance | ラウンド45（相手の詰み脅威への応答・診断ゲート＋速度改善3件再作成）： 候補1は受け手がほぼ常に存在（受け手なし0.1%）し判断影響が小さいため着手せず。速度改善3件は等価性確認のうえ採用、合算-9.6%（nps+10.6%）、レベル追加なし。Mac速度確認は未実施 |

| [EXP-0056](experiments/0056-round46-mate-residual-and-rule-fixes.md) | 2026-12-20 | kept | search, quiescence, mate, rules, diagnosis | ラウンド46（段階0診断束ね＋詰み1手検出V9緩和＋ルール盲点解消、小さい改良段）： 残存見落とし157.0件/10万入口に対しV9（打ち手は持ち駒条件撤廃・逃げ場3以下、盤上駒は逃げ場2以下・距離1以内）が捕捉率87.5%・偽報告0で事前基準を満たし、詰み3手検出は追加コスト約36%で不合格。速度実測（VM）追加コスト+4.20%で上限5%以下、ミューテーションは実行可能60件中59件検出・1件等価変異。選別10勝0分10敗、一次（固定60k SPRT H1+15上限6,000局、Mac 4並列）2,508局でH1（1303勝24分1181敗、LLR +2.959、推定+17 Elo）、二次（300ms非劣性 H0-35/H1 0上限600局、Mac逐次）215局でH1（117勝0分98敗、LLR +3.003、推定+31 Elo）し**Lv18として採用**。小さい採用群はLv15起点で3件目に達し群再検証（EXP-0057、Lv18対Lv15）へ。連続王手千日手と入玉宣言統合は正確性修正としてレベル追加なし・部品数に数えない |


| [EXP-0057](experiments/0057-group-revalidation-lv18-vs-lv15.md) | 2026-12-20 | kept | search, sprt, revalidation | 群再検証（Lv18対Lv15）： 小さい採用群がLv15起点で3件（EXP-0053でLv16、EXP-0054でLv17、EXP-0056でLv18）に達したため、群全体を適用前ベースラインLv15に対して大きい試み基準で再検証。選別16勝0分4敗、本判定（300ms SPRT H0:0/H1:+35上限1,000局、Mac逐次）97局でH1（66勝0分31敗、LLR +3.034、推定+131 Elo）し**群確定・ベースラインをLv18へ前進**。小さい採用群はLv18起点で数え直し0件、最強はLv18のまま |
| [EXP-0058](experiments/0058-round47-staged-ordering-rfp.md) | 2026-12-21 | rejected | search, ordering, pruning, diagnosis | ラウンド47（段階0段階的順序付け＋RFP、大きい試み段）： 段階0は等価性確認のうえ全体nps+6.07%で採用（レベル追加なし）。RFP診断はゲート通過（到達深さ4.17→4.62、誤カット率0.146%）しLv19候補としたが、選別20局7勝0分13敗・得点率35.0%・LLR-0.706で本判定へ進まず却下し、Lv19候補行・重み・文書表記を巻き戻した。最強はLv18のまま、小さい採用群はLv18起点で0件 |
| [EXP-0059](experiments/0059-round48-tt-delta-diagnosis.md) | 2026-12-21 | rejected | search, diagnosis, tt, quiescence, see | ラウンド48（段階0診断束ね＋TT保存深さ整合化、小さい改良段）： 診断でTTゲート通過（割引ヒット60.67件/通常探索10万件）、デルタ部品は追加ノード7.11%で不通過のためTT単独（部品数1）をLv19候補とした。選別20局14勝0分6敗・70.0%で通過、一次（固定60k SPRT H1+15上限6,000局、Mac 4並列）は入玉宣言ハーネス不具合で744局停止・修正後再開し、上限6,000局で3,019勝57分2,924敗・得点率50.79%・推定+5.5 Elo・LLR -1.503のUNDECIDEDとなり事前宣言どおり棄却、二次へ進まず候補ブランチを巻き戻した。最強はLv18のまま、小さい採用群はLv18起点で0件 |

| [EXP-0060](experiments/0060-round49-bundle-partial-see-hand.md) | 2026-12-22 | kept | search, see, ordering, diagnosis, sprt | ラウンド49（候補B＋SEE持ち駒価値の束ね、小さい改良段・部品数2）： 中断反復の完了手利用（Lv18再診断は変更率18.68%・Elo換算+11.65、記録目的）とSEE持ち駒価値（EXP-0059凍結定義）を束ねて判定。選別20局12勝0分8敗・60.0%で通過、一次（固定60k SPRT H1+15上限6,000局、Mac 4並列）209局141勝0分68敗・得点率67.5%・LLR +2.957・推定+127 EloでH1、二次（300ms非劣性 H0-35/H1 0上限600局、Mac逐次）78局51勝1分26敗・得点率66.0%・LLR +2.952・推定+115 EloでH1し**Lv19として採用**。無効局0、束ねのため部品ごとの帰属は主張しない。小さい採用群はLv18起点で2件 |

| [EXP-0061](experiments/0061-round50-diagnosis-bundle.md) | 2026-12-22 | kept | search, quiescence, pruning, diagnosis, performance, sprt | ラウンド50（診断束ね＋分岐判定）： 段階0の王手回避手生成高速化はビット完全一致・全体nps+12.90%で採用しmain統合（レベル追加なし）。診断はLv19基準で再測し、静止探索TTはnps+7.81%で速度ゲート通過、LMPは全閾値でゲート通過（閾値8でcover実削減64.894%・alpha取りこぼし0.3601%・mate水準0件）、stand_pat／詰み1手順序はnps−11.45%でコストゲート不通過。分岐A（LMP単独・大きい試み段、閾値8）で判定し、選別20局13勝1分6敗・67.5%で通過、本判定（300ms SPRT H0 0/H1+35上限1,000局、Mac逐次）227局133勝2分92敗・得点率59.0%・LLR +3.007でH1に到達し**Lv20として採用**。無効局0、判定基準はLv19+段階0対Lv20+段階0で差分はLMPのみ、重みはLv19コピー。大きい段のため小さい採用群はLv18起点で2/3件のまま、群再検証は発動しない。静止探索TTは束ね相手を探す材料として記録 |
| [EXP-0062](experiments/0062-round51-qsearch-tt-bundle.md) | 2026-12-23 | kept | search, quiescence, tt, see, diagnosis, sprt | ラウンド51（静止探索TT＋S2束ね、小さい改良段・部品数2）： 束ね相手はLv20基準の影診断でS2（SEE≤-200の非王手取る手省略、alpha更新率0.5943%・mate水準0件・cover部分木13.79%）がゲート通過し分岐2を確定（D-nearも通過したが優先順位で材料、singular extension到達率は材料のみ）。ミューテーション1,160件はcaught985・missed104で候補差分内missed1件はテスト追加で固定。判定（Mac）は選別20局11勝9敗・55.0%、一次（固定60k、H1+15）812局445勝8分359敗・LLR +2.986でH1、二次（300ms非劣性）284局149勝1分134敗・LLR +2.960でH1となり採用条件成立。群再検証（Lv21対Lv18）は選別17勝3敗・85.0%、本判定（300ms、H1+35）75局54勝0分21敗・得点率72.0%・LLR +2.944でH1。無効局0。**Lv21として採用**し群確定・ベースラインLv21へ前進、小さい採用群はLv21起点で0件に数え直す。重みはLv20コピー |
| [EXP-0063](experiments/0063-round52-delta-near.md) | 2026-12-24 | rejected | search, quiescence, pruning, diagnosis, sprt | ラウンド52（D-near本命＋singular extension並行診断＋Lv21プロファイル、小さい改良段・部品数1）： Lv21影診断で有害見逃し35.52件/入口10万件・追加ノード2.56%とゲート通過し実装・判定。選別20局42.5%通過、一次固定60k上限6,000局で3028勝40分2932敗・50.80%・LLR-1.455のUNDECIDEDとなり事前宣言どおり棄却、二次へ進まず候補行を巻き戻した。最強はLv21のまま、小さい採用群はLv21起点0件。影診断ゲート通過は強さの証拠ではないことが教訓 |
| [EXP-0064](experiments/0064-round53-lmr-variable.md) | 2026-12-24 | rejected | search, lmr, diagnosis, sprt | ラウンド53（LMR削減量可変化＋capture history束ね、小さい改良段・部品数2）： 影診断ゲート通過（cover23.57%、alpha超過0.788%、capture繰り返し率95.79%）で分岐1を確定し実装・判定。選別20局7勝13敗・35.0%で40%ゲート未達となり棄却、候補行を巻き戻した。最強はLv21のまま。Round 52に続く2回連続棄却のため、方針どおり次は大きな改善を本命にする |
| [EXP-0065](experiments/0065-round54-singular-extension.md) | 2026-12-24 | discarded | search, extension, diagnosis, sprt | ラウンド54（singular extension本命、大きい試み段・部品数1）： 検証窓を絞る5設計案を影診断で比較したが、追加コスト5%以下・上限到達率10%以下・保持率80%以上・誤判定率10%以下をすべて満たす案はなかった（最接近V2はコスト2.77%も保持率79.22%・誤判定率32.58%）。事前宣言どおり実装せず材料として閉じ、次本命はNNUE分布更新を提示。最強はLv21のまま |
| [EXP-0066](experiments/0066-round55-nnue-distribution.md) | 2026-12-24 | kept | nnue, training, data, sprt | ラウンド55（NNUE分布更新、大きい試み段・学習候補1件）： Lv21新規生成のみ（一体型30k、500万局面、WDL λ=1/3、scaleはパイロット較正で1050へ再較正、Lv21重みからfine-tune、5エポック）。本生成5,429,750局面→SFEN初出で500万局面選別、候補epoch5（holdout 0.0292）。選別20局15勝5敗・75.0%、本判定（300ms、H1+35）230局135勝1分94敗・得点率58.91%・LLR +2.978でH1、無効0。**Lv22として採用**（探索構成はLv21と同一、重みのみ新規）。小さい採用群はLv21起点0/3件のまま |
| [EXP-0067](experiments/0067-round56-feature-v2-corpus.md) | 2026-12-25 | rejected | nnue, training, features, sprt | ラウンド56（特徴量v2×Round 55コーパス再学習、大きい試み段・学習候補1件、事前宣言）： EXP-0044で推定-11 Elo棄却された特徴量v2を、分布更新後の同一500万局面・同一レシピ（scale 1050、WDL λ=1/3、Lv22重みの関数保存拡張から5エポック）で再学習し対Lv22で判定する。選別20局50%以上→本判定300ms H1+35上限1,000局。小さい採用群のベースラインはLv22へ前進（Lv22起点0/3件）。結果: 選別20局8勝12敗・40.0%で50%ゲート未達、棄却確定（2026-12-26）。候補重み保存のみ、差し戻しは本人判断待ち |
| [EXP-0068](experiments/0068-round57-measure-branch.md) | 2026-12-26 | kept | search, diagnosis, performance, history, tt, sprt | ラウンド57（測ってから分岐）： 履歴衝突率は対局中蓄積20.32%でゲート通過（追い越し0%で仮説否定）、NEON経路は等価性完全一致・Mac nps +47.99%で段階0採用。履歴キー分離＋TT保存深さ整合化の束ねは選別50.0%、一次308局62.2% LLR+2.980、二次118局60.2% LLR+3.015で採用条件成立、**Lv23として採用**。小さい採用群はLv22起点2/3件 |
| [EXP-0069](experiments/0069-round58-nnue-pilot.md) | 2026-12-26 | kept | nnue, training, data, diagnosis, sprt | ラウンド58（NNUE等CPUパイロット前倒し・中間枠、事前宣言）： 本人が2026-12-26 18:50に候補1を選択。主比較は教師Lv23・B30（30k・125万局面）対D60（60k・62.5万局面）直接対決2,000局・52.5%ゲート、副次はquiet Q1（取る手+王手除外）・Q2（\|score\|>2000）・λ挑戦者1/6（基準1/3）の最大3件、スクリーニング1,000局55%→独立確認2,000局52.5%。多様性軸なし、深さ固定アームなし、負けアーム破棄、本生成上限500万局面級・傾き測定なし、学習複製なし。パイロット候補は採用せず本生成後の大きい段判定（選別50%以上→300ms H1+35上限1,000局、対Lv23）でのみ採用を決める。生成開始の時期制約なし（Mac競合解消後、移動時は蓋閉めでシャード停止・再開）。費用はNEON後概算でパイロット約13〜14時間（未実測） 結果: 主比較D60 47.03%でゲート未達（既定案30kへ）、Q1確認58.13%・λ=1/6確認66.40%が通過、Q2不採用。本生成500万局面級をQ1選別334.8万局面・λ=1/6・scale 1010で再学習し、選別60.0%→300ms SPRT 248局58.47% LLR+3.024でH1到達、Lv24として採用（2026-12-28）。Q1+λ組み合わせはパイロット未測定、学習seed単一 |

## 教訓（lessons）

| ID | 日付 | 状態 | タグ | 要約 |
|---|---|---|---|---|
| [LES-0001](lessons/0001-measurement-pitfalls.md) | 2026-11-29 | active | benchmarking | 計測の落とし穴： v10base バイナリの異常な速さ、nnue_weights.json の置き場所による評価の silent な切り替わり |
| [LES-0002](lessons/0002-static-metrics-dont-predict.md) | 2026-11-29 | active | evaluation, nnue | 静的指標（相関・損失）は対局の強さを予測しない。ラウンド 7・11〜14 の証拠の集約 |
| [LES-0003](lessons/0003-mutation-testing-baseline.md) | 2026-11-29 | active | testing, mutation | ミューテーションテストの導入（ラウンド6）と検出漏れの基準値。再実施はラウンド 7〜15 で欠落していた |
| [LES-0004](lessons/0004-mutation-rerun-2026-11-29.md) | 2026-11-30 | active | testing, mutation | 再実施の結果： テスト追加で evaluate 72→13、search 217→186、board 142→139。`#[test]` 付け忘れで実行されていなかったテストを発見 |
| [LES-0005](lessons/0005-verify-injection-empirically.md) | 2026-12-01 | active | difficulty, matches, benchmarking | 測定ラッパの注入は構成から推測せず観測で実証する： engine_lv.py の setoption 注入は match_usi が usi を送らず無言で無効だった |
| [LES-0006](lessons/0006-fixed-depth-score-not-ordering-invariant.md) | 2026-12-02 | active | search, testing | 固定深さスコアは並び替えに対して厳密には不変でない： 静止探索のデルタ剪定が α 依存のため、スコアが小幅に動く（観測 10 点） |
| [LES-0007](lessons/0007-evaluator-selection-by-level.md) | 2026-12-05 | active | difficulty, evaluation, usability | 評価器の選択は段階で決める： 重みファイルがあると Lv1〜Lv5 まで NNUE 化していた欠陥を修正し、最終段階だけが量子化 NNUE になる形にした |
