"""SPRT 判定用の序盤局面集を、自前コーパスから決定的に生成する。

使い方:
    python3 tools/make_openings.py [--corpus <コーパス.jsonl.gz>]
        [--out <出力先>] [--count 256] [--min-move 16] [--max-move 48]
        [--max-abs-score 100]

自己対局由来のコーパス（外部棋譜は使わない、ADR-0001）から、
手数が指定範囲にあり教師スコアが互角に近い局面を抽出する。
合法手が存在することと局面の重複排除を確認し、候補全体から
等間隔に選ぶことで、同じコーパスからは常に同じ局面集が得られる
（決定的サンプリング）。
"""

import argparse
import gzip
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board


def position_key(sfen):
    """重複判定用のキー（盤面・手番・持ち駒。手数は除く）。"""
    parts = sfen.split()
    return " ".join(parts[:3])


def collect_candidates(corpus_path, min_move, max_move, max_abs_score):
    """条件に合う合法な局面を、コーパスの出現順に集める。"""
    candidates = []
    seen = set()
    opener = gzip.open if corpus_path.endswith(".gz") else open
    with opener(corpus_path, "rt", encoding="utf-8") as f:
        for line in f:
            entry = json.loads(line)
            sfen = entry["sfen"]
            parts = sfen.split()
            move_no = int(parts[-1])
            if not (min_move <= move_no <= max_move):
                continue
            if abs(entry["score"]) > max_abs_score:
                continue
            key = position_key(sfen)
            if key in seen:
                continue
            try:
                board = Board.from_sfen(sfen)
                if not board.legal_moves():
                    continue
            except Exception:
                continue
            seen.add(key)
            candidates.append(sfen)
    return candidates


def pick_evenly(candidates, count):
    """候補全体から等間隔に count 件選ぶ（決定的）。"""
    if len(candidates) <= count:
        return candidates
    step = len(candidates) / count
    return [candidates[int(i * step)] for i in range(count)]


def main():
    """局面集を生成してファイルへ書き出す。"""
    parser = argparse.ArgumentParser()
    base = os.path.join(os.path.dirname(__file__), "..")
    parser.add_argument(
        "--corpus",
        default=os.path.join(base, "tools", "data", "round23_corpus.jsonl.gz"))
    parser.add_argument(
        "--out",
        default=os.path.join(base, "tools", "sprt_openings.txt"))
    parser.add_argument("--count", type=int, default=256)
    parser.add_argument("--min-move", type=int, default=16)
    parser.add_argument("--max-move", type=int, default=48)
    parser.add_argument("--max-abs-score", type=int, default=100)
    args = parser.parse_args()

    candidates = collect_candidates(
        args.corpus, args.min_move, args.max_move, args.max_abs_score)
    picked = pick_evenly(candidates, args.count)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write("# SPRT 判定用序盤局面集（tools/make_openings.py で生成）\n")
        f.write(f"# 出典: {os.path.basename(args.corpus)}"
                "（自己対局由来、外部棋譜なし）\n")
        f.write(f"# 条件: 手数 {args.min_move}〜{args.max_move}、"
                f"|score| <= {args.max_abs_score}、"
                f"候補 {len(candidates)} 件から等間隔に {len(picked)} 件\n")
        for sfen in picked:
            f.write(sfen + "\n")
    print(f"candidates={len(candidates)} picked={len(picked)} -> {args.out}")


if __name__ == "__main__":
    main()
