"""探索のテスト。"""

import unittest

from shogi_ai.board import Board, move_to_usi
from shogi_ai.search import MATE_SCORE, Searcher


class TestSearcher(unittest.TestCase):
    """探索が公開された振る舞い（最善手の選択）を満たすかのテスト。"""

    def test_finds_mate_in_one(self):
        # why: 1手詰めを見つけられない探索は、勝ち切る力の根幹を欠くため
        board = Board.from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1")
        searcher = Searcher()
        move, score = searcher.search_bestmove(board, max_depth=2)
        self.assertEqual(move_to_usi(move), "G*5b")
        self.assertGreater(score, MATE_SCORE - 100)

    def test_finds_mate_in_three(self):
        # why: 3手詰めを読めることが、終盤の勝ち切りと深い読みの最低ラインになるため
        board = Board.from_sfen("4k4/1S4S2/6G2/9/9/9/9/9/4K4 b GS 1")
        searcher = Searcher()
        _move, score = searcher.search_bestmove(board, max_depth=3)
        self.assertEqual(score, MATE_SCORE - 3)

    def test_captures_hanging_rook(self):
        # why: ただ取りできる大駒を取るのは評価と探索が正しく連動している証拠になるため
        # 成って取る手も同じ「飛車取り」の振る舞いであり、成りの有無は問わない
        board = Board.from_sfen("B7k/9/9/9/4r4/9/9/9/4K4 b - 1")
        searcher = Searcher()
        move, _score = searcher.search_bestmove(board, max_depth=2)
        self.assertIn(move_to_usi(move), ("9a5e", "9a5e+"))

    def test_startpos_returns_legal_move(self):
        # why: 実戦の開始局面で合法手を返せなければ、エンジンとして対局に参加できないため
        board = Board.from_sfen(
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
        )
        searcher = Searcher()
        move, _score = searcher.search_bestmove(board, max_depth=3)
        legal = {move_to_usi(m) for m in board.legal_moves()}
        self.assertIn(move_to_usi(move), legal)

    def test_mate_found_with_custom_evaluator(self):
        # why: 評価関数を差し替えても詰みの検出が壊れなければ、学習型評価へ安全に移行できるため
        board = Board.from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1")
        searcher = Searcher(evaluator=lambda b: 0)
        move, score = searcher.search_bestmove(board, max_depth=2)
        self.assertEqual(move_to_usi(move), "G*5b")
        self.assertGreater(score, MATE_SCORE - 100)

    def test_node_limited_search_leaves_board_unchanged(self):
        # why: 制限で打ち切られた探索が盤面を壊すと、呼び出し側の対局進行が崩壊するため
        board = Board.from_sfen(
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
        )
        before = board.to_sfen()
        searcher = Searcher()
        searcher.search_bestmove(board, max_depth=30, node_limit=10)
        self.assertEqual(board.to_sfen(), before)

    def test_mated_root_returns_no_move(self):
        # why: 詰まされた局面では指し手がないことを正しく返し、呼び出し側が終局を判断できる必要があるため
        board = Board.from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1")
        board.make_move(board.parse_usi_move("G*5b"))
        searcher = Searcher()
        move, score = searcher.search_bestmove(board, max_depth=2)
        self.assertIsNone(move)
        self.assertLess(score, -MATE_SCORE + 100)


if __name__ == "__main__":
    unittest.main()
