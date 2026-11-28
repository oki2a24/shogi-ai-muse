"""USIエンジン同士の対局マッチ。局面管理と合法手判定はPython版で行う。

使い方:
    python3 tools/match_usi.py "<エンジンAのコマンド>" "<エンジンBのコマンド>" \
        [局数] [1手のミリ秒] [Aの表示名] [Bの表示名]

序盤4手はランダムに指して多様性を確保し、先後は局ごとに入れ替える。
同一局面4回で引き分け、256手で打ち切って引き分けとする。
"""

import random
import shlex
import subprocess
import sys
import os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board, STARTPOS_SFEN, move_to_usi

MAX_PLY = 256


class Engine:
    """USIエンジンとの通信を担う簡易クライアント。"""

    def __init__(self, cmd):
        self.proc = subprocess.Popen(
            shlex.split(cmd), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, cwd=os.path.join(os.path.dirname(__file__), ".."),
        )

    def send(self, line):
        """コマンドを1行送る。"""
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def bestmove(self, moves_usi, movetime):
        """現在の棋譜に対する最善手をエンジンに聞く。

        movetime が "n<数値>" の形式なら固定ノード数で指させる
        （マシンの負荷に左右されない比較用）。
        """
        position = "position startpos"
        if moves_usi:
            position += " moves " + " ".join(moves_usi)
        self.send(position)
        if isinstance(movetime, str) and movetime.startswith("n"):
            self.send(f"go nodes {movetime[1:]}")
        else:
            self.send(f"go movetime {movetime}")
        while True:
            line = self.proc.stdout.readline().strip()
            if line.startswith("bestmove"):
                return line.split()[1]

    def close(self):
        """エンジンを終了する。"""
        self.send("quit")
        self.proc.wait(timeout=10)


def play_game(engine_a, engine_b, a_is_sente, seed, movetime):
    """1局指し、(勝者, 手数) を返す。勝者は 'A' / 'B' / 'draw'。"""
    board = Board.from_sfen(STARTPOS_SFEN)
    rng = random.Random(seed)
    moves_usi = []
    seen = {board.hash: 1}
    for ply in range(MAX_PLY):
        legal = board.legal_moves()
        if not legal:
            winner_is_sente = board.turn != 1  # 手番側に手がなく負け
            return ("A" if winner_is_sente == a_is_sente else "B"), ply
        if ply < 4:
            move = rng.choice(legal)
        else:
            sente_turn = board.turn == 1
            engine = engine_a if sente_turn == a_is_sente else engine_b
            usi = engine.bestmove(moves_usi, movetime)
            if usi == "resign":
                return ("B" if sente_turn == a_is_sente else "A"), ply
            move = board.parse_usi_move(usi)
            assert move in legal, f"illegal move {usi} at ply {ply}"
        board.make_move(move)
        moves_usi.append(move_to_usi(move))
        seen[board.hash] = seen.get(board.hash, 0) + 1
        if seen[board.hash] >= 4:
            return "draw", ply + 1
    return "draw", MAX_PLY


def main():
    """マッチを行い、結果を表示する。"""
    cmd_a, cmd_b = sys.argv[1], sys.argv[2]
    games = int(sys.argv[3]) if len(sys.argv) > 3 else 10
    movetime = sys.argv[4] if len(sys.argv) > 4 else 300
    if isinstance(movetime, str) and not movetime.startswith("n"):
        movetime = int(movetime)
    name_a = sys.argv[5] if len(sys.argv) > 5 else "A"
    name_b = sys.argv[6] if len(sys.argv) > 6 else "B"
    engine_a = Engine(cmd_a)
    engine_b = Engine(cmd_b)
    try:
        tally = {"A": 0, "B": 0, "draw": 0}
        for g in range(games):
            a_is_sente = g % 2 == 0
            winner, plies = play_game(
                engine_a, engine_b, a_is_sente, seed=3000 + g,
                movetime=movetime,
            )
            tally[winner] += 1
            side = "先手" if a_is_sente else "後手"
            print(f"game {g + 1}: {name_a}({side}) winner={winner} "
                  f"plies={plies}", flush=True)
        print(f"RESULT {name_a} {tally['A']} - {tally['B']} {name_b}, "
              f"draws {tally['draw']}")
    finally:
        engine_a.close()
        engine_b.close()


if __name__ == "__main__":
    main()
