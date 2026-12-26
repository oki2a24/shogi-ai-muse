"""Round 58 パイロットシャードランナーのテスト（EXP-0069）。

偽の gen バイナリ（シェルスクリプト）を使い、完了マーカー・
スキップ・中断シャード再実行・再開回数記録・初回シャード検査・
メタデータ集計を実経路で検証する。
"""

import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

RUNNER = Path(__file__).with_name("round58_pilot.py")

FAKE_GEN = """#!/bin/sh
# 偽 gen: --out <path> に JSONL を、<path>.meta.json にメタデータを書く。
# 環境変数 FAKE_RECORDS_PER_GAME / FAKE_FAIL_SEED / FAKE_IN_CHECK で挙動を変える。
out=""; seed=""; games=""; nodes=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift 2;;
    --seed) seed="$2"; shift 2;;
    --games) games="$2"; shift 2;;
    --nodes) nodes="$2"; shift 2;;
    *) shift;;
  esac
done
if [ -n "$FAKE_FAIL_SEED" ] && [ "$seed" = "$FAKE_FAIL_SEED" ]; then
  echo "partial" > "$out"
  exit 1
fi
rpg=${FAKE_RECORDS_PER_GAME:-54}
records=$((games * rpg))
: > "$out"
i=0
while [ $i -lt $records ]; do
  echo "{\\"sfen\\": \\"x\\", \\"score\\": 0, \\"result\\": 1.0}" >> "$out"
  i=$((i+1))
done
cat > "$out.meta.json" <<EOF
{"mode": "selfplay", "teacher_level": 23, "weights": "w.json", "quantized_tail": true, "nodes": $nodes, "seed": $seed, "games": $games, "records": $records, "q1_kept": $records, "q1_rate": 1.0, "q2_kept": $records, "q2_rate": 1.0, "random_moves": 10, "adjudicated": 1, "avg_plies": 60.0, "sente_wins": 1, "draws": 0, "gote_wins": 1, "best_capture": 5, "best_promote": 2, "best_drop": 3, "best_check": 1, "in_check_records": ${FAKE_IN_CHECK:-0}}
EOF
echo "fake gen seed=$seed records=$records"
"""


class Round58PilotTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.gen = self.dir / "fake_gen.sh"
        self.gen.write_text(FAKE_GEN)
        self.gen.chmod(self.gen.stat().st_mode | stat.S_IEXEC)
        self.out = self.dir / "b30"

    def tearDown(self):
        self.tmp.cleanup()

    def run_runner(self, *args, env=None):
        full_env = dict(os.environ)
        if env:
            full_env.update(env)
        return subprocess.run(
            [sys.executable, str(RUNNER), *args],
            capture_output=True, text=True, env=full_env,
        )

    def run_arm(self, shards=3, games=2, env=None, extra=()):
        return self.run_runner(
            "run", "--arm", "b30", "--out-dir", str(self.out),
            "--gen-bin", str(self.gen), "--weights", "w.json",
            "--shards", str(shards), "--games-per-shard", str(games),
            "--workers", "2", "--expected-records-per-game", "54",
            "--expected-positions-per-minute-per-worker", "1000000",
            "--skip-rate-check", *extra, env=env,
        )

    def test_plan_shard_counts_and_seeds(self):
        result = self.run_runner("plan")
        self.assertEqual(result.returncode, 0, result.stderr)
        plan = json.loads(result.stdout)
        self.assertEqual(plan["b30"]["shards"], 462)
        self.assertEqual(plan["d60"]["shards"], 231)
        self.assertEqual(plan["b30"]["nodes"], 30000)
        self.assertEqual(plan["d60"]["nodes"], 60000)
        # seed範囲がアーム間・本生成継続分と重ならない
        self.assertLess(plan["b30"]["seed_last"], plan["b30"]["main_seed_first"])
        self.assertLess(plan["b30"]["main_seed_last"], plan["d60"]["seed_first"])
        self.assertNotIn(58001, range(plan["b30"]["seed_first"],
                                      plan["d60"]["main_seed_last"] + 1))

    def test_run_completes_and_rerun_skips(self):
        first = self.run_arm()
        self.assertEqual(first.returncode, 0, first.stderr + first.stdout)
        dones = sorted(self.out.glob("shard-*.done"))
        self.assertEqual(len(dones), 3)
        for done in dones:
            self.assertEqual(done.read_text().strip(), "108")  # 2局×54
            self.assertTrue(done.with_suffix(".jsonl").exists())
            self.assertTrue(Path(str(done.with_suffix(".jsonl")) + ".meta.json").exists())
        mtimes = {d.name: d.stat().st_mtime_ns for d in dones}
        second = self.run_arm()
        self.assertEqual(second.returncode, 0, second.stderr + second.stdout)
        self.assertIn("skip", second.stdout)
        for done in dones:
            self.assertEqual(done.stat().st_mtime_ns, mtimes[done.name])
        state = json.loads((self.out / "runner-state.json").read_text())
        self.assertEqual(state["invocations"], 2)
        self.assertEqual(state["resumes"], 1)

    def test_interrupted_shard_is_rerun(self):
        # shard 2 の seed で失敗させ、.done が付かないことを確認
        seed2 = 5810000 + 2
        first = self.run_arm(env={"FAKE_FAIL_SEED": str(seed2)})
        self.assertNotEqual(first.returncode, 0)
        self.assertFalse((self.out / "shard-0002.done").exists())
        self.assertTrue((self.out / "shard-0001.done").exists())
        # 再実行で失敗シャードだけが再生成され、全完了する
        second = self.run_arm()
        self.assertEqual(second.returncode, 0, second.stderr + second.stdout)
        self.assertEqual(len(list(self.out.glob("shard-*.done"))), 3)
        state = json.loads((self.out / "runner-state.json").read_text())
        self.assertEqual(state["resumes"], 1)

    def test_first_shard_deviation_stops(self):
        # 記録局面/局が想定54の2割以上下（30）なら停止し、残りを生成しない
        result = self.run_arm(env={"FAKE_RECORDS_PER_GAME": "30"})
        self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
        self.assertTrue((self.out / "STOPPED").exists())
        self.assertEqual(len(list(self.out.glob("shard-*.done"))), 1)
        # STOPPED がある間は再実行も拒否する
        again = self.run_arm()
        self.assertEqual(again.returncode, 3)

    def test_in_check_records_rejected(self):
        result = self.run_arm(env={"FAKE_IN_CHECK": "1"})
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(list(self.out.glob("shard-*.done"))), 0)

    def test_status_aggregates_meta(self):
        self.assertEqual(self.run_arm().returncode, 0)
        result = self.run_runner(
            "status", "--arm", "b30", "--out-dir", str(self.out),
            "--shards", "3")
        self.assertEqual(result.returncode, 0, result.stderr)
        status = json.loads(result.stdout)
        self.assertEqual(status["completed_shards"], 3)
        self.assertEqual(status["total_records"], 324)
        self.assertEqual(status["in_check_records"], 0)
        self.assertEqual(status["q1_rate"], 1.0)
        self.assertEqual(status["random_moves"], 30)
        self.assertEqual(status["resumes"], 0)


if __name__ == "__main__":
    unittest.main()
