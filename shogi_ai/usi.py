"""USIプロトコルの入出力を担当するモジュール。

将棋GUIと標準入出力で通信し、usi / isready / position / go などの
コマンドに応答する。探索は同期的に実行するため、探索中の stop には
対応しない（時間指定のある go では制限時間内に必ず応答する）。

起動方法: python3 -m shogi_ai.usi
"""

import sys

from .board import STARTPOS_SFEN, Board, move_to_usi
from .book import lookup as book_lookup
from .nnue import evaluate as nnue_evaluate, weights_available
from .search import Searcher

_DEFAULT_DEPTH = 30


class Engine:
    """USIエンジンの状態とコマンド処理を持つクラス。"""

    def __init__(self):
        """初期局面と探索器を用意する。

        学習済みの重みがあればNNUE評価を、なければ手作り評価を使う。
        """
        self.board = Board.from_sfen(STARTPOS_SFEN)
        self._evaluator = nnue_evaluate if weights_available() else None
        self.searcher = Searcher(evaluator=self._evaluator)

    def receive(self, line):
        """USIコマンド1行を処理し、出力行のリストを返す。"""
        tokens = line.strip().split()
        if not tokens:
            return []
        command = tokens[0]
        if command == "usi":
            return ["id name shogi-ai", "id author Muse", "usiok"]
        if command == "isready":
            return ["readyok"]
        if command == "usinewgame":
            self.searcher = Searcher(evaluator=self._evaluator)
            self.board = Board.from_sfen(STARTPOS_SFEN)
            return []
        if command == "position":
            self._set_position(tokens)
            return []
        if command == "go":
            return [self._go(tokens)]
        if command == "d":
            return [self.board.to_sfen()]
        return []

    # ------------------------------------------------------------------
    # 内部実装
    # ------------------------------------------------------------------
    def _set_position(self, tokens):
        """position コマンドを解釈し、局面と棋譜を反映する。"""
        if tokens[1] == "startpos":
            self.board = Board.from_sfen(STARTPOS_SFEN)
            rest = tokens[2:]
        else:
            sfen = " ".join(tokens[2:6])
            self.board = Board.from_sfen(sfen)
            rest = tokens[6:]
        if rest and rest[0] == "moves":
            for usi_move in rest[1:]:
                self.board.make_move(self.board.parse_usi_move(usi_move))

    def _go(self, tokens):
        """go コマンドを解釈して探索し、bestmove 行を返す。

        定跡に載っている局面では、探索せずに定跡手を返す。
        """
        book_move = book_lookup(self.board)
        if book_move is not None:
            return "bestmove " + book_move
        max_depth, time_limit, node_limit = self._parse_go(tokens)
        move, _score = self.searcher.search_bestmove(
            self.board,
            max_depth=max_depth,
            time_limit=time_limit,
            node_limit=node_limit,
        )
        if move is None:
            return "bestmove resign"
        return "bestmove " + move_to_usi(move)

    def _parse_go(self, tokens):
        """go の引数から (最大深さ, 制限時間[秒], ノード上限) を決める。

        時間の配分は簡易なものとする。秒読みがある場合はその8割、
        持ち時間制の場合は残り時間の15分の1と増加分の半分を使う。
        """
        params = {}
        i = 1
        while i < len(tokens):
            key = tokens[i]
            if key in ("btime", "wtime", "byoyomi", "binc", "winc",
                       "movetime", "depth", "nodes") and i + 1 < len(tokens):
                params[key] = int(tokens[i + 1])
                i += 2
            else:
                params[key] = True
                i += 1
        if "depth" in params:
            return params["depth"], None, None
        if "nodes" in params:
            return _DEFAULT_DEPTH, None, params["nodes"]
        if "movetime" in params:
            return _DEFAULT_DEPTH, params["movetime"] / 1000 * 0.95, None
        if params.get("byoyomi"):
            return _DEFAULT_DEPTH, params["byoyomi"] / 1000 * 0.8, None
        remaining_key = "btime" if self.board.turn > 0 else "wtime"
        inc_key = "binc" if self.board.turn > 0 else "winc"
        if remaining_key in params:
            limit = params[remaining_key] / 1000 / 15 \
                + params.get(inc_key, 0) / 1000 * 0.5
            return _DEFAULT_DEPTH, max(0.05, min(limit, 30.0)), None
        return 4, None, None


def main():
    """標準入力からUSIコマンドを読み、応答を標準出力へ返す。"""
    engine = Engine()
    for line in sys.stdin:
        if line.strip() == "quit":
            break
        for output in engine.receive(line):
            print(output, flush=True)


if __name__ == "__main__":
    main()
