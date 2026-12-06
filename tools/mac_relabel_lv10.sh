#!/bin/bash
# Mac 用ジョブ：Lv10 を教師に round18 コーパスの 240,001〜1,440,000 行目
# （1,200,000 局面）を 30k ノードでリラベルする（朝の協力パッケージ）。
#
# 使い方（Mac の ~/shogi-ai-muse で）:
#   git pull
#   bash tools/mac_relabel_lv10.sh
# 完了したシャードは再実行時にスキップされるため、中断しても
# 同じコマンドで再開できる。出力は mac-out/ に置かれる。
# 成果物はデータ用ブランチで戻す（手順は PLAN の夜間総括参照）。
#
# 注意：コーパス本体（tools/data/）は git 管理外のため、対象スライスは
# データ用ブランチ data/round23-mac の round23-data/ から取得する。
# スライスの行数が 1,200,000 でなければ異常終了する（空データで
# 静かに成功してしまう事故の再発防止）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

TOTAL=1200000
SHARD=300000
mkdir -p mac-out
slice_lines=0
[ -f mac-out/slice.jsonl ] && slice_lines=$(wc -l < mac-out/slice.jsonl)
if [ "$slice_lines" -ne $TOTAL ]; then
  rm -f mac-out/slice.jsonl
  git fetch origin data/round23-mac
  : > mac-out/slice.jsonl
  for i in 0 1 2 3; do
    git show "origin/data/round23-mac:round23-data/round23_slice_shard${i}.jsonl.gz" \
      | gunzip >> mac-out/slice.jsonl
  done
fi
if [ "$(wc -l < mac-out/slice.jsonl)" -ne $TOTAL ]; then
  echo "ERROR: slice line count mismatch" >&2
  exit 1
fi
(cd rust && cargo build --release)

run_shard() {
  i=$1
  off=$((i * SHARD))
  out="mac-out/relabeled_lv10_shard${i}.jsonl"
  if [ -f "$out" ] && [ "$(wc -l < "$out")" -ge 285000 ]; then
    echo "shard $i: skip (done)"
    return
  fi
  echo "shard $i: start"
  rust/target/release/relabel --data mac-out/slice.jsonl --out "$out" \
    --nodes 30000 --offset "$off" --limit $SHARD \
    --weights weights/nnue_weights_lv10.json 2> "mac-out/relabel_lv10_shard${i}.log"
  echo "shard $i: done $(wc -l < "$out") lines"
}
run_shard 0 &
run_shard 1 &
run_shard 2 &
run_shard 3 &
wait
cat mac-out/relabeled_lv10_shard0.jsonl mac-out/relabeled_lv10_shard1.jsonl \
    mac-out/relabeled_lv10_shard2.jsonl mac-out/relabeled_lv10_shard3.jsonl \
    > mac-out/round23_corpus.jsonl
echo "ALL_DONE: $(wc -l < mac-out/round23_corpus.jsonl) positions"
