"""静的評価関数を担当するモジュール。

評価値は先手視点で、歩を約100とする単位で返す。
駒の価値、位置のボーナス、持ち駒の価値、玉の安全度、大駒の利きの
広さ、敵玉への接近から構成する。
位置のボーナスは先手視点の座標にそろえて計算し、先後の対称性を保つ。
"""

from .board import (
    BISHOP, GOLD, HAND_TYPES, KING, KNIGHT, LANCE, PAWN, ROOK, SENTE, SILVER,
    DRAGON, HORSE, PKNIGHT, PLANCE, PPAWN, PSILVER,
)

# 盤上の駒の価値。
PIECE_VALUES = {
    PAWN: 100, LANCE: 300, KNIGHT: 320, SILVER: 440, GOLD: 490,
    BISHOP: 820, ROOK: 880, KING: 0,
    PPAWN: 520, PLANCE: 520, PKNIGHT: 520, PSILVER: 520,
    HORSE: 1050, DRAGON: 1150,
}

# 持ち駒の価値。打てる自由度の分だけ盤上より少し高く置く。
HAND_VALUES = {
    PAWN: 110, LANCE: 330, KNIGHT: 350, SILVER: 470, GOLD: 520,
    BISHOP: 880, ROOK: 950,
}

_DEFENDER_TYPES = (GOLD, SILVER, PPAWN, PLANCE, PKNIGHT, PSILVER)
_DEFENDER_BONUS = 22

_BISHOP_DIRS = ((1, 1), (1, -1), (-1, 1), (-1, -1))
_ROOK_DIRS = ((1, 0), (-1, 0), (0, 1), (0, -1))
_ACTIVITY_PER_SQUARE = 4

_PROXIMITY_TYPES = (GOLD, SILVER, PPAWN, PLANCE, PKNIGHT, PSILVER)
_PROXIMITY_PER_STEP = 3
_BIG_PROXIMITY_PER_STEP = 2


def _positional_bonus(piece_type, xx, yy):
    """先手視点にそろえた座標 (xx, yy) における位置のボーナスを返す。

    yy は 0 が敵陣の最奥、8 が自陣の最奥を表す。
    """
    center_file = 4 - abs(xx - 4)
    if piece_type == PAWN:
        return max(0, 6 - yy) * 9
    if piece_type == LANCE:
        return max(0, 6 - yy) * 3
    if piece_type == KNIGHT:
        return center_file * 3 + max(0, 5 - yy) * 2
    if piece_type == SILVER:
        return center_file * 4 + max(0, 5 - yy) * 2
    if piece_type in (GOLD, PPAWN, PLANCE, PKNIGHT, PSILVER):
        return center_file * 3
    if piece_type in (BISHOP, HORSE):
        return center_file * 5 + (4 - abs(yy - 4)) * 2
    if piece_type == ROOK:
        return center_file * 3
    if piece_type == DRAGON:
        return center_file * 4
    if piece_type == KING:
        return (yy - 4) * 10 if yy >= 4 else (yy - 4) * 30
    return 0


def _king_safety(board, color):
    """玉の周囲にいる味方の金・銀系の駒の数に応じた安全度を返す。"""
    king_sq = board.king_square(color)
    kx, ky = king_sq % 9, king_sq // 9
    count = 0
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            if dx == 0 and dy == 0:
                continue
            nx, ny = kx + dx, ky + dy
            if 0 <= nx < 9 and 0 <= ny < 9:
                piece = board.squares[ny * 9 + nx]
                if piece != 0 and (piece > 0) == (color > 0) \
                        and abs(piece) in _DEFENDER_TYPES:
                    count += 1
    return count * _DEFENDER_BONUS


def _slider_activity(board, x, y, directions):
    """(x, y) の駒が directions 方向へ利かせているマスの数を返す。

    駒にぶつかるマスまでを数え、その先は数えない。
    """
    count = 0
    for dx, dy in directions:
        nx, ny = x + dx, y + dy
        while 0 <= nx < 9 and 0 <= ny < 9:
            count += 1
            if board.squares[ny * 9 + nx] != 0:
                break
            nx += dx
            ny += dy
    return count


def _proximity_bonus(piece_type, x, y, enemy_king_sq):
    """敵玉への近さに応じたボーナスを返す。寄せの形を促すための項。"""
    kx, ky = enemy_king_sq % 9, enemy_king_sq // 9
    distance = abs(x - kx) + abs(y - ky)
    steps = max(0, 6 - distance)
    if piece_type in _PROXIMITY_TYPES:
        return steps * _PROXIMITY_PER_STEP
    if piece_type in (HORSE, DRAGON):
        return steps * _BIG_PROXIMITY_PER_STEP
    return 0


def evaluate(board):
    """局面を先手視点で評価する。正が先手有利、負が後手有利。"""
    king_sqs = {SENTE: board.king_square(SENTE), -SENTE: board.king_square(-SENTE)}
    total = 0
    for sq, piece in enumerate(board.squares):
        if piece == 0:
            continue
        piece_type = abs(piece)
        color = SENTE if piece > 0 else -SENTE
        x, y = sq % 9, sq // 9
        xx = x if color == SENTE else 8 - x
        yy = y if color == SENTE else 8 - y
        value = PIECE_VALUES[piece_type] + _positional_bonus(piece_type, xx, yy)
        value += _proximity_bonus(piece_type, x, y, king_sqs[-color])
        if piece_type in (BISHOP, HORSE):
            value += _slider_activity(board, x, y, _BISHOP_DIRS) \
                * _ACTIVITY_PER_SQUARE
        elif piece_type in (ROOK, DRAGON):
            value += _slider_activity(board, x, y, _ROOK_DIRS) \
                * _ACTIVITY_PER_SQUARE
        total += color * value
    for color in (SENTE, -SENTE):
        hand = board.hands[color]
        for piece_type in HAND_TYPES:
            total += color * HAND_VALUES[piece_type] * hand[board.hand_index(piece_type)]
        total += color * _king_safety(board, color)
    return total
