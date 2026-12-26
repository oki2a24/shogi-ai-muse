# Round 58 パイロット生成 runbook（EXP-0069）

3か月後の自分が読んでも実行できる手順書。宣言の凍結条件は
`docs/history/experiments/0069-round58-nnue-pilot.md` が正で、本書は
その実行手順である。生成開始には本人の開始指示とMac競合の解消が
要る。Lv24確定・main統合・pushは本人判断で、本書の範囲外。

## 設計の要約（固定済み、結果を見て変えない）

- 教師はLv23（`--teacher-level 23` と `--weights
  weights/nnue_weights_lv23.json` を明示。重みmd5は
  `b1f8568580879bc8f8a51b8bb1f3d23e`、初期局面eval +13が読込確認）。
- B30: 30kノード/手、462シャード×50局＝23,100局、期待約124.97万局面。
- D60: 60kノード/手、231シャード×50局＝11,550局、期待約62.49万局面。
- シャード数は記録局面/局の想定54.1（Round 55実測）から算出した
  （125万÷54.1÷50=462.0、62.5万÷54.1÷50=231.0）。等CPUはノード
  総量で担保する。
- seed = seed_base + shard_id。B30は5810001..5810462（本生成継続は
  5810463..5812000を予約）、D60は5820001..5820231（継続は
  5820232..5822000を予約）。範囲は重ならない。発火確認に使った
  seed 58001は範囲外。
- ランナーは `tools/round58_pilot.py`。完了シャード（`.done`あり）は
  スキップ、中断シャードは再実行で最初から生成し直す。同じコマンドの
  再実行がそのまま再開であり、再開回数は出力先の
  `runner-state.json` に記録される。
- 初回シャード検査: 各アーム最初のシャードを単独生成し、記録局面/局
  （想定54.1）と生成速度（想定 B30約1,618・D60約809局面/分/ワーカー。
  Round 55実測4,372局面/分・4並列にNEON +47.99%を比例適用した概算）が
  想定と2割以上ずれたら、ランナーが `STOPPED` を置いて終了コード3で
  止まる。**STOPPEDを勝手に消さない。** ずれを報告して判断を受けて
  から削除し、再実行する。

## 0. 開始前の順序付け（競合回避）

1. 本人の生成開始指示があること。
2. Mac競合がないこと: 要将棋深さ5診断、リーグ振り返り解析、その他の
   時間測定・対局判定がMacで動いていないことを確認する。生成は
   固定ノードで時間測定ではないが、Mac長時間占有として順序を守る。
   競合があれば開始せず、空きを待つ。
3. MacがAC電源であること（`pmset -g batt` で確認）。
4. 接続・作業はチャットで報告する（Mac作業の約束）。

## 1. Macへの転送（バッチ化・SHA照合）

VM側でブランチ `round58-nnue-pilot` のbundleを作り、転送＋SHA照合＋
展開をなるべく1回のSSHにまとめる。SSHは必ず
`~/workspace/scripts/mac-ssh.sh "<remote command>"` を使う
（手組み禁止。proxyport 3130を機械的に固定するため）。
stdin転送は空で届く前例があるため、ファイル転送は確立済みの
バッチ方式を使い、転送後にMac側でSHA-256を照合する。

Mac側の配置（museホーム内のみ）:

- リポジトリ: `~/round58/repo`（ブランチ round58-nnue-pilot）
- 出力: `~/round58/b30`、`~/round58/d60`
- ログ: `~/round58/b30.log`、`~/round58/d60.log`

転送後にMac側で確認する:

```sh
cd ~/round58/repo && git log --oneline -3 && git status --short
md5 weights/nnue_weights_lv23.json   # b1f8568580879bc8f8a51b8bb1f3d23e
```

## 2. ビルドと開始前チェック（Mac）

```sh
cd ~/round58/repo/rust && cargo build --release --bin gen --bin nnue_eval
shasum -a 256 target/release/gen        # 教師バイナリSHA-256を記録する
echo "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1" \
  | ./target/release/nnue_eval ../weights/nnue_weights_lv23.json
# 出力が 13 であること（0なら重み未読込。配置とパスを確認する）
python3 ../tools/round58_pilot.py plan  # シャード数・seed範囲の目視確認
```

教師バイナリSHA-256、重みmd5、初期eval +13、元コミットを
`~/workspace/diag/round58/STATE.md` とEXP-0069へ記録する。
再開・追加生成では同じバイナリを使う。変わる場合は記録を追加し、
シャード範囲と対応付ける。

## 3. 生成の開始（herdrセッション内、caffeinate付き）

Mac作業はherdrセッション `muse` のpane `w1:p1` 内で行う。
複雑なコマンドはスクリプトファイルにしてから `pane run` で実行する。

```sh
# Mac側 ~/round58/run_b30.sh
#!/bin/zsh
cd ~/round58/repo
caffeinate -i python3 tools/round58_pilot.py run --arm b30 \
  --out-dir ~/round58/b30 \
  --gen-bin ~/round58/repo/rust/target/release/gen \
  --weights ~/round58/repo/weights/nnue_weights_lv23.json \
  --workers 4 2>&1 | tee -a ~/round58/b30.log
echo "B30_EXIT=$?"
```

D60は `--arm d60 --out-dir ~/round58/d60` に替えた同型スクリプト。
並列数は4（Round 55と同じ。速度想定の前提でもある）。
B30とD60は同時実行せず、片方ずつ回す（初回シャード検査を
アームごとに独立に効かせるため。順序はどちらが先でもよい）。

開始直後に確認する:

- 初回シャードが完了し「初回シャード検査: 想定の2割以内」と出ること。
  STOPPEDで止まったら、ずれの数値を報告して判断を仰ぐ。
- `gen` プロセスが4本動いていること（`pgrep -fl gen`）。
- 最初の `.meta.json` で teacher_level=23、nodes（B30=30000/
  D60=60000）、seed、in_check_records=0 を目視確認すること。

## 4. 停止・蓋閉め・再開

- 移動時はMacの蓋を閉めてよい。スリープで生成は止まり、進行中
  シャード（最大4件、約10分相当）は失われるが、完了シャードは
  `.done` で保全される。
- 意図的に止める場合はpaneでCtrl-C、または `pkill -x gen` と
  ランナー停止。止めた事実と完了シャード数を記録する。
- 再開は同じスクリプト（同じコマンド）を再実行するだけ。完了
  シャードはスキップされ、中断シャードは同じseedで再生成される
  （決定的seedのため、再生成結果は同一になる）。再開回数は
  `runner-state.json` の resumes に記録される。
- 再開のたびに、教師バイナリSHA-256・重みmd5・初期eval +13が
  開始時と一致することを確認する（バイナリを再ビルドしたら
  SHAが変わるため、再ビルドした場合は記録を追加する）。

## 5. 進捗確認と整合チェック

```sh
cd ~/round58/repo
python3 tools/round58_pilot.py status --arm b30 --out-dir ~/round58/b30
python3 tools/round58_pilot.py status --arm d60 --out-dir ~/round58/d60
ls ~/round58/b30/*.done | wc -l    # 462で完了
ls ~/round58/d60/*.done | wc -l    # 231で完了
```

statusはメタデータを集計し、記録局面数、Q1/Q2保持率、ランダム手
発火、裁定打ち切り、勝敗分布、属性内訳、in_check_records（0で
あること）、再開回数、problems（メタデータ不整合）を出す。
problemsが空でなく、またはin_check_recordsが0でなければ止めて報告する。
生成中も定期的にstatusを見て、カウンタが妥当な範囲にあることを確認する。

完了条件: 両アームで `ALL_DONE` が出て、statusのcompleted_shardsが
462/231、problemsが空、in_check_records=0。

## 6. 持ち帰り

1. Mac側でアーカイブし、SHA-256を取る:
   `cd ~/round58 && tar czf round58-pilot.tar.gz b30 d60 && shasum -a 256 round58-pilot.tar.gz`
2. 確立済みのバッチ転送でVMへ持ち帰り、SHA-256一致を照合する。
3. VM側で展開し、statusを再実行してMac側の集計と一致することを確認する。
4. 結果（記録局面数、Q1/Q2保持率、生成速度実測、再開回数）を
   STATE.mdとEXP-0069へ記録する。

## 7. その後（本書の範囲外だが順序だけ）

scale較正（Lv23分布、一度だけ）→ 学習（全アーム同一条件、λは
{1/6, 1/3}）→ 主比較2,000局・副次スクリーニング → 必要なら確認
対局 → 反映規則で本生成設計を決める → 本生成（勝ちアームの
シャードを先頭分に再利用、seedは予約範囲の継続分を使う）→
大きい段判定。判定対局は時間測定の集中運用とし、他の測定と
競合させない。

## 注意

- `--shards` / `--games-per-shard` / `--skip-rate-check` /
  `--no-first-shard-check` はVM試行専用の上書きであり、本生成では
  使わない（宣言の規模を結果を見て調整しないため）。
- 試行データ（VMの `/tmp/round58-trial` 等）はパイロットデータに
  混ぜない。
- Lishogiボットに触れない。認証情報をMacに置かない。
  作業はmuseホーム内のみ。破壊的操作は事前にチャットで確認する。
