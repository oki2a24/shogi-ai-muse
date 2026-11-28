"""盤面表現と合法手生成のテスト。"""

import unittest

from shogi_ai.board import BISHOP, GOTE, SENTE, Board, move_to_usi, perft

STARTPOS = "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"


def legal_usi_moves(board):
    """合法手をUSI文字列の集合で返す。"""
    return {move_to_usi(m) for m in board.legal_moves()}


class TestSfen(unittest.TestCase):
    """SFENの読み書きのテスト。"""

    def test_startpos_roundtrip(self):
        # why: SFENは局面の同一性を表す基準であり、往復で変わらないことが以後の検証の前提になるため
        board = Board.from_sfen(STARTPOS)
        self.assertEqual(board.to_sfen(), STARTPOS)

    def test_hands_roundtrip(self):
        # why: 持ち駒のある局面でも往復が一致しないと、対局記録やテスト局面を信頼できないため
        sfen = "4k4/9/2NS1SN2/9/9/B8/9/9/4K4 b GP 1"
        board = Board.from_sfen(sfen)
        self.assertEqual(board.to_sfen(), sfen)


class TestMoveGeneration(unittest.TestCase):
    """合法手生成のテスト。"""

    def test_startpos_has_30_legal_moves(self):
        # why: 初期局面の合法手30手は将棋の基本仕様であり、手生成の最初の正しさの証拠になるため
        board = Board.from_sfen(STARTPOS)
        self.assertEqual(len(board.legal_moves()), 30)

    def test_perft_depth2(self):
        # why: 2手先までの総数900は、相手の応手も含めた手生成の網羅性を数で検証できるため
        board = Board.from_sfen(STARTPOS)
        self.assertEqual(perft(board, 2), 900)

    def test_perft_depth3(self):
        # why: 3手先では取れる駒・成れる駒が現れ、深さ方向の生成漏れを検出できるため
        board = Board.from_sfen(STARTPOS)
        self.assertEqual(perft(board, 3), 25470)

    def test_nifu_is_prohibited(self):
        # why: 二歩は反則であり、生成段階で除外できていないとエンジンが反則手を指してしまうため
        board = Board.from_sfen("4k4/9/9/9/9/4P4/9/9/4K4 b P 1")
        moves = legal_usi_moves(board)
        self.assertNotIn("P*5e", moves)
        self.assertIn("P*4e", moves)

    def test_drops_without_destination_are_prohibited(self):
        # why: 行き場のない駒（1段目の歩・香、1〜2段目の桂）の打ちは反則であり、除外が必要なため
        board = Board.from_sfen("4k4/9/9/9/9/9/9/9/4K4 b PN 1")
        moves = legal_usi_moves(board)
        self.assertNotIn("P*4a", moves)
        self.assertNotIn("N*4a", moves)
        self.assertNotIn("N*4b", moves)
        self.assertIn("N*4c", moves)

    def test_forced_promotion(self):
        # why: 1段目に入る歩は成らなければ行き場がなく、不成の手は生成されてはいけないため
        board = Board.from_sfen("k8/4P4/9/9/9/9/9/9/4K4 b - 1")
        moves = legal_usi_moves(board)
        self.assertIn("5b5a+", moves)
        self.assertNotIn("5b5a", moves)

    def test_uchifuzume_is_prohibited(self):
        # why: 打ち歩詰めは反則であり、同じ局面の金打ち（詰み）が合法であることと対で確認するため
        board = Board.from_sfen("4k4/9/2NS1SN2/9/9/B8/9/9/4K4 b GP 1")
        moves = legal_usi_moves(board)
        self.assertNotIn("P*5b", moves)
        self.assertIn("G*5b", moves)


class TestMakeUnmake(unittest.TestCase):
    """手の実行と取り消しのテスト。"""

    def test_unmake_restores_startpos(self):
        # why: 探索は実行と取り消しの繰り返しであり、復元が壊れると全ての読みが崩れるため
        board = Board.from_sfen(STARTPOS)
        for usi in ["7g7f", "3c3d", "8h2b+"]:
            board.make_move(board.parse_usi_move(usi))
        for _ in range(3):
            board.unmake_move()
        self.assertEqual(board.to_sfen(), STARTPOS)

    def test_capturing_promoted_piece_adds_base_piece_to_hand(self):
        # why: 取った成り駒は元の駒として持ち駒になる、という将棋の核となるルールを固定するため
        board = Board.from_sfen("B7k/9/9/9/4+b4/9/9/9/4K4 b - 1")
        board.make_move(board.parse_usi_move("9a5e"))
        hand = board.hands[SENTE]
        self.assertEqual(hand[board.hand_index(BISHOP)], 1)

    def test_mate_position_has_no_legal_moves(self):
        # why: 詰みの局面では合法手が0になり、探索が「負け」を正しく検出できる必要があるため
        board = Board.from_sfen("4k4/9/9/9/9/8B/9/9/9 b G 1")
        board.make_move(board.parse_usi_move("G*5b"))
        self.assertTrue(board.in_check(GOTE))
        self.assertEqual(board.legal_moves(), [])


if __name__ == "__main__":
    unittest.main()
