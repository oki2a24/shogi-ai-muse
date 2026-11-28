"""序盤の定跡データを担当するモジュール。

代表的な序盤の手順を初期局面から再生し、各局面のハッシュに
次の一手を対応付けた辞書を引けるようにする。収録した手順は
矢倉と横歩取りの出だしで、いずれも広く知られた基本手順である。
定跡にない局面では None を返し、呼び出し側が探索に切り替える。
"""

from .board import STARTPOS_SFEN, Board

_LINES = (
    # 矢倉の基本手順。
    ("7g7f", "3c3d", "6g6f", "4c4d", "7i6h", "3a3b", "6i7h"),
    # 横歩取りの出だし。
    ("7g7f", "8c8d", "2g2f", "8d8e", "2f2e"),
)


def _build_table():
    """手順を再生し、局面ハッシュから次手への辞書を作る。"""
    table = {}
    for line in _LINES:
        board = Board.from_sfen(STARTPOS_SFEN)
        for usi_move in line:
            if board.hash not in table:
                table[board.hash] = usi_move
            board.make_move(board.parse_usi_move(usi_move))
    return table


_TABLE = _build_table()


def lookup(board):
    """局面が定跡にあれば次の一手（USI表記）を、なければ None を返す。"""
    return _TABLE.get(board.hash)
