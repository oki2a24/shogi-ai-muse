"""tools/match_usi.py のユニットテスト。

実行: python3 -m unittest discover -s tools -p 'test_*.py'
"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import match_usi
from shogi_ai.board import STARTPOS_SFEN


class FakeEngine:
    """決まった bestmove を返すだけのエンジン代役。"""

    def __init__(self, usi):
        self.usi = usi

    def bestmove(self, moves_usi, movetime, start_sfen=None):
        """固定の手を返す。"""
        return self.usi, None


class TestPlayGameEndings(unittest.TestCase):
    def test_nyugyoku_declaration_wins_for_declarer(self):
        # why: 入玉宣言は USI では bestmove win で伝わり、宣言した側の
        # 勝ちになる。未処理だと手のパースで落ち、対局判定全体が
        # 異常終了する（Round 48 一次判定 744 局時点で発生）。
        records = []
        winner, plies = match_usi.play_game(
            FakeEngine("win"), FakeEngine("resign"),
            a_is_sente=True, seed=0, movetime="n60000",
            records=records, game_no=1, name_a="A", name_b="B",
            start_sfen=STARTPOS_SFEN)
        self.assertEqual((winner, plies), ("A", 0))

    def test_resign_loses_for_resigner(self):
        # why: 投了 bestmove resign は投了した側の負けとして
        # 従来どおり処理されることの固定。
        records = []
        winner, plies = match_usi.play_game(
            FakeEngine("resign"), FakeEngine("win"),
            a_is_sente=True, seed=0, movetime="n60000",
            records=records, game_no=1, name_a="A", name_b="B",
            start_sfen=STARTPOS_SFEN)
        self.assertEqual((winner, plies), ("B", 0))


if __name__ == "__main__":
    unittest.main()
