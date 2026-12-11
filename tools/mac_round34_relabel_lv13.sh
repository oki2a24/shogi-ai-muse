#!/bin/bash
# Mac 用ジョブ（ラウンド34）：選別済み新規500万局面を Lv13 を教師に
# 30k ノードでリラベルする。
#
# 前提（Mac の muse アカウント、~/shogi-ai-muse で）:
#   git pull
#   mac-out/round34/selected.jsonl に選別済みファイル（500万行）を配置
#     （VM で選別し scp 転送したもの。sha256 は diag/round34/STATE.md）
# 使い方:
#   bash tools/mac_round34_relabel_lv13.sh
# 完了したシャードは再実行時にスキップされるため、中断しても
# 同じコマンドで再開できる。出力は mac-out/round34/ に置かれる。
# ALL_DONE を確認したら round34_corpus.jsonl を VM へ scp で戻す。
#
# 検証用に ROUND34_TOTAL で総局面数を上書きできる（4 で割り切れる
# こと）。選別ファイルの行数が総数と一致しなければ異常終了する。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

TOTAL=${ROUND34_TOTAL:-5000000}
if [ $((TOTAL % 4)) -ne 0 ]; then
  echo "ERROR: ROUND34_TOTAL must be divisible by 4" >&2
  exit 1
fi
SHARD=$((TOTAL / 4))
WEIGHTS=weights/nnue_weights_lv13.json
mkdir -p mac-out/round34

if [ ! -f "$WEIGHTS" ]; then
  echo "ERROR: $WEIGHTS がありません。git pull で最新を取得してください" >&2
  exit 1
fi
selected=mac-out/round34/selected.jsonl
if [ ! -f "$selected" ]; then
  echo "ERROR: $selected がありません。VM から scp で転送してください" >&2
  exit 1
fi
if [ "$(wc -l < "$selected")" -ne $TOTAL ]; then
  echo "ERROR: selected line count mismatch (expected $TOTAL)" >&2
  exit 1
fi
echo "selected: $TOTAL positions"
shasum -a 256 "$selected"

(cd rust && cargo build --release)
if [ ! -x rust/target/release/relabel ]; then
  echo "ERROR: rust/target/release/relabel がありません" >&2
  exit 1
fi

run_shard() {
  i=$1
  off=$((i * SHARD))
  out="mac-out/round34/relabeled_lv13_shard${i}.jsonl"
  if [ -f "$out" ] && [ "$(wc -l < "$out")" -eq $SHARD ]; then
    echo "shard $i: skip (done)"
    return
  fi
  s=$(date +%s)
  echo "shard $i: start"
  rust/target/release/relabel --data "$selected" --out "$out" \
    --nodes 30000 --offset "$off" --limit $SHARD \
    --weights $WEIGHTS 2> "mac-out/round34/relabel_lv13_shard${i}.log"
  e=$(date +%s)
  lines=$(wc -l < "$out")
  echo "shard $i: done $lines lines in $((e - s))s"
  if [ "$lines" -ne $SHARD ]; then
    echo "ERROR: shard $i line count $lines != $SHARD" >&2
    exit 1
  fi
}
run_shard 0 &
run_shard 1 &
run_shard 2 &
run_shard 3 &
wait
cat mac-out/round34/relabeled_lv13_shard0.jsonl \
    mac-out/round34/relabeled_lv13_shard1.jsonl \
    mac-out/round34/relabeled_lv13_shard2.jsonl \
    mac-out/round34/relabeled_lv13_shard3.jsonl \
    > mac-out/round34/round34_corpus.jsonl
echo "ALL_DONE: $(wc -l < mac-out/round34/round34_corpus.jsonl) positions"
shasum -a 256 mac-out/round34/round34_corpus.jsonl
