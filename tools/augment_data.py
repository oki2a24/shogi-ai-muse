"""教師データに駒構成の異なる局面を追加する拡張ツール。

自己対局の局面では大駒が盤上に残っていることが多く、駒の有無が
ほとんど変わらないため、学習だけでは駒そのものの価値が身に
付きにくい。そこで既存の局面から駒を1枚取り除く（または持ち駒に
移す）変形局面を作り、教師エンジンの探索評価値でラベル付けする。

変形局面には勝敗ラベルが対応しないため、result には探索評価値の
勝率換算値を入れ、学習目標が探索評価値そのものになるようにする。

使い方:
    python3 tools/augment_data.py --data tools/data/all.jsonl \
        --every 3 --nodes 1200 --out tools/data/augmented.jsonl
"""

import argparse
import copy
import json
import math
import os
import random
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import (
    DEMOTE_TO, EMPTY, HAND_INDEX, KING, Board,
)
from shogi_ai.search import MATE_SCORE, Searcher


def make_variant(board, rng):
    """盤上の駒を1枚取り除くか持ち駒に移した変形局面を返す。

    変形できない場合（駒がない等）は None を返す。手番側に王手が
    かかっている局面と、手番側が相手の玉に王手をかけている局面
    （非合法な配置）は対象外とする。
    """
    candidates = [
        sq for sq, piece in enumerate(board.squares)
        if piece != EMPTY and abs(piece) != KING
    ]
    if not candidates:
        return None
    sq = rng.choice(candidates)
    piece = board.squares[sq]
    owner = 1 if piece > 0 else -1
    variant = copy.deepcopy(board)
    variant.squares[sq] = EMPTY
    if rng.random() < 0.5:
        base_type = DEMOTE_TO.get(abs(piece), abs(piece))
        variant.hands[owner][HAND_INDEX[base_type]] += 1
    variant = Board.from_sfen(variant.to_sfen())
    if variant.in_check(variant.turn):
        return None
    if variant.in_check(-variant.turn):
        return None
    return variant


def main():
    """コマンドライン引数を読み、変形局面を生成してJSONLに書く。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", required=True)
    parser.add_argument("--every", type=int, default=3)
    parser.add_argument("--nodes", type=int, default=1200)
    parser.add_argument("--seed", type=int, default=777)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    searcher = Searcher()
    sources = []
    with open(args.data, encoding="utf-8") as f:
        for i, line in enumerate(f):
            if i % args.every == 0:
                sources.append(json.loads(line)["sfen"])
    total = 0
    with open(args.out, "w", encoding="utf-8") as f:
        for i, sfen in enumerate(sources):
            board = Board.from_sfen(sfen)
            variant = make_variant(board, rng)
            if variant is None:
                continue
            move, score = searcher.search_bestmove(
                variant, max_depth=30, node_limit=args.nodes
            )
            if move is None or abs(score) >= MATE_SCORE - 1000:
                continue
            sente_score = score * variant.turn
            result = 1.0 / (1.0 + math.exp(-sente_score / 400.0))
            f.write(json.dumps({
                "sfen": variant.to_sfen(),
                "score": sente_score,
                "result": result,
            }) + "\n")
            total += 1
            if (i + 1) % 500 == 0:
                print(f"{i + 1}/{len(sources)} sources, "
                      f"{total} variants", flush=True)
    print(f"done: {total} variants -> {args.out}")


if __name__ == "__main__":
    main()
