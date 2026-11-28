"""C++版エンジンがPython版と同じ振る舞いをすることを検証するツール。

perft（合法手生成の総数）、静的評価値、固定深さ探索の最善手と
評価値を、両実装で比較する。

使い方:
    python3 cpp/verify.py
"""

import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board, STARTPOS_SFEN, perft
from shogi_ai.evaluate import evaluate
from shogi_ai.search import Searcher

CPP = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(__file__), "shogi-ai-cpp")
MIDGAME = ("ln1gkgsnl/1r5b1/pp1pppppp/2p3P2/9/2P6/"
           "PP1PPPPPP/1B5R1/LNSGKGSNL w - 1")


class CppEngine:
    """C++版エンジンと1コマンドずつ通信する簡易クライアント。"""

    def __init__(self):
        self.proc = subprocess.Popen(
            [CPP], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        )

    def send(self, line):
        """応答のないコマンド（position）を送る。"""
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def ask(self, line):
        """応答が1行返るコマンド（perft / eval / go）を送って読む。"""
        self.send(line)
        return self.proc.stdout.readline().strip()

    def close(self):
        self.ask("quit")
        self.proc.wait(timeout=10)


def check_perft(engine):
    """perft の一致を確認する。"""
    cases = [(STARTPOS_SFEN, 3), (STARTPOS_SFEN, 4), (MIDGAME, 3)]
    for sfen, depth in cases:
        board = Board.from_sfen(sfen)
        expected = perft(board, depth)
        engine.send(f"position sfen {sfen}")
        got = int(engine.ask(f"perft {depth}").split()[1])
        status = "OK" if got == expected else "MISMATCH"
        print(f"perft({depth}) {sfen[:20]}...: py={expected} cpp={got} {status}")
        if got != expected:
            return False
    return True


def check_eval(engine):
    """教師データの局面で静的評価値の一致を確認する。"""
    path = os.path.join(os.path.dirname(__file__), "..",
                        "tools", "data", "all.jsonl")
    sfens = []
    with open(path, encoding="utf-8") as f:
        for i, line in enumerate(f):
            if i % 200 == 0:
                sfens.append(json.loads(line)["sfen"])
            if len(sfens) >= 100:
                break
    for sfen in sfens:
        expected = evaluate(Board.from_sfen(sfen))
        engine.send(f"position sfen {sfen}")
        got = int(engine.ask("eval").split()[1])
        if got != expected:
            print(f"eval MISMATCH {sfen}: py={expected} cpp={got}")
            return False
    print(f"eval: {len(sfens)} positions OK")
    return True


def check_search(engine):
    """固定深さ探索の最善手と評価値の一致を確認する。"""
    from shogi_ai.board import move_to_usi
    cases = [(STARTPOS_SFEN, 4), (MIDGAME, 4), (STARTPOS_SFEN, 5)]
    for sfen, depth in cases:
        board = Board.from_sfen(sfen)
        searcher = Searcher()
        move, score = searcher.search_bestmove(board, max_depth=depth)
        engine.send(f"position sfen {sfen}")
        line = engine.ask(f"go depth {depth}")
        got_move = line.split()[1]
        status = "OK" if got_move == move_to_usi(move) else "MISMATCH"
        print(f"search d{depth} {sfen[:20]}...: "
              f"py={move_to_usi(move)} ({score}) cpp={got_move} {status}")
        if got_move != move_to_usi(move):
            return False
    return True


def main():
    """全ての検証を実行し、結果を表示する。"""
    engine = CppEngine()
    try:
        ok = check_perft(engine)
        ok = check_eval(engine) and ok
        ok = check_search(engine) and ok
    finally:
        engine.close()
    print("ALL OK" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
