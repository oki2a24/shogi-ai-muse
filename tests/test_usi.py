"""USIプロトコル対応のテスト。"""

import unittest

from shogi_ai.board import Board, move_to_usi
from shogi_ai.usi import Engine


class TestUsi(unittest.TestCase):
    """USIコマンドへの応答という公開された振る舞いのテスト。"""

    def test_usi_handshake(self):
        # why: GUIはusiokを受け取れなければエンジンを認識できず、対局が始まらないため
        engine = Engine()
        output = engine.receive("usi")
        self.assertIn("usiok", output)

    def test_isready(self):
        # why: readyokは対局開始の前提条件であり、欠けるとGUIが待機し続けるため
        engine = Engine()
        self.assertIn("readyok", engine.receive("isready"))

    def test_go_from_startpos_returns_legal_move(self):
        # why: position と go の組み合わせで合法手が返ることが、実戦投入の最小条件であるため
        engine = Engine()
        engine.receive("position startpos")
        output = engine.receive("go depth 1")
        bestmove = output[-1].split()[1]
        board = Board.from_sfen(
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
        )
        legal = {move_to_usi(m) for m in board.legal_moves()}
        self.assertIn(bestmove, legal)

    def test_go_finds_mate_from_sfen_position(self):
        # why: SFEN指定の局面でも正しく読み、詰みを見つけて返せることを保証するため
        engine = Engine()
        engine.receive("position sfen 4k4/9/9/9/9/8B/9/9/4K4 b G 1")
        output = engine.receive("go depth 2")
        self.assertEqual(output[-1], "bestmove G*5b")

    def test_position_with_moves_advances_board(self):
        # why: 棋譜の再生がずれていると、以後の全ての応答が誤った局面への答えになるため
        engine = Engine()
        engine.receive("position startpos moves 7g7f 3c3d")
        self.assertEqual(
            engine.board.to_sfen(),
            "lnsgkgsnl/1r5b1/pppppp1pp/6p2/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL b - 2",
        )


if __name__ == "__main__":
    unittest.main()
