#!/bin/bash
# Mac 用パイロット計測：Lv11 リラベルの実測スループットを測る。
#
# 136M 局面コーパス（mac-out/selfplay26/）の wave0 の 4 shard から
# 先頭 12,500 行ずつ、計 50,000 局面を取り、Lv11 を教師に 30k ノードで
# リラベルする。本番（数百万局面）の規模と所要時間を見積もるための
# 計測であり、成果物そのものは使わない。
#
# 使い方（Mac の ~/shogi-ai-muse で）:
#   git pull
#   bash tools/mac_pilot_relabel_lv11.sh
# 出力の PILOT_DONE 行（総所要時間と positions/min）を Muse に渡す。
# 完了したシャードは再実行時にスキップされる。
# 検証用に PILOT_PER_SHARD で 1 shard あたりの局面数を上書きできる。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

PER_SHARD=${PILOT_PER_SHARD:-12500}
TOTAL=$((PER_SHARD * 4))
WEIGHTS=weights/nnue_weights_lv11.json
mkdir -p mac-out/pilot

if [ ! -f "$WEIGHTS" ]; then
  echo "ERROR: $WEIGHTS がありません。git pull で最新を取得してください" >&2
  exit 1
fi
for i in 0 1 2 3; do
  if [ ! -f "mac-out/selfplay26/wave0_shard${i}.jsonl" ]; then
    echo "ERROR: mac-out/selfplay26/wave0_shard${i}.jsonl がありません" >&2
    exit 1
  fi
done

sample=mac-out/pilot/sample.jsonl
if [ ! -f "$sample" ] || [ "$(wc -l < "$sample")" -ne $TOTAL ]; then
  : > "$sample"
  for i in 0 1 2 3; do
    head -n "$PER_SHARD" "mac-out/selfplay26/wave0_shard${i}.jsonl" >> "$sample"
  done
fi
if [ "$(wc -l < "$sample")" -ne $TOTAL ]; then
  echo "ERROR: sample line count mismatch" >&2
  exit 1
fi
echo "sample: $TOTAL positions"

(cd rust && cargo build --release)

run_shard() {
  i=$1
  off=$((i * PER_SHARD))
  out="mac-out/pilot/relabeled_lv11_shard${i}.jsonl"
  if [ -f "$out" ] && [ "$(wc -l < "$out")" -eq $PER_SHARD ]; then
    echo "shard $i: skip (done)"
    return
  fi
  s=$(date +%s)
  echo "shard $i: start"
  rust/target/release/relabel --data "$sample" --out "$out" \
    --nodes 30000 --offset "$off" --limit $PER_SHARD \
    --weights $WEIGHTS 2> "mac-out/pilot/relabel_lv11_shard${i}.log"
  e=$(date +%s)
  echo "shard $i: done $(wc -l < "$out") lines in $((e - s))s"
}
start=$(date +%s)
run_shard 0 &
run_shard 1 &
run_shard 2 &
run_shard 3 &
wait
end=$(date +%s)
elapsed=$((end - start))
echo "PILOT_DONE: $TOTAL positions in ${elapsed}s = $((TOTAL * 60 / elapsed)) positions/min"
