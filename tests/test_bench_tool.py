"""tools/bench.py の回帰テスト。

why: エンジンが USI の info 行を出すようになった際、bench.py が
最初の info 行を bestmove と誤認して壊れた（計測時間も bestmove
表示も誤る）。再発防止のため、info 行を先に出す偽エンジンで
bestmove を正しく拾うことを固定する。
"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "tools"))

import bench

FAKE_ENGINE = """
import sys
for line in sys.stdin:
    if line.startswith("go"):
        print("info depth 1 nodes 100 time 0 score cp 10 pv 7g7f", flush=True)
        print("info depth 2 nodes 500 time 1 score cp 20 pv 7g7f 3c3d", flush=True)
        print("bestmove 7g7f", flush=True)
    elif line.startswith("quit"):
        break
"""


class TestBenchRun(unittest.TestCase):
    # why: info 行が bestmove より先に出ても、計測対象は
    # bestmove 行でなければならない。
    def test_run_skips_info_lines(self):
        with tempfile.NamedTemporaryFile(
            "w", suffix=".py", delete=False
        ) as f:
            f.write(FAKE_ENGINE)
            path = f.name
        try:
            move, elapsed = bench.run(
                f"{sys.executable} {path}", "position startpos"
            )
        finally:
            os.unlink(path)
        self.assertEqual(move, "bestmove 7g7f")
        self.assertGreaterEqual(elapsed, 0)


if __name__ == "__main__":
    unittest.main()
