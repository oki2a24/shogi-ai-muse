"""NNUE学習用の教師データを自己対局で生成するツール。

現行エンジン（手作り評価）同士を対局させ、各局面について
「局面（SFEN）、探索評価値（先手視点）、最終結果（先手視点で
勝ち1・引き分け0.5・負け0）」を記録する。序盤はランダムな手で
多様化し、対局中も一定確率でランダムな手を混ぜて、ミスをした
局面や不利な局面も教師データに含まれるようにする。

王手がかかっている局面と、詰みが見えている局面は記録しない。

使い方:
    python3 tools/generate_data.py --games 110 --nodes 1500 \
        --out tools/data/positions.jsonl
"""

import argparse
import json
import random
import sys
import os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board, STARTPOS_SFEN, move_to_usi
from shogi_ai.search import MATE_SCORE, Searcher


def play_game(rng, nodes):
    """1局指し、(記録候補のリスト, 先手視点の結果) を返す。

    記録候補は (SFEN, 先手視点の探索評価値) の組。
    """
    board = Board.from_sfen(STARTPOS_SFEN)
    searcher = Searcher()
    records = []
    seen = {}
    for _ in range(6):
        legal = board.legal_moves()
        board.make_move(rng.choice(legal))
    result = 0.5
    for ply in range(200):
        legal = board.legal_moves()
        if not legal:
            result = 0.0 if board.turn > 0 else 1.0
            break
        move, score = searcher.search_bestmove(
            board, max_depth=30, node_limit=nodes
        )
        if move is None:
            result = 0.0 if board.turn > 0 else 1.0
            break
        if score < -MATE_SCORE + 1000:
            result = 0.0 if board.turn > 0 else 1.0
            break
        if ply >= 40 and abs(score) > 2500:
            # 形勢が決着していれば、勝敗を確定して打ち切る。
            result = 1.0 if score * board.turn > 0 else 0.0
            break
        if ply >= 2 and not board.in_check(board.turn) \
                and abs(score) < MATE_SCORE - 1000:
            records.append((board.to_sfen(), score * board.turn))
        if rng.random() < 0.08:
            move = rng.choice(legal)
        board.make_move(move)
        key = board.to_sfen().rsplit(" ", 1)[0]
        seen[key] = seen.get(key, 0) + 1
        if seen[key] >= 4:
            break
    return records, result


def main():
    """コマンドライン引数を読み、対局を回してJSONLに書き出す。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("--games", type=int, default=110)
    parser.add_argument("--nodes", type=int, default=1500)
    parser.add_argument("--seed", type=int, default=20261128)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    rng = random.Random(args.seed)
    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    total = 0
    with open(args.out, "w", encoding="utf-8") as f:
        for game in range(args.games):
            records, result = play_game(rng, args.nodes)
            for sfen, score in records:
                f.write(json.dumps(
                    {"sfen": sfen, "score": score, "result": result}
                ) + "\n")
                total += 1
            print(f"game {game + 1}/{args.games}: "
                  f"positions so far={total}", flush=True)
    print(f"done: {total} positions -> {args.out}")


if __name__ == "__main__":
    main()
