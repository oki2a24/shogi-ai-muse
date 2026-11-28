"""NNUE型の学習型評価関数を担当するモジュール。

外部ライブラリを使わず、標準ライブラリだけで特徴量抽出・推論・
学習（誤差逆伝播）を実装する。構成は次のとおり。

- 特徴量: 両玉それぞれの視点から見た「玉との相対位置にある駒」と
  持ち駒を疎な特徴とする。相対位置は段の差（17通り）と、玉の筋を
  軸に左右を折り畳んだ筋の差（9通り）で表す。
- 第1層: 特徴に対応する重み行の合計（アキュムレータ）。視点ごとに
  64次元で、2視点分を連結する。
- 後段: 128→32→32→1 の小さな全結合層（活性化はReLU）。
- 出力: 先手視点の評価値。歩の価値を約100とする物差しに合わせ、
  学習時は目標スコアとの二乗誤差（尺度400で割って正規化）を取る。

重みは weights.json がモジュールと同じ場所にあればそれを読み、
なければ固定シードで初期化した未学習の重みを使う。
"""

import json
import os
import random

from .board import (
    BISHOP, DRAGON, GOLD, HAND_TYPES, HORSE, KING, KNIGHT, LANCE, PAWN,
    PKNIGHT, PLANCE, PPAWN, PSILVER, ROOK, SENTE, SILVER,
)

_TYPE_ORDER = (
    PAWN, LANCE, KNIGHT, SILVER, GOLD, BISHOP, ROOK,
    PPAWN, PLANCE, PKNIGHT, PSILVER, HORSE, DRAGON,
)
_TYPE_INDEX = {t: i for i, t in enumerate(_TYPE_ORDER)}
_HAND_CAPS = {PAWN: 4, LANCE: 2, KNIGHT: 2, SILVER: 2, GOLD: 2,
              BISHOP: 2, ROOK: 2}

_BOARD_FEATURES = 26 * 17 * 9
_HAND_OFFSETS = {}
_offset = 0
for _t in HAND_TYPES:
    _HAND_OFFSETS[_t] = _offset
    _offset += _HAND_CAPS[_t]
_HAND_FEATURES = _offset * 2

INPUT_HALF = _BOARD_FEATURES + _HAND_FEATURES
INPUT_DIM = INPUT_HALF * 2
L1 = 64
HIDDEN = 32
SCORE_SCALE = 400.0
_GRAD_CLIP = 0.05

_WEIGHTS_PATH = os.path.join(os.path.dirname(__file__), "weights.json")


def extract_features(board):
    """局面から有効な特徴量のインデックス列を返す。

    玉を除く盤上の全駒と持ち駒が、先手玉の視点と後手玉の視点の
    両方について特徴になる。同じ特徴が複数の駒から生じる場合は
    その回数だけ列に現れる（アキュムレータでその回数分加算される）。
    """
    features = []
    for perspective in (SENTE, -SENTE):
        base = 0 if perspective == SENTE else INPUT_HALF
        king_sq = board.king_square(perspective)
        kx, ky = king_sq % 9, king_sq // 9
        if perspective != SENTE:
            kx, ky = 8 - kx, 8 - ky
        for sq, piece in enumerate(board.squares):
            if piece == 0 or abs(piece) == KING:
                continue
            x, y = sq % 9, sq // 9
            if perspective == SENTE:
                px, py, own = x, y, piece > 0
            else:
                px, py, own = 8 - x, 8 - y, piece < 0
            code = _TYPE_INDEX[abs(piece)] + (0 if own else 13)
            rel_y = py - ky + 8
            rel_x = abs(px - kx)
            features.append(base + (code * 17 + rel_y) * 9 + rel_x)
        hand_base = base + _BOARD_FEATURES
        for is_enemy, color in ((False, perspective), (True, -perspective)):
            hand = board.hands[color]
            for piece_type in HAND_TYPES:
                count = hand[board.hand_index(piece_type)]
                if count == 0:
                    continue
                bucket = min(count, _HAND_CAPS[piece_type]) - 1
                idx = hand_base + (16 if is_enemy else 0) \
                    + _HAND_OFFSETS[piece_type] + bucket
                features.append(idx)
    return features


class Network:
    """NNUE型ネットワークの重みと推論・学習を持つクラス。"""

    def __init__(self, seed=0):
        """固定シードで重みを初期化する。

        各層の活性化が極端に小さくならないよう、入力数に応じた
        He初期化の尺度（一様分布の幅）で初期化する。
        """
        rng = random.Random(seed)
        self.w1 = [[rng.uniform(-0.19, 0.19) for _ in range(L1)]
                   for _ in range(INPUT_DIM)]
        self.b1 = [0.0] * (L1 * 2)
        self.w2 = [[rng.uniform(-0.22, 0.22) for _ in range(L1 * 2)]
                   for _ in range(HIDDEN)]
        self.b2 = [0.0] * HIDDEN
        self.w3 = [[rng.uniform(-0.43, 0.43) for _ in range(HIDDEN)]
                   for _ in range(HIDDEN)]
        self.b3 = [0.0] * HIDDEN
        self.w4 = [rng.uniform(-0.31, 0.31) for _ in range(HIDDEN)]
        self.b4 = 0.0

    def zero_(self):
        """全ての重みとバイアスを0にする（テスト用）。"""
        self.w1 = [[0.0] * L1 for _ in range(INPUT_DIM)]
        self.b1 = [0.0] * (L1 * 2)
        self.w2 = [[0.0] * (L1 * 2) for _ in range(HIDDEN)]
        self.b2 = [0.0] * HIDDEN
        self.w3 = [[0.0] * HIDDEN for _ in range(HIDDEN)]
        self.b3 = [0.0] * HIDDEN
        self.w4 = [0.0] * HIDDEN
        self.b4 = 0.0

    # ------------------------------------------------------------------
    # 推論
    # ------------------------------------------------------------------
    def _forward_cache(self, features):
        """推論し、学習に必要な中間値も返す。"""
        acc = list(self.b1)
        for f in features:
            row = self.w1[f]
            half = 0 if f < INPUT_HALF else L1
            for j in range(L1):
                acc[half + j] += row[j]
        h1_pre = [
            sum(self.w2[i][k] * acc[k] for k in range(L1 * 2)) + self.b2[i]
            for i in range(HIDDEN)
        ]
        h1 = [v if v > 0.0 else 0.0 for v in h1_pre]
        h2_pre = [
            sum(self.w3[i][k] * h1[k] for k in range(HIDDEN)) + self.b3[i]
            for i in range(HIDDEN)
        ]
        h2 = [v if v > 0.0 else 0.0 for v in h2_pre]
        out = sum(self.w4[k] * h2[k] for k in range(HIDDEN)) + self.b4
        return out, (acc, h1_pre, h1, h2_pre, h2)

    def forward(self, features):
        """特徴量列から先手視点の評価値（実数）を返す。"""
        out, _cache = self._forward_cache(features)
        return out

    # ------------------------------------------------------------------
    # 学習
    # ------------------------------------------------------------------
    def mean_loss(self, samples):
        """サンプル集合に対する平均二乗誤差（尺度400で正規化）を返す。

        サンプルは (特徴量列, 目標スコア) の組で、目標スコアは
        出力と同じ評価値の物差しで与える。
        """
        total = 0.0
        for features, target in samples:
            diff = (self.forward(features) - target) / SCORE_SCALE
            total += diff ** 2
        return total / max(1, len(samples))

    def train_epoch(self, samples, lr):
        """サンプル集合を1周し、確率的勾配降下で重みを更新する。"""
        for features, target in samples:
            self._train_sample(features, target, lr)

    def _train_sample(self, features, target, lr):
        """1サンプルについて誤差逆伝播で重みを更新する。

        出力勾配は ±_GRAD_CLIP に切り取り、大きな誤差のサンプルが
        一度に重みを壊して活性化を死なせることを防ぐ。
        """
        out, (acc, h1_pre, h1, h2_pre, h2) = self._forward_cache(features)
        g = 2.0 * (out - target) / (SCORE_SCALE ** 2)
        g = max(-_GRAD_CLIP, min(_GRAD_CLIP, g))
        d2 = [g * self.w4[j] if h2_pre[j] > 0.0 else 0.0
              for j in range(HIDDEN)]
        d1 = [
            sum(d2[j] * self.w3[j][i] for j in range(HIDDEN))
            if h1_pre[i] > 0.0 else 0.0
            for i in range(HIDDEN)
        ]
        dx = [
            sum(d1[i] * self.w2[i][k] for i in range(HIDDEN))
            for k in range(L1 * 2)
        ]
        for j in range(HIDDEN):
            self.w4[j] -= lr * g * h2[j]
        self.b4 -= lr * g
        for j in range(HIDDEN):
            for i in range(HIDDEN):
                self.w3[j][i] -= lr * d2[j] * h1[i]
            self.b3[j] -= lr * d2[j]
        for i in range(HIDDEN):
            for k in range(L1 * 2):
                self.w2[i][k] -= lr * d1[i] * acc[k]
            self.b2[i] -= lr * d1[i]
        for k in range(L1 * 2):
            self.b1[k] -= lr * dx[k]
        for f in features:
            row = self.w1[f]
            half = 0 if f < INPUT_HALF else L1
            for j in range(L1):
                row[j] -= lr * dx[half + j]

    # ------------------------------------------------------------------
    # 保存と読み込み
    # ------------------------------------------------------------------
    def save(self, path):
        """重みをJSONで保存する。"""
        def rounded(matrix):
            return [[round(v, 6) for v in row] for row in matrix]

        data = {
            "w1": rounded(self.w1),
            "b1": [round(v, 6) for v in self.b1],
            "w2": rounded(self.w2),
            "b2": [round(v, 6) for v in self.b2],
            "w3": rounded(self.w3),
            "b3": [round(v, 6) for v in self.b3],
            "w4": [round(v, 6) for v in self.w4],
            "b4": round(self.b4, 6),
        }
        with open(path, "w", encoding="utf-8") as fh:
            json.dump(data, fh)

    @classmethod
    def load(cls, path):
        """保存した重みを読み込んだネットワークを返す。"""
        with open(path, encoding="utf-8") as fh:
            data = json.load(fh)
        network = cls.__new__(cls)
        network.w1 = data["w1"]
        network.b1 = data["b1"]
        network.w2 = data["w2"]
        network.b2 = data["b2"]
        network.w3 = data["w3"]
        network.b3 = data["b3"]
        network.w4 = data["w4"]
        network.b4 = data["b4"]
        return network


def weights_available():
    """学習済みの重みファイルが存在するかを返す。"""
    return os.path.exists(_WEIGHTS_PATH)


_default_network = None
_eval_cache = {}


def _get_default_network():
    """評価用の既定ネットワークを返す（重みファイルがあればそれを使う）。"""
    global _default_network
    if _default_network is None:
        if os.path.exists(_WEIGHTS_PATH):
            _default_network = Network.load(_WEIGHTS_PATH)
        else:
            _default_network = Network(seed=0)
    return _default_network


def evaluate(board):
    """学習型評価で局面を先手視点で評価する。"""
    cached = _eval_cache.get(board.hash)
    if cached is not None:
        return cached
    value = int(round(_get_default_network().forward(extract_features(board))))
    if len(_eval_cache) > 100_000:
        _eval_cache.clear()
    _eval_cache[board.hash] = value
    return value
