"""定跡データのテスト。"""

import unittest

from shogi_ai.board import Board, STARTPOS_SFEN, move_to_usi
from shogi_ai.book import lookup
from shogi_ai.usi import Engine


class TestBook(unittest.TestCase):
    """定跡の公開された振る舞い（合法手だけを返すこと）を検証する。"""

    def test_startpos_book_move_is_legal(self):
        # why: 定跡が非合法手を返せば、対局そのものが破綻してしまうため
        board = Board.from_sfen(STARTPOS_SFEN)
        book_move = lookup(board)
        self.assertIsNotNone(book_move)
        legal = {move_to_usi(m) for m in board.legal_moves()}
        self.assertIn(book_move, legal)

    def test_book_covers_first_reply_for_both_sides(self):
        # why: 先手の初手だけでなく、後手の応手まで入っていなければ序盤の指し回しにならないため
        board = Board.from_sfen(STARTPOS_SFEN)
        board.make_move(board.parse_usi_move(lookup(board)))
        self.assertIsNotNone(lookup(board))

    def test_engine_uses_book_at_startpos(self):
        # why: エンジンが定跡を参照しなければ、組み込んだ意味がないため
        engine = Engine()
        engine.receive("position startpos")
        output = engine.receive("go depth 1")
        self.assertEqual(output[-1], "bestmove 7g7f")

    def test_position_outside_book_falls_back_to_search(self):
        # why: 定跡にない局面でも探索で応答できることが、実戦での前提条件であるため
        engine = Engine()
        engine.receive("position sfen 4k4/9/9/9/9/8B/9/9/4K4 b G 1")
        output = engine.receive("go depth 2")
        self.assertEqual(output[-1], "bestmove G*5b")


if __name__ == "__main__":
    unittest.main()
