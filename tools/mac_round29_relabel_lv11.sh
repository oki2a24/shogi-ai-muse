#!/bin/bash
# Mac 用ジョブ（ラウンド29）：136M 局面コーパスから重複のない
# 500 万局面を選別し、Lv11 を教師に 30k ノードでリラベルする。
#
# 使い方（Mac の ~/shogi-ai-muse で）:
#   git pull
#   bash tools/mac_round29_relabel_lv11.sh
# 完了したシャードは再実行時にスキップされるため、中断しても
# 同じコマンドで再開できる。出力は mac-out/round29/ に置かれる。
# 成果物の戻し方は ALL_DONE を確認してから Muse が案内する。
#
# 検証用に ROUND29_TOTAL で総局面数を上書きできる（4 で割り切れる
# こと）。選別は tools/mac_round29_select.py が行い、選別結果が
# 目標件数と一致しなければ異常終了する。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

TOTAL=${ROUND29_TOTAL:-5000000}
if [ $((TOTAL % 4)) -ne 0 ]; then
  echo "ERROR: ROUND29_TOTAL must be divisible by 4" >&2
  exit 1
fi
SHARD=$((TOTAL / 4))
WEIGHTS=weights/nnue_weights_lv11.json
mkdir -p mac-out/round29

if [ ! -f "$WEIGHTS" ]; then
  echo "ERROR: $WEIGHTS がありません。git pull で最新を取得してください" >&2
  exit 1
fi
if ! ls mac-out/selfplay26/*.jsonl > /dev/null 2>&1; then
  echo "ERROR: mac-out/selfplay26/*.jsonl がありません" >&2
  exit 1
fi

selected=mac-out/round29/selected.jsonl
if [ ! -f "$selected" ] || [ "$(wc -l < "$selected")" -ne $TOTAL ]; then
  SELECT_TARGET=$TOTAL python3 tools/mac_round29_select.py
fi
if [ "$(wc -l < "$selected")" -ne $TOTAL ]; then
  echo "ERROR: selected line count mismatch" >&2
  exit 1
fi
echo "selected: $TOTAL positions"

(cd rust && cargo build --release)

run_shard() {
  i=$1
  off=$((i * SHARD))
  out="mac-out/round29/relabeled_lv11_shard${i}.jsonl"
  if [ -f "$out" ] && [ "$(wc -l < "$out")" -eq $SHARD ]; then
    echo "shard $i: skip (done)"
    return
  fi
  s=$(date +%s)
  echo "shard $i: start"
  rust/target/release/relabel --data "$selected" --out "$out" \
    --nodes 30000 --offset "$off" --limit $SHARD \
    --weights $WEIGHTS 2> "mac-out/round29/relabel_lv11_shard${i}.log"
  e=$(date +%s)
  echo "shard $i: done $(wc -l < "$out") lines in $((e - s))s"
}
run_shard 0 &
run_shard 1 &
run_shard 2 &
run_shard 3 &
wait
cat mac-out/round29/relabeled_lv11_shard0.jsonl \
    mac-out/round29/relabeled_lv11_shard1.jsonl \
    mac-out/round29/relabeled_lv11_shard2.jsonl \
    mac-out/round29/relabeled_lv11_shard3.jsonl \
    > mac-out/round29/round29_corpus.jsonl
echo "ALL_DONE: $(wc -l < mac-out/round29/round29_corpus.jsonl) positions"
