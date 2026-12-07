"""tools/match_sprt.py のユニットテスト（純粋な関数だけを対象にする）。

実行: python3 -m unittest discover -s tools -p 'test_*.py'
"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))

import match_sprt


class TestAssignment(unittest.TestCase):
    def test_pairs_share_opening_and_swap_colors(self):
        # why: ペア化の核は「同じ局面を A 先手・A 後手で2局指す」
        # こと。割当てがこの順序を守らなければ分散削減にならない
        got = [match_sprt.game_assignment(g, 3) for g in range(7)]
        self.assertEqual(got, [(0, True), (0, False),
                               (1, True), (1, False),
                               (2, True), (2, False),
                               (0, True)])

    def test_result_mapping_from_winner(self):
        # why: play_game の勝者表記（A/B/draw）を A 視点の
        # W/L/D へ正しく写すことが SPRT 投入の契約
        self.assertEqual(match_sprt.result_from_winner("A"), "W")
        self.assertEqual(match_sprt.result_from_winner("B"), "L")
        self.assertEqual(match_sprt.result_from_winner("draw"), "D")


class TestOpeningsAndState(unittest.TestCase):
    def test_load_openings_skips_comments_and_blanks(self):
        # why: 局面集ファイルのコメント行・空行を局面と誤読しないこと
        with tempfile.NamedTemporaryFile(
                "w", suffix=".txt", delete=False) as f:
            f.write("# コメント\n\nsfen1 b - 1\n# 途中\nsfen2 w - 2\n")
            path = f.name
        try:
            self.assertEqual(match_sprt.load_openings(path),
                             ["sfen1 b - 1", "sfen2 w - 2"])
        finally:
            os.unlink(path)

    def test_restore_rebuilds_counts_and_next_index(self):
        # why: 再起動後の再開では、記録済み結果から SPRT の数と
        # 次の局番号が正確に戻らなければならない
        lines = [
            {"game": 1, "opening": 0, "a_sente": True, "result": "W"},
            {"game": 2, "opening": 0, "a_sente": False, "result": "D"},
            {"game": 3, "opening": 1, "a_sente": True, "result": "L"},
        ]
        s, next_index = match_sprt.restore(lines, 0, 35, 0.05, 0.05)
        self.assertEqual((s.wins, s.draws, s.losses), (1, 1, 1))
        self.assertEqual(next_index, 3)


if __name__ == "__main__":
    unittest.main()
