"""探索を担当するモジュール。

ネガマックス法にαβ剪定、PVS（主要変化探索）、静止探索、置換表、
反復深化を組み合わせる。手の並び替えには置換表の手、取る手の
MVV-LVA、キラー手、履歴ヒューリスティクスを使う。静止探索では
デルタプルーニングで見込みのない取る手を省く。
評価値は手番視点で扱い、詰みのスコアは MATE_SCORE を基準に
詰ませるまでの手数が短いほど高くなるよう調整する。

千日手は簡略化し、同一局面の2回目の出現を引き分け（評価0）とみなす。
王手がかかっている局面では探索を1手分延長し、詰みの見落としを減らす。
"""

import time

from .board import (
    move_from_sq, move_is_drop, move_is_promotion, move_to_sq,
)
from .evaluate import PIECE_VALUES, evaluate

MATE_SCORE = 1_000_000
_INF = 10_000_000


class _Timeout(Exception):
    """探索の制限時間・ノード数に達したことを伝える内部例外。"""


class Searcher:
    """探索器。局面を渡して最善手と評価値を得る。"""

    def __init__(self, evaluator=None):
        """置換表と統計、手の並び替え用の履歴を初期化する。

        evaluator は局面を受けて先手視点の評価値を返す関数で、
        省略時は手作りの静的評価関数を使う。
        """
        self._evaluator = evaluator if evaluator is not None else evaluate
        self.tt = {}
        self.nodes = 0
        self._deadline = None
        self._node_limit = None
        self._killers = {}
        self._history = {}

    # ------------------------------------------------------------------
    # 公開API
    # ------------------------------------------------------------------
    def search_bestmove(self, board, max_depth, time_limit=None, node_limit=None):
        """反復深化で最善手を探し、(手, 手番視点の評価値) を返す。

        合法手がない場合は (None, -MATE_SCORE) を返す。
        時間またはノード数の制限に達した場合は、完了した深さの結果を使う。
        制限で打ち切られた場合も、引数の盤面は元の状態のまま返る。
        """
        self.nodes = 0
        self._killers = {}
        self._deadline = (
            time.monotonic() + time_limit if time_limit is not None else None
        )
        self._node_limit = node_limit
        legal = board.legal_moves()
        if not legal:
            return None, -MATE_SCORE
        best_move, best_score = legal[0], -_INF
        for depth in range(1, max_depth + 1):
            try:
                move, score = self._search_root(board, depth)
            except _Timeout:
                break
            if move is not None:
                best_move, best_score = move, score
            if abs(best_score) > MATE_SCORE - 1000:
                break
        return best_move, best_score

    # ------------------------------------------------------------------
    # 内部実装
    # ------------------------------------------------------------------
    def _check_limit(self):
        """制限に達していたら _Timeout を送出する。"""
        self.nodes += 1
        if self._node_limit is not None and self.nodes >= self._node_limit:
            raise _Timeout
        if (
            self._deadline is not None
            and self.nodes % 1024 == 0
            and time.monotonic() >= self._deadline
        ):
            raise _Timeout

    def _search_root(self, board, depth):
        """ルート局面について深さ depth の探索を行い、最善手と評価値を返す。"""
        alpha = -_INF
        best_move, best_score = None, -_INF
        first = True
        for move in self._ordered_moves(board, board.legal_moves(), None, 0):
            board.make_move(move)
            try:
                if first:
                    score = -self._negamax(board, depth - 1, -_INF, -alpha, 1)
                    first = False
                else:
                    score = -self._negamax(
                        board, depth - 1, -alpha - 1, -alpha, 1
                    )
                    if score > alpha:
                        score = -self._negamax(
                            board, depth - 1, -_INF, -alpha, 1
                        )
            finally:
                board.unmake_move()
            if score > best_score:
                best_move, best_score = move, score
            if score > alpha:
                alpha = score
        return best_move, best_score

    def _negamax(self, board, depth, alpha, beta, ply):
        """αβ剪定付きネガマックス探索。手番視点の評価値を返す。"""
        self._check_limit()
        if ply > 0 and board.history.count(board.hash) >= 2:
            return 0
        if depth <= 0:
            return self._quiescence(board, alpha, beta, ply)
        tt_move = None
        entry = self.tt.get(board.hash)
        if entry is not None:
            e_depth, e_flag, e_value, e_move = entry
            if e_depth >= depth:
                if e_flag == "exact":
                    return e_value
                if e_flag == "lower" and e_value >= beta:
                    return e_value
                if e_flag == "upper" and e_value <= alpha:
                    return e_value
            tt_move = e_move
        moves = board.legal_moves()
        if not moves:
            return -MATE_SCORE + ply
        if board.in_check(board.turn):
            depth += 1
        alpha_orig = alpha
        best_score, best_move = -_INF, None
        first = True
        for move in self._ordered_moves(board, moves, tt_move, ply):
            board.make_move(move)
            try:
                if first:
                    score = -self._negamax(
                        board, depth - 1, -beta, -alpha, ply + 1
                    )
                    first = False
                else:
                    score = -self._negamax(
                        board, depth - 1, -alpha - 1, -alpha, ply + 1
                    )
                    if alpha < score < beta:
                        score = -self._negamax(
                            board, depth - 1, -beta, -alpha, ply + 1
                        )
            finally:
                board.unmake_move()
            if score > best_score:
                best_score, best_move = score, move
            if score > alpha:
                alpha = score
            if alpha >= beta:
                if not self._is_capture(board, move):
                    self._record_killer(ply, move)
                    self._history[move] = \
                        self._history.get(move, 0) + depth * depth
                break
        if best_score <= alpha_orig:
            flag = "upper"
        elif best_score >= beta:
            flag = "lower"
        else:
            flag = "exact"
        self.tt[board.hash] = (depth, flag, best_score, best_move)
        return best_score

    def _quiescence(self, board, alpha, beta, ply):
        """駒の取り合いに限定した静止探索。手番視点の評価値を返す。"""
        self._check_limit()
        color = board.turn
        in_check = board.in_check(color)
        if in_check:
            moves = board.legal_moves()
            if not moves:
                return -MATE_SCORE + ply
            best = -_INF
            for move in self._ordered_moves(board, moves, None, ply):
                board.make_move(move)
                try:
                    score = -self._quiescence(board, -beta, -alpha, ply + 1)
                finally:
                    board.unmake_move()
                if score > best:
                    best = score
                if score > alpha:
                    alpha = score
                if alpha >= beta:
                    break
            return best
        stand_pat = color * self._evaluator(board)
        if stand_pat >= beta:
            return beta
        if stand_pat > alpha:
            alpha = stand_pat
        best = stand_pat
        captures = [
            m for m in board.pseudo_legal_moves(color)
            if not move_is_drop(m) and board.squares[move_to_sq(m)] != 0
        ]
        for move in self._ordered_moves(board, captures, None, ply):
            if not move_is_promotion(move):
                victim = board.squares[move_to_sq(move)]
                if stand_pat + PIECE_VALUES[abs(victim)] + 200 <= alpha:
                    continue
            board.make_move(move)
            try:
                if board.is_attacked(board.king_square(color), -color):
                    continue
                score = -self._quiescence(board, -beta, -alpha, ply + 1)
            finally:
                board.unmake_move()
            if score > best:
                best = score
            if score > alpha:
                alpha = score
            if alpha >= beta:
                break
        return best

    def _is_capture(self, board, move):
        """盤上の駒を取る手かどうかを返す。"""
        return not move_is_drop(move) and board.squares[move_to_sq(move)] != 0

    def _record_killer(self, ply, move):
        """βカットを起こした静かな手を、その深さのキラー手として記録する。"""
        killers = self._killers.setdefault(ply, [])
        if move in killers:
            killers.remove(move)
        killers.insert(0, move)
        del killers[2:]

    def _ordered_moves(self, board, moves, tt_move, ply):
        """置換表の手、取る手、キラー手、履歴の順に手を優先付けする。"""
        killers = self._killers.get(ply, [])

        def key(move):
            score = 0
            if tt_move is not None and move == tt_move:
                score += 100_000_000
            if not move_is_drop(move):
                victim = board.squares[move_to_sq(move)]
                if victim != 0:
                    attacker = board.squares[move_from_sq(move)]
                    score += 10_000_000 \
                        + PIECE_VALUES[abs(victim)] * 16 \
                        - PIECE_VALUES[abs(attacker)]
            if move in killers:
                score += 1_000_000 - killers.index(move) * 1000
            if move_is_promotion(move):
                score += 100_000
            score += self._history.get(move, 0)
            return score

        return sorted(moves, key=key, reverse=True)
