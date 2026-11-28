"""盤面表現、SFENの読み書き、合法手生成を担当するモジュール。

座標系は sq = y * 9 + x とする。x は 0 が 9筋、8 が 1筋、
y は 0 が一段目、8 が九段目であり、SFENの記述順と一致する。
駒は符号付き整数で表し、正が先手、負が後手、絶対値が駒種を表す。
"""

import random

SENTE = 1
GOTE = -1

EMPTY = 0
PAWN, LANCE, KNIGHT, SILVER, GOLD, BISHOP, ROOK, KING = range(1, 9)
PPAWN, PLANCE, PKNIGHT, PSILVER, HORSE, DRAGON = 9, 10, 11, 12, 13, 14

HAND_TYPES = (ROOK, BISHOP, GOLD, SILVER, KNIGHT, LANCE, PAWN)
HAND_INDEX = {t: i for i, t in enumerate(HAND_TYPES)}
PROMOTABLE = (PAWN, LANCE, KNIGHT, SILVER, BISHOP, ROOK)

# 成りと成り戻しの対応。金と玉を挟むため単純な加算では表せず、明示的に対応付ける。
PROMOTE_TO = {
    PAWN: PPAWN, LANCE: PLANCE, KNIGHT: PKNIGHT,
    SILVER: PSILVER, BISHOP: HORSE, ROOK: DRAGON,
}
DEMOTE_TO = {v: k for k, v in PROMOTE_TO.items()}

# 利き判定で使う、符号付き駒種の集合（手番の符号をキーにする）。
_GOLD_LIKE = {
    1: frozenset((GOLD, PPAWN, PLANCE, PKNIGHT, PSILVER)),
    -1: frozenset((-GOLD, -PPAWN, -PLANCE, -PKNIGHT, -PSILVER)),
}
_BISHOP_LIKE = {
    1: frozenset((BISHOP, HORSE)),
    -1: frozenset((-BISHOP, -HORSE)),
}
_ROOK_LIKE = {
    1: frozenset((ROOK, DRAGON)),
    -1: frozenset((-ROOK, -DRAGON)),
}

STARTPOS_SFEN = (
    "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
)

_PIECE_TO_LETTER = {
    PAWN: "P", LANCE: "L", KNIGHT: "N", SILVER: "S",
    GOLD: "G", BISHOP: "B", ROOK: "R", KING: "K",
}
_LETTER_TO_PIECE = {v: k for k, v in _PIECE_TO_LETTER.items()}

# 先手から見た1マスの移動量。後手は dy の符号を反転して使う。
_STEP_MOVES = {
    PAWN: ((0, -1),),
    KNIGHT: ((-1, -2), (1, -2)),
    SILVER: ((0, -1), (-1, -1), (1, -1), (-1, 1), (1, 1)),
    GOLD: ((0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0), (0, 1)),
    KING: ((-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)),
    HORSE: ((0, -1), (0, 1), (-1, 0), (1, 0)),
    DRAGON: ((-1, -1), (1, -1), (-1, 1), (1, 1)),
}
for _promoted_minor in (PPAWN, PLANCE, PKNIGHT, PSILVER):
    _STEP_MOVES[_promoted_minor] = _STEP_MOVES[GOLD]

_SLIDE_MOVES = {
    LANCE: ((0, -1),),
    BISHOP: ((-1, -1), (1, -1), (-1, 1), (1, 1)),
    ROOK: ((0, -1), (0, 1), (-1, 0), (1, 0)),
    HORSE: ((-1, -1), (1, -1), (-1, 1), (1, 1)),
    DRAGON: ((0, -1), (0, 1), (-1, 0), (1, 0)),
}

_DROP_BASE = 81


def move_to_sq(move):
    """手から移動先のマスを取り出す。"""
    return move & 0x7F


def move_from_sq(move):
    """手から移動元のマス（打ち手では _DROP_BASE + 持ち駒位置）を取り出す。"""
    return (move >> 7) & 0x7F


def move_is_promotion(move):
    """手が成りかどうかを返す。"""
    return bool(move & (1 << 14))


def move_is_drop(move):
    """手が持ち駒を打つ手かどうかを返す。"""
    return move_from_sq(move) >= _DROP_BASE


def move_drop_type(move):
    """打ち手で打つ駒種を返す。"""
    return HAND_TYPES[move_from_sq(move) - _DROP_BASE]


def _pack_move(frm, to, promote=False):
    """手の構成要素を整数に詰める。"""
    return to | (frm << 7) | (int(promote) << 14)


def square_to_usi(sq):
    """マス番号をUSIのマス表記（例: 7f）に変換する。"""
    return str(9 - sq % 9) + chr(ord("a") + sq // 9)


def move_to_usi(move):
    """手をUSI文字列に変換する。"""
    to = square_to_usi(move_to_sq(move))
    if move_is_drop(move):
        return _PIECE_TO_LETTER[move_drop_type(move)] + "*" + to
    usi = square_to_usi(move_from_sq(move)) + to
    if move_is_promotion(move):
        usi += "+"
    return usi


# Zobristハッシュ用の乱数表。種を固定し、実行ごとに同じ値を使う。
_rng = random.Random(20261128)
_PIECE_ZOBRIST = [
    [_rng.getrandbits(64) for _ in range(81)] for _ in range(29)
]
_HAND_ZOBRIST = [
    [[_rng.getrandbits(64) for _ in range(19)] for _ in range(7)]
    for _ in range(2)
]
_SIDE_ZOBRIST = _rng.getrandbits(64)


def _color_index(color):
    """手番をZobrist表の添字に変換する。"""
    return 0 if color == SENTE else 1


class Board:
    """将棋の局面を表すクラス。

    公開APIは SFEN の読み書き（from_sfen / to_sfen）、合法手生成
    （legal_moves）、手の実行と取り消し（make_move / unmake_move）、
    王手判定（in_check）を中心とする。
    """

    def __init__(self):
        """空の盤面で初期化する。通常は from_sfen から生成する。"""
        self.squares = [EMPTY] * 81
        self.hands = {SENTE: [0] * 7, GOTE: [0] * 7}
        self.turn = SENTE
        self.move_number = 1
        self.hash = 0
        self.history = [0]
        self._undo = []

    # ------------------------------------------------------------------
    # SFEN
    # ------------------------------------------------------------------
    @classmethod
    def from_sfen(cls, sfen):
        """SFEN文字列から局面を生成する。"""
        board = cls()
        parts = sfen.split()
        rows = parts[0].split("/")
        for y, row in enumerate(rows):
            x = 0
            i = 0
            while i < len(row):
                ch = row[i]
                if ch.isdigit():
                    x += int(ch)
                    i += 1
                    continue
                promoted = ch == "+"
                if promoted:
                    i += 1
                    ch = row[i]
                piece_type = _LETTER_TO_PIECE[ch.upper()]
                if promoted:
                    piece_type = PROMOTE_TO[piece_type]
                color = SENTE if ch.isupper() else GOTE
                board.squares[y * 9 + x] = color * piece_type
                x += 1
                i += 1
        board.turn = SENTE if len(parts) < 2 or parts[1] == "b" else GOTE
        if len(parts) >= 3 and parts[2] != "-":
            board._parse_hands(parts[2])
        if len(parts) >= 4:
            board.move_number = int(parts[3])
        board.hash = board._compute_hash()
        board.history = [board.hash]
        return board

    def _parse_hands(self, text):
        """SFENの持ち駒部分を読み込む。"""
        count = 0
        for ch in text:
            if ch.isdigit():
                count = count * 10 + int(ch)
                continue
            piece_type = _LETTER_TO_PIECE[ch.upper()]
            color = SENTE if ch.isupper() else GOTE
            self.hands[color][HAND_INDEX[piece_type]] = max(count, 1)
            count = 0

    def to_sfen(self):
        """局面をSFEN文字列に変換する。"""
        rows = []
        for y in range(9):
            row = ""
            empty = 0
            for x in range(9):
                piece = self.squares[y * 9 + x]
                if piece == EMPTY:
                    empty += 1
                    continue
                if empty:
                    row += str(empty)
                    empty = 0
                piece_type = abs(piece)
                if piece_type in DEMOTE_TO:
                    letter = "+" + _PIECE_TO_LETTER[DEMOTE_TO[piece_type]]
                else:
                    letter = _PIECE_TO_LETTER[piece_type]
                if piece < 0:
                    letter = letter.lower()
                row += letter
            if empty:
                row += str(empty)
            rows.append(row)
        hand_text = ""
        for color in (SENTE, GOTE):
            for piece_type in HAND_TYPES:
                n = self.hands[color][HAND_INDEX[piece_type]]
                if n:
                    letter = _PIECE_TO_LETTER[piece_type]
                    if color == GOTE:
                        letter = letter.lower()
                    hand_text += (str(n) if n > 1 else "") + letter
        turn = "b" if self.turn == SENTE else "w"
        return "{} {} {} {}".format(
            "/".join(rows), turn, hand_text or "-", self.move_number
        )

    # ------------------------------------------------------------------
    # ハッシュ
    # ------------------------------------------------------------------
    def _compute_hash(self):
        """局面全体からZobristハッシュを計算する。"""
        h = 0
        for sq, piece in enumerate(self.squares):
            if piece != EMPTY:
                h ^= _PIECE_ZOBRIST[piece + 14][sq]
        for color in (SENTE, GOTE):
            ci = _color_index(color)
            for piece_type in HAND_TYPES:
                n = self.hands[color][HAND_INDEX[piece_type]]
                h ^= _HAND_ZOBRIST[ci][HAND_INDEX[piece_type]][n]
        if self.turn == GOTE:
            h ^= _SIDE_ZOBRIST
        return h

    def hand_index(self, piece_type):
        """駒種の持ち駒配列における位置を返す。"""
        return HAND_INDEX[piece_type]

    # ------------------------------------------------------------------
    # 王手判定
    # ------------------------------------------------------------------
    def king_square(self, color):
        """指定した側の玉のマスを返す。"""
        return self.squares.index(color * KING)

    def in_check(self, color):
        """指定した側の玉に王手がかかっているかを返す。"""
        return self.is_attacked(self.king_square(color), -color)

    def is_attacked(self, sq, by):
        """マス sq が by 側の駒に利いているかを返す。

        探索の最頻出処理のため、隣接マスの参照は境界判定を
        済ませてから直接インデックスで引く形にしている。
        """
        x, y = sq % 9, sq // 9
        squares = self.squares
        fwd = -by
        pawn = by * PAWN
        knight = by * KNIGHT
        silver = by * SILVER
        king = by * KING
        dragon = by * DRAGON
        horse = by * HORSE
        lance = by * LANCE
        gold_like = _GOLD_LIKE[by]
        bishop_like = _BISHOP_LIKE[by]
        rook_like = _ROOK_LIKE[by]

        ny = y - fwd
        if 0 <= ny < 9 and squares[ny * 9 + x] == pawn:
            return True
        ny = y - 2 * fwd
        if 0 <= ny < 9:
            row = ny * 9
            if x > 0 and squares[row + x - 1] == knight:
                return True
            if x < 8 and squares[row + x + 1] == knight:
                return True
        for dx, dy in ((0, -fwd), (-1, -fwd), (1, -fwd), (-1, fwd), (1, fwd)):
            nx, ny = x + dx, y + dy
            if 0 <= nx < 9 and 0 <= ny < 9 \
                    and squares[ny * 9 + nx] == silver:
                return True
        for dx, dy in ((0, -fwd), (-1, -fwd), (1, -fwd),
                       (-1, 0), (1, 0), (0, fwd)):
            nx, ny = x + dx, y + dy
            if 0 <= nx < 9 and 0 <= ny < 9 \
                    and squares[ny * 9 + nx] in gold_like:
                return True
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                nx, ny = x + dx, y + dy
                if 0 <= nx < 9 and 0 <= ny < 9 \
                        and squares[ny * 9 + nx] == king:
                    return True
        for dx, dy in ((-1, -1), (1, -1), (-1, 1), (1, 1)):
            nx, ny = x + dx, y + dy
            if 0 <= nx < 9 and 0 <= ny < 9 \
                    and squares[ny * 9 + nx] == dragon:
                return True
            while 0 <= nx < 9 and 0 <= ny < 9:
                piece = squares[ny * 9 + nx]
                if piece != EMPTY:
                    if piece in bishop_like:
                        return True
                    break
                nx += dx
                ny += dy
        for dx, dy in ((0, -1), (0, 1), (-1, 0), (1, 0)):
            nx, ny = x + dx, y + dy
            if 0 <= nx < 9 and 0 <= ny < 9 \
                    and squares[ny * 9 + nx] == horse:
                return True
            while 0 <= nx < 9 and 0 <= ny < 9:
                piece = squares[ny * 9 + nx]
                if piece != EMPTY:
                    if piece in rook_like:
                        return True
                    break
                nx += dx
                ny += dy
        ny = y - fwd
        while 0 <= ny < 9:
            piece = squares[ny * 9 + x]
            if piece != EMPTY:
                if piece == lance:
                    return True
                break
            ny -= fwd
        return False

    # ------------------------------------------------------------------
    # 手生成
    # ------------------------------------------------------------------
    @staticmethod
    def _in_promotion_zone(color, y):
        """段 y が color 側の敵陣（成り込み可能域）かを返す。"""
        return y <= 2 if color == SENTE else y >= 6

    @staticmethod
    def _is_last_rank(color, y):
        """段 y が color 側にとって行き場のなくなる段かを返す。"""
        return y == 0 if color == SENTE else y == 8

    @staticmethod
    def _is_last_two_ranks(color, y):
        """段 y が桂の行き場のなくなる2段以内かを返す。"""
        return y <= 1 if color == SENTE else y >= 7

    def _append_board_move(self, moves, color, frm, to, piece_type):
        """盤上の駒の移動手を追加する。成りの可否と強制成りを処理する。

        段の判定はマス番号の範囲判定に置き換えて高速化している
        （先手の敵陣はマス番号27未満、後手の敵陣は54以上）。
        """
        target = self.squares[to]
        if target != EMPTY and (target > 0) == (color > 0):
            return
        if piece_type in PROMOTABLE:
            if color > 0:
                in_zone = frm < 27 or to < 27
                to_y = to // 9
                forced = (
                    piece_type in (PAWN, LANCE) and to_y == 0
                ) or (
                    piece_type == KNIGHT and to_y <= 1
                )
            else:
                in_zone = frm >= 54 or to >= 54
                to_y = to // 9
                forced = (
                    piece_type in (PAWN, LANCE) and to_y == 8
                ) or (
                    piece_type == KNIGHT and to_y >= 7
                )
            if in_zone:
                if forced:
                    moves.append(to | (frm << 7) | (1 << 14))
                else:
                    moves.append(to | (frm << 7))
                    moves.append(to | (frm << 7) | (1 << 14))
                return
        moves.append(to | (frm << 7))

    def pseudo_legal_moves(self, color):
        """玉の安全を除く制約を満たす手（疑似合法手）を生成する。

        二歩と行き場のない駒の打ちはここで除外する。
        打ち歩詰めは合法手生成の段階で判定する。
        """
        moves = []
        squares = self.squares
        for sq in range(81):
            piece = squares[sq]
            if piece == EMPTY or (piece > 0) != (color > 0):
                continue
            piece_type = abs(piece)
            x, y = sq % 9, sq // 9
            for dx, dy in _STEP_MOVES.get(piece_type, ()):
                nx, ny = x + dx, y + dy * color
                if 0 <= nx < 9 and 0 <= ny < 9:
                    self._append_board_move(moves, color, sq, ny * 9 + nx, piece_type)
            for dx, dy in _SLIDE_MOVES.get(piece_type, ()):
                nx, ny = x + dx, y + dy * color
                while 0 <= nx < 9 and 0 <= ny < 9:
                    to = ny * 9 + nx
                    target = squares[to]
                    if target != EMPTY and (target > 0) == (color > 0):
                        break
                    self._append_board_move(moves, color, sq, to, piece_type)
                    if target != EMPTY:
                        break
                    nx += dx
                    ny += dy * color
        hand = self.hands[color]
        for piece_type in HAND_TYPES:
            if hand[HAND_INDEX[piece_type]] == 0:
                continue
            for sq in range(81):
                if squares[sq] != EMPTY:
                    continue
                y = sq // 9
                if piece_type in (PAWN, LANCE) and self._is_last_rank(color, y):
                    continue
                if piece_type == KNIGHT and self._is_last_two_ranks(color, y):
                    continue
                if piece_type == PAWN and self._file_has_unpromoted_pawn(color, sq % 9):
                    continue
                moves.append(_pack_move(_DROP_BASE + HAND_INDEX[piece_type], sq, False))
        return moves

    def _file_has_unpromoted_pawn(self, color, x):
        """筋 x に color 側の歩（未成）があるかを返す。二歩判定用。"""
        for y in range(9):
            if self.squares[y * 9 + x] == color * PAWN:
                return True
        return False

    def legal_moves(self):
        """手番側の合法手の一覧を返す。打ち歩詰めもここで除外する。"""
        color = self.turn
        result = []
        for move in self.pseudo_legal_moves(color):
            self.make_move(move)
            if self.is_attacked(self.king_square(color), -color):
                self.unmake_move()
                continue
            if (
                move_is_drop(move)
                and move_drop_type(move) == PAWN
                and self.in_check(-color)
                and not self._has_any_legal_move()
            ):
                self.unmake_move()
                continue
            result.append(move)
            self.unmake_move()
        return result

    def _has_any_legal_move(self):
        """現在の手番側に、玉の安全を満たす手が1つでもあるかを返す。

        打ち歩詰め判定の補助であり、相手の逃げ手の有無だけを見るため、
        打ち歩詰めの再帰判定は行わない。
        """
        color = self.turn
        for move in self.pseudo_legal_moves(color):
            self.make_move(move)
            ok = not self.is_attacked(self.king_square(color), -color)
            self.unmake_move()
            if ok:
                return True
        return False

    # ------------------------------------------------------------------
    # 手の実行と取り消し
    # ------------------------------------------------------------------
    def make_move(self, move):
        """手を実行する。unmake_move で取り消せる。"""
        color = self.turn
        to = move_to_sq(move)
        frm = move_from_sq(move)
        captured = EMPTY
        if move_is_drop(move):
            piece_type = move_drop_type(move)
            idx = HAND_INDEX[piece_type]
            ci = _color_index(color)
            old = self.hands[color][idx]
            self.hash ^= _HAND_ZOBRIST[ci][idx][old] ^ _HAND_ZOBRIST[ci][idx][old - 1]
            self.hands[color][idx] = old - 1
            self.squares[to] = color * piece_type
            self.hash ^= _PIECE_ZOBRIST[color * piece_type + 14][to]
        else:
            piece = self.squares[frm]
            captured = self.squares[to]
            if captured != EMPTY:
                base_type = DEMOTE_TO.get(abs(captured), abs(captured))
                idx = HAND_INDEX[base_type]
                ci = _color_index(color)
                old = self.hands[color][idx]
                self.hash ^= _HAND_ZOBRIST[ci][idx][old] ^ _HAND_ZOBRIST[ci][idx][old + 1]
                self.hands[color][idx] = old + 1
                self.hash ^= _PIECE_ZOBRIST[captured + 14][to]
            self.squares[frm] = EMPTY
            self.hash ^= _PIECE_ZOBRIST[piece + 14][frm]
            new_piece = (
                color * PROMOTE_TO[abs(piece)] if move_is_promotion(move) else piece
            )
            self.squares[to] = new_piece
            self.hash ^= _PIECE_ZOBRIST[new_piece + 14][to]
        self.hash ^= _SIDE_ZOBRIST
        self.turn = -color
        if color == GOTE:
            self.move_number += 1
        self._undo.append((move, captured))
        self.history.append(self.hash)

    def unmake_move(self):
        """直前の make_move を取り消す。"""
        move, captured = self._undo.pop()
        self.history.pop()
        color = -self.turn
        if color == GOTE:
            self.move_number -= 1
        self.turn = color
        self.hash ^= _SIDE_ZOBRIST
        to = move_to_sq(move)
        frm = move_from_sq(move)
        if move_is_drop(move):
            piece_type = move_drop_type(move)
            idx = HAND_INDEX[piece_type]
            ci = _color_index(color)
            self.hash ^= _PIECE_ZOBRIST[color * piece_type + 14][to]
            self.squares[to] = EMPTY
            old = self.hands[color][idx]
            self.hash ^= _HAND_ZOBRIST[ci][idx][old] ^ _HAND_ZOBRIST[ci][idx][old + 1]
            self.hands[color][idx] = old + 1
        else:
            new_piece = self.squares[to]
            piece = (
                color * DEMOTE_TO[abs(new_piece)]
                if move_is_promotion(move) else new_piece
            )
            self.hash ^= _PIECE_ZOBRIST[new_piece + 14][to]
            self.squares[to] = EMPTY
            self.squares[frm] = piece
            self.hash ^= _PIECE_ZOBRIST[piece + 14][frm]
            if captured != EMPTY:
                base_type = DEMOTE_TO.get(abs(captured), abs(captured))
                idx = HAND_INDEX[base_type]
                ci = _color_index(color)
                old = self.hands[color][idx]
                self.hash ^= _HAND_ZOBRIST[ci][idx][old] ^ _HAND_ZOBRIST[ci][idx][old - 1]
                self.hands[color][idx] = old - 1
                self.squares[to] = captured
                self.hash ^= _PIECE_ZOBRIST[captured + 14][to]

    def parse_usi_move(self, usi):
        """USI文字列をこの局面における手に変換する。"""
        if usi[1] == "*":
            piece_type = _LETTER_TO_PIECE[usi[0].upper()]
            to = (ord(usi[3]) - ord("a")) * 9 + (9 - int(usi[2]))
            return _pack_move(_DROP_BASE + HAND_INDEX[piece_type], to, False)
        frm = (ord(usi[1]) - ord("a")) * 9 + (9 - int(usi[0]))
        to = (ord(usi[3]) - ord("a")) * 9 + (9 - int(usi[2]))
        return _pack_move(frm, to, len(usi) > 4 and usi[4] == "+")


def perft(board, depth):
    """深さ depth までの合法手の総数を数える。手生成の検証用。"""
    if depth == 0:
        return 1
    total = 0
    for move in board.legal_moves():
        board.make_move(move)
        total += perft(board, depth - 1)
        board.unmake_move()
    return total
