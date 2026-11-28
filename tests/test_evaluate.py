"""静的評価関数のテスト。"""

import unittest

from shogi_ai.board import Board
from shogi_ai.evaluate import evaluate


class TestEvaluate(unittest.TestCase):
    """評価関数の公開された振る舞い（大小関係と対称性）を検証する。"""

    def test_startpos_is_zero(self):
        # why: 完全に対称な初期局面が0でないと、先後どちらかへ偏った評価になっているため
        board = Board.from_sfen(
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
        )
        self.assertEqual(evaluate(board), 0)

    def test_extra_pawn_is_positive_for_sente(self):
        # why: 駒得が評価に反映されなければ、探索が駒を取りに行けなくなるため
        board = Board.from_sfen("4k4/9/9/9/4P4/9/9/9/4K4 b - 1")
        self.assertGreater(evaluate(board), 0)

    def test_extra_pawn_is_negative_for_gote(self):
        # why: 先手視点の符号規約が逆だと、探索全体の判断が反転してしまうため
        board = Board.from_sfen("4k4/9/9/9/4p4/9/9/9/4K4 b - 1")
        self.assertLess(evaluate(board), 0)

    def test_hand_piece_adds_value(self):
        # why: 持ち駒は打てる自由度分だけ価値があり、評価に現れる必要があるため
        with_hand = Board.from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1")
        without = Board.from_sfen("4k4/9/9/9/9/9/9/9/4K4 b - 1")
        self.assertGreater(evaluate(with_hand), evaluate(without))

    def test_promoted_bishop_beats_plain_bishop(self):
        # why: 成りによる価値の増加を拾えないと、有利な成り込みを探索が選ばなくなるため
        plain = Board.from_sfen("4k4/9/9/9/4B4/9/9/9/4K4 b - 1")
        promoted = Board.from_sfen("4k4/9/9/9/4+B4/9/9/9/4K4 b - 1")
        self.assertGreater(evaluate(promoted), evaluate(plain))

    def test_rook_activity_scores_higher_in_center(self):
        # why: 大駒の利きの広さを評価できないと、働いていない大駒を放置してしまうため
        center = Board.from_sfen("4k4/9/9/9/4R4/9/9/9/4K4 b - 1")
        corner = Board.from_sfen("4k4/9/9/9/9/9/9/9/R3K4 b - 1")
        self.assertGreater(evaluate(center), evaluate(corner))

    def test_gold_near_enemy_king_scores_higher(self):
        # why: 敵玉への寄せを評価できないと、詰め切る手前に攻めが止まってしまうため
        near = Board.from_sfen("4k4/9/4G4/9/9/9/9/9/K8 b - 1")
        far = Board.from_sfen("4k4/9/9/9/9/9/9/9/K7G b - 1")
        self.assertGreater(evaluate(near), evaluate(far))

    def test_king_prefers_defenders_nearby(self):
        # why: 玉の安全度を評価できないと、囲いの意味を理解できないエンジンになるため
        guarded = Board.from_sfen("4k4/9/9/9/9/9/9/3G5/3GK4 b - 1")
        exposed = Board.from_sfen("4k4/9/9/9/9/9/9/9/G2GK4 b - 1")
        self.assertGreater(evaluate(guarded), evaluate(exposed))


if __name__ == "__main__":
    unittest.main()
