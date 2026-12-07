#!/bin/bash
# Mac 用ジョブ：Lv10（現行最強・量子化NNUE）を教師に自己対局コーパスを
# 生成する（ラウンド26「容量」向けの夜間協力パッケージ）。
#
# 使い方（Mac の ~/shogi-ai-muse で）:
#   git pull
#   bash tools/mac_selfplay_lv10.sh
# ウェーブ単位でシャードを生成し続けるので、朝に Ctrl+C で止めてよい。
# 完了したシャード（ログに "done:" があるもの）は再実行時にスキップ
# されるため、中断しても同じコマンドで再開できる。出力は
# mac-out/selfplay26/ に置かれる。
# 成果物はデータ用ブランチで戻す（手順は朝の報告参照）。
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

SHARDS=${SHARDS:-8}
GAMES=500
NODES=3000
OUTDIR=mac-out/selfplay26
mkdir -p "$OUTDIR"

(cd rust && cargo build --release) || exit 1
GEN=rust/target/release/gen
WEIGHTS=weights/nnue_weights_lv10.json

wave=0
while true; do
  pids=()
  for i in $(seq 0 $((SHARDS - 1))); do
    seed=$((260000 + wave * 1000 + i))
    out="$OUTDIR/wave${wave}_shard${i}.jsonl"
    log="$OUTDIR/wave${wave}_shard${i}.log"
    if [ -f "$log" ] && grep -q "done:" "$log"; then
      echo "wave $wave shard $i: skip (done)"
      continue
    fi
    echo "wave $wave shard $i: start (seed $seed)"
    "$GEN" selfplay --games $GAMES --nodes $NODES --seed "$seed" \
      --out "$out" --weights "$WEIGHTS" > "$log" 2>&1 &
    pids+=($!)
  done
  for p in "${pids[@]}"; do wait "$p"; done
  total=$(cat "$OUTDIR"/wave*_shard*.jsonl 2>/dev/null | wc -l)
  echo "wave $wave complete: total positions so far = $total"
  wave=$((wave + 1))
done
