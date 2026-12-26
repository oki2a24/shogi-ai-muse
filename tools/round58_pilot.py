#!/usr/bin/env python3
"""Round 58 NNUE等CPUパイロット（EXP-0069）のシャードランナー。

50局シャード＋完了マーカー（.done）方式。完了シャードはスキップし、
中断シャード（.doneなし）は再実行時に最初から生成し直す。同じ
コマンドの再実行がそのまま再開になるため、Macの蓋閉め（スリープ）で
止まっても、起きた後に同じコマンドを実行すれば継続できる。
再開回数は runner-state.json に記録する。

シャード数とseed割り当て（宣言で固定、結果を見て調整しない）:
  記録局面/局の想定は Round 55 実測 54.1（EXP-0066）。
  B30: 125万局面 ÷ 54.1 ÷ 50局 = 462.0 → 462シャード（23,100局、
       期待記録局面 約1,249,710）。
  D60: 62.5万局面 ÷ 54.1 ÷ 50局 = 231.0 → 231シャード（11,550局、
       期待記録局面 約624,855。60kでの記録局面/局は未実測のため
       B30と同じ54.1を仮定し、初回シャードで実測する）。
  等CPUはノード総量で担保する: B30 23,100局×30k と D60 11,550局×60k
  は、1局あたり手数が同じなら総ノードが一致する。
  seed = seed_base + shard_id。範囲はアームごと・本生成継続分まで
  予約し、重ならないようにする（発火確認 seed 58001 は範囲外）:
    B30 パイロット 5810001..5810462、本生成継続 5810463..5812000
    D60 パイロット 5820001..5820231、本生成継続 5820232..5822000

初回シャード検査（EXP-0069）: 各アームの最初の未完了シャードを
単独で生成し、記録局面/局と生成速度（局面/分/ワーカー）が想定と
2割以上ずれたら STOPPED ファイルを置いて停止する（終了コード3）。
想定速度は Round 55 実測 4,372局面/分（4並列、NEON前）に NEON
+47.99% を比例適用した約6,470局面/分、1ワーカーあたり約1,618
局面/分（B30）。D60はノード2倍のため半分の約809局面/分。
STOPPED がある間は再実行を拒否する。再開には原因を報告して判断を
受けたうえで STOPPED を手で削除すること（勝手に消さない）。

使い方（詳細は tools/round58_runbook.md）:
  round58_pilot.py plan
  round58_pilot.py run --arm b30 --out-dir ~/round58/b30 \
      --gen-bin <gen> --weights <weights.json> [--workers 4]
  round58_pilot.py status --arm b30 --out-dir ~/round58/b30
"""

import argparse
import json
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

TEACHER_LEVEL = 23
GAMES_PER_SHARD = 50
EXPECTED_RECORDS_PER_GAME = 54.1  # Round 55 実測（EXP-0066）
# Round 55: 4,372局面/分（4並列、NEON前）。NEON +47.99% 比例で
# 約6,470局面/分。1ワーカーあたり B30 約1,618、D60 は半分。
EXPECTED_RATE_PER_WORKER = {"b30": 1618.0, "d60": 809.0}
DEVIATION_LIMIT = 0.20  # 2割

ARMS = {
    "b30": {"nodes": 30000, "shards": 462, "seed_base": 5810000,
            "main_seed_last": 5812000, "target_records": 1_250_000},
    "d60": {"nodes": 60000, "shards": 231, "seed_base": 5820000,
            "main_seed_last": 5822000, "target_records": 625_000},
}


def plan():
    out = {}
    for arm, cfg in ARMS.items():
        out[arm] = {
            "nodes": cfg["nodes"],
            "shards": cfg["shards"],
            "games_per_shard": GAMES_PER_SHARD,
            "games": cfg["shards"] * GAMES_PER_SHARD,
            "target_records": cfg["target_records"],
            "expected_records": round(
                cfg["shards"] * GAMES_PER_SHARD * EXPECTED_RECORDS_PER_GAME),
            "seed_first": cfg["seed_base"] + 1,
            "seed_last": cfg["seed_base"] + cfg["shards"],
            "main_seed_first": cfg["seed_base"] + cfg["shards"] + 1,
            "main_seed_last": cfg["main_seed_last"],
            "expected_records_per_game": EXPECTED_RECORDS_PER_GAME,
            "expected_positions_per_minute_per_worker":
                EXPECTED_RATE_PER_WORKER[arm],
        }
    return out


def shard_paths(out_dir, shard_id):
    name = f"shard-{shard_id:04d}"
    return {
        "name": name,
        "tmp": out_dir / f"{name}.tmp.jsonl",
        "jsonl": out_dir / f"{name}.jsonl",
        "done": out_dir / f"{name}.done",
        "log": out_dir / f"{name}.log",
    }


def load_state(out_dir):
    path = out_dir / "runner-state.json"
    if path.exists():
        return json.loads(path.read_text())
    return {"invocations": 0, "resumes": 0, "runs": []}


def save_state(out_dir, state):
    (out_dir / "runner-state.json").write_text(
        json.dumps(state, ensure_ascii=False, indent=1) + "\n")


def verify_meta(meta, arm, seed, games):
    """シャードメタデータの整合を検証する。問題があれば文字列を返す。"""
    cfg = ARMS[arm]
    checks = [
        (meta.get("teacher_level") == TEACHER_LEVEL,
         f"teacher_level={meta.get('teacher_level')} != {TEACHER_LEVEL}"),
        (meta.get("nodes") == cfg["nodes"],
         f"nodes={meta.get('nodes')} != {cfg['nodes']}"),
        (meta.get("seed") == seed, f"seed={meta.get('seed')} != {seed}"),
        (meta.get("games") == games, f"games={meta.get('games')} != {games}"),
        (meta.get("in_check_records") == 0,
         f"in_check_records={meta.get('in_check_records')} != 0（禁止ケース）"),
        (isinstance(meta.get("records"), int) and meta["records"] > 0,
         f"records={meta.get('records')} が不正"),
    ]
    for ok, message in checks:
        if not ok:
            return message
    return None


def run_shard(args, shard_id):
    """1シャードを生成する。成功で (records, elapsed_sec)、失敗で例外。"""
    cfg = ARMS[args.arm]
    paths = shard_paths(args.out_dir, shard_id)
    seed = cfg["seed_base"] + shard_id
    cmd = [
        args.gen_bin, "selfplay",
        "--teacher-level", str(TEACHER_LEVEL),
        "--games", str(args.games_per_shard),
        "--nodes", str(cfg["nodes"]),
        "--seed", str(seed),
        "--weights", args.weights,
        "--out", str(paths["tmp"]),
    ]
    start = time.monotonic()
    with open(paths["log"], "w") as log:
        proc = subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT)
    elapsed = time.monotonic() - start
    if proc.returncode != 0:
        raise RuntimeError(
            f"{paths['name']} gen失敗 exit={proc.returncode}（{paths['log']}参照）")
    meta_path = Path(str(paths["tmp"]) + ".meta.json")
    if not meta_path.exists():
        raise RuntimeError(f"{paths['name']} メタデータがない: {meta_path}")
    meta = json.loads(meta_path.read_text())
    problem = verify_meta(meta, args.arm, seed, args.games_per_shard)
    if problem:
        raise RuntimeError(f"{paths['name']} メタデータ不整合: {problem}")
    lines = sum(1 for _ in open(paths["tmp"]))
    if lines != meta["records"]:
        raise RuntimeError(
            f"{paths['name']} 行数{lines} != meta records {meta['records']}")
    paths["tmp"].replace(paths["jsonl"])
    meta_path.replace(Path(str(paths["jsonl"]) + ".meta.json"))
    paths["done"].write_text(f"{meta['records']}\n")
    return meta["records"], elapsed


def first_shard_check(args, records, elapsed):
    """初回シャードの実測が想定と2割以上ずれたら理由を返す。"""
    per_game = records / args.games_per_shard
    expected = args.expected_records_per_game
    if abs(per_game - expected) / expected > DEVIATION_LIMIT:
        return (f"記録局面/局 {per_game:.1f} が想定 {expected} と"
                f"{abs(per_game - expected) / expected:.0%} ずれている")
    if not args.skip_rate_check and elapsed > 0:
        rate = records / (elapsed / 60.0)
        expected_rate = args.expected_positions_per_minute_per_worker
        if abs(rate - expected_rate) / expected_rate > DEVIATION_LIMIT:
            return (f"生成速度 {rate:.0f}局面/分/ワーカー が想定 "
                    f"{expected_rate:.0f} と"
                    f"{abs(rate - expected_rate) / expected_rate:.0%} ずれている")
    return None


def cmd_run(args):
    cfg = ARMS[args.arm]
    shards = args.shards or cfg["shards"]
    args.out_dir.mkdir(parents=True, exist_ok=True)
    stopped = args.out_dir / "STOPPED"
    if stopped.exists():
        print(f"STOPPED があるため開始しない: {stopped.read_text().strip()}",
              file=sys.stderr)
        print("原因を報告して判断を受けたうえで STOPPED を削除すること。",
              file=sys.stderr)
        return 3
    state = load_state(args.out_dir)
    state["invocations"] += 1
    state["resumes"] = state["invocations"] - 1
    completed_before = sum(
        1 for i in range(1, shards + 1)
        if shard_paths(args.out_dir, i)["done"].exists())
    state["runs"].append({
        "started_at": datetime.now(timezone.utc).isoformat(),
        "arm": args.arm, "shards": shards,
        "completed_before": completed_before,
    })
    save_state(args.out_dir, state)
    print(f"arm={args.arm} shards={shards} completed={completed_before} "
          f"invocations={state['invocations']} resumes={state['resumes']}")

    pending = []
    for i in range(1, shards + 1):
        if shard_paths(args.out_dir, i)["done"].exists():
            print(f"skip shard-{i:04d}")
        else:
            pending.append(i)
    if not pending:
        print("ALL_DONE")
        return 0

    # 初回シャード検査: このアームで完了がまだ無い場合のみ、
    # 最初の未完了シャードを単独で生成して想定とのずれを見る。
    if completed_before == 0 and not args.no_first_shard_check:
        first = pending.pop(0)
        try:
            records, elapsed = run_shard(args, first)
        except RuntimeError as e:
            print(str(e), file=sys.stderr)
            return 1
        print(f"done shard-{first:04d} records={records} "
              f"elapsed={elapsed:.1f}s（初回シャード）")
        problem = first_shard_check(args, records, elapsed)
        if problem:
            stopped.write_text(
                f"初回シャード検査で停止: {problem}\n"
                "EXP-0069: 本生成前に止めて報告する。\n")
            print(f"STOPPED: {problem}", file=sys.stderr)
            return 3
        print("初回シャード検査: 想定の2割以内")

    failures = []
    if pending:
        with ThreadPoolExecutor(max_workers=args.workers) as pool:
            futures = {pool.submit(run_shard, args, i): i for i in pending}
            for future, i in futures.items():
                try:
                    records, elapsed = future.result()
                    print(f"done shard-{i:04d} records={records} "
                          f"elapsed={elapsed:.1f}s")
                except RuntimeError as e:
                    failures.append(str(e))
                    print(str(e), file=sys.stderr)
    if failures:
        print(f"失敗 {len(failures)} シャード。再実行で再開できる。",
              file=sys.stderr)
        return 1
    print("ALL_DONE")
    return 0


def cmd_status(args):
    cfg = ARMS[args.arm]
    shards = args.shards or cfg["shards"]
    totals = {"records": 0, "q1_kept": 0, "q2_kept": 0, "random_moves": 0,
              "adjudicated": 0, "sente_wins": 0, "draws": 0, "gote_wins": 0,
              "best_capture": 0, "best_promote": 0, "best_drop": 0,
              "best_check": 0, "in_check_records": 0}
    completed = 0
    problems = []
    for i in range(1, shards + 1):
        paths = shard_paths(args.out_dir, i)
        if not paths["done"].exists():
            continue
        completed += 1
        meta_path = Path(str(paths["jsonl"]) + ".meta.json")
        if not meta_path.exists():
            problems.append(f"shard-{i:04d} メタデータがない")
            continue
        meta = json.loads(meta_path.read_text())
        problem = verify_meta(meta, args.arm, cfg["seed_base"] + i,
                              meta.get("games"))
        if problem:
            problems.append(f"shard-{i:04d} {problem}")
        for key in totals:
            totals[key] += meta.get(key, 0)
    state = load_state(args.out_dir)
    records = totals["records"]
    status = {
        "arm": args.arm,
        "shards": shards,
        "completed_shards": completed,
        "total_records": records,
        "target_records": cfg["target_records"],
        "q1_rate": totals["q1_kept"] / records if records else None,
        "q2_rate": totals["q2_kept"] / records if records else None,
        "random_moves": totals["random_moves"],
        "adjudicated": totals["adjudicated"],
        "sente_wins": totals["sente_wins"],
        "draws": totals["draws"],
        "gote_wins": totals["gote_wins"],
        "best_capture": totals["best_capture"],
        "best_promote": totals["best_promote"],
        "best_drop": totals["best_drop"],
        "best_check": totals["best_check"],
        "in_check_records": totals["in_check_records"],
        "invocations": state["invocations"],
        "resumes": state["resumes"],
        "problems": problems,
    }
    print(json.dumps(status, ensure_ascii=False, indent=1))
    return 1 if problems or totals["in_check_records"] != 0 else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("plan", help="シャード数・seed割り当てを表示")
    run = sub.add_parser("run", help="シャード生成（再実行が再開）")
    run.add_argument("--arm", choices=sorted(ARMS), required=True)
    run.add_argument("--out-dir", type=Path, required=True)
    run.add_argument("--gen-bin", required=True)
    run.add_argument("--weights", required=True)
    run.add_argument("--workers", type=int, default=4)
    run.add_argument("--shards", type=int, default=0,
                     help="既定は宣言のシャード数。試行時のみ上書き")
    run.add_argument("--games-per-shard", type=int, default=GAMES_PER_SHARD)
    run.add_argument("--expected-records-per-game", type=float,
                     default=EXPECTED_RECORDS_PER_GAME)
    run.add_argument("--expected-positions-per-minute-per-worker",
                     type=float, default=0,
                     help="既定はアーム別の想定速度")
    run.add_argument("--skip-rate-check", action="store_true",
                     help="初回シャードの速度検査だけを省く（試行用）")
    run.add_argument("--no-first-shard-check", action="store_true",
                     help="初回シャード検査を省く（試行用。本生成では使わない）")
    status = sub.add_parser("status", help="完了数とカウンタ集計")
    status.add_argument("--arm", choices=sorted(ARMS), required=True)
    status.add_argument("--out-dir", type=Path, required=True)
    status.add_argument("--shards", type=int, default=0)
    args = parser.parse_args()
    if args.command == "plan":
        print(json.dumps(plan(), ensure_ascii=False, indent=1))
        return 0
    if args.command == "run":
        if not args.expected_positions_per_minute_per_worker:
            args.expected_positions_per_minute_per_worker = \
                EXPECTED_RATE_PER_WORKER[args.arm]
        return cmd_run(args)
    return cmd_status(args)


if __name__ == "__main__":
    sys.exit(main())
