"""教師データからNNUEの重みを学習するツール。

各レコードの目標は、探索評価値が示す勝率と実際の勝敗を半々に
混ぜたものを、評価値の物差し（尺度400のロジット）へ戻して作る。
データを学習用と検証用に分け、エポックごとに両方の誤差を表示
しながら学習する。保存するのは最終エポックの重みではなく、
検証誤差が最小だったエポックの重み（過学習の回避）。

使い方:
    python3 tools/train.py --data tools/data/positions.jsonl \
        --epochs 12 --out shogi_ai/weights.json
"""

import argparse
import copy
import json
import math
import os
import random
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board
from shogi_ai.nnue import Network, extract_features

_SCALE = 400.0


def _sigmoid(x):
    """シグモイド関数。"""
    if x < -60:
        return 0.0
    if x > 60:
        return 1.0
    return 1.0 / (1.0 + math.exp(-x))


def _target_score(score, result):
    """探索評価値と勝敗から、目標スコア（評価値の物差し）を作る。"""
    p = 0.5 * _sigmoid(score / _SCALE) + 0.5 * result
    p = min(0.98, max(0.02, p))
    return _SCALE * math.log(p / (1.0 - p))


def load_samples(path):
    """JSONLの教師データを (特徴量列, 目標スコア) の列に変換する。"""
    samples = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            record = json.loads(line)
            board = Board.from_sfen(record["sfen"])
            target = _target_score(record["score"], record["result"])
            samples.append((extract_features(board), target))
    return samples


def main():
    """引数を読み、学習して重みを保存する。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", required=True)
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--lr", type=float, default=0.1)
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    samples = load_samples(args.data)
    rng.shuffle(samples)
    holdout = samples[::10]
    train = [s for i, s in enumerate(samples) if i % 10 != 0]
    print(f"samples: train={len(train)} holdout={len(holdout)}", flush=True)

    network = Network(seed=args.seed)
    print(f"initial loss: train={network.mean_loss(train):.4f} "
          f"holdout={network.mean_loss(holdout):.4f}", flush=True)
    best_holdout = float("inf")
    best_state = None
    best_epoch = 0
    for epoch in range(args.epochs):
        lr = args.lr * (0.85 ** epoch)
        rng.shuffle(train)
        network.train_epoch(train, lr=lr)
        holdout_loss = network.mean_loss(holdout)
        print(f"epoch {epoch + 1}/{args.epochs} (lr={lr:.3f}): "
              f"train={network.mean_loss(train):.4f} "
              f"holdout={holdout_loss:.4f}", flush=True)
        if holdout_loss < best_holdout:
            best_holdout = holdout_loss
            best_state = copy.deepcopy(network.__dict__)
            best_epoch = epoch + 1
    if best_state is not None:
        network.__dict__.update(best_state)
    print(f"best holdout {best_holdout:.4f} at epoch {best_epoch}")
    network.save(args.out)
    print(f"saved weights -> {args.out}")


if __name__ == "__main__":
    main()
