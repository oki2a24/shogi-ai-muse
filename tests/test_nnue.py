"""NNUE（学習型評価）のテスト。"""

import os
import tempfile
import unittest

from shogi_ai.board import Board
from shogi_ai.nnue import (
    INPUT_DIM, INPUT_HALF, Network, extract_features,
)


class TestFeatures(unittest.TestCase):
    """特徴量抽出の公開された振る舞いのテスト。"""

    def test_startpos_feature_count(self):
        # why: 特徴量の数が駒の数と対応しなければ、学習も推論も成り立たないため
        board = Board.from_sfen(
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
        )
        features = extract_features(board)
        # 玉を除く38枚が両視点で特徴になる。持ち駒はなし。
        # 玉の筋を軸に左右を折り畳むため、同じ特徴が複数枚から生じることもある。
        self.assertEqual(len(features), 76)
        self.assertTrue(all(0 <= f < INPUT_DIM for f in features))

    def test_hand_pieces_become_features(self):
        # why: 将棋では持ち駒が戦力の大きな部分を占め、特徴に現れる必要があるため
        board = Board.from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1")
        features = extract_features(board)
        # 盤上の駒は玉のみ（特徴なし）。持ち金が両視点で1つずつ特徴になる。
        self.assertEqual(len(features), 2)

    def test_perspectives_are_symmetric(self):
        # why: 先後の視点で同じ関係が同じ特徴にならなければ、学習結果が先後に偏るため
        sente_pawn = Board.from_sfen("4k4/9/9/9/9/9/9/4P4/4K4 b - 1")
        gote_pawn = Board.from_sfen("4k4/4p4/9/9/9/9/9/9/4K4 b - 1")
        f_sente = {f for f in extract_features(sente_pawn) if f < INPUT_HALF}
        f_gote = {f - INPUT_HALF for f in extract_features(gote_pawn)
                  if f >= INPUT_HALF}
        self.assertEqual(f_sente, f_gote)


class TestNetwork(unittest.TestCase):
    """ネットワークの推論と学習の振る舞いのテスト。"""

    def test_zero_network_outputs_zero(self):
        # why: 重みが全て0なら出力も0という不変条件が、推論の配線ミス検出に効くため
        network = Network(seed=0)
        network.zero_()
        board = Board.from_sfen("4k4/9/9/9/9/9/9/9/4K4 b - 1")
        self.assertEqual(network.forward(extract_features(board)), 0.0)

    def test_training_learns_rook_advantage(self):
        # why: 学習で誤差が減らなければ、勾配計算のどこかが壊れているため
        up = Board.from_sfen("4k4/9/9/9/4R4/9/9/9/4K4 b - 1")
        down = Board.from_sfen("4k4/9/9/9/4r4/9/9/9/4K4 b - 1")
        samples = [
            (extract_features(up), 700.0),
            (extract_features(down), -700.0),
        ]
        network = Network(seed=3)
        first_loss = network.mean_loss(samples)
        for _ in range(300):
            network.train_epoch(samples, lr=1.0)
        last_loss = network.mean_loss(samples)
        self.assertLess(last_loss, first_loss * 0.2)
        self.assertGreater(
            network.forward(samples[0][0]), network.forward(samples[1][0])
        )

    def test_save_load_roundtrip(self):
        # why: 学習済みの重みを保存して読み戻したとき、評価が変わってはならないため
        network = Network(seed=5)
        board = Board.from_sfen("4k4/9/9/9/4R4/9/9/9/4K4 b - 1")
        features = extract_features(board)
        before = network.forward(features)
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "weights.json")
            network.save(path)
            loaded = Network.load(path)
        self.assertAlmostEqual(before, loaded.forward(features), places=5)


if __name__ == "__main__":
    unittest.main()
