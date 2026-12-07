"""tools/sprt.py のユニットテスト。

実行: python3 -m unittest discover -s tools -p 'test_*.py'
     （または tools/ で python3 -m unittest test_sprt）
"""

import math
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))

import sprt


def feed(s, results):
    """結果系列をまとめて投入する。"""
    for r in results:
        s.add_result(r)
    return s


class TestExpectedScore(unittest.TestCase):
    def test_zero_is_half(self):
        # why: Elo モデルの基準点（差ゼロなら期待勝率は 0.5）
        self.assertEqual(sprt.expected_score(0), 0.5)

    def test_400_is_ten_to_one(self):
        # why: +400 Elo は 10:1 のオッズ、つまり勝率 10/11 が定義
        self.assertAlmostEqual(sprt.expected_score(400), 10 / 11, places=12)


class TestBounds(unittest.TestCase):
    def test_bounds_for_alpha_beta_005(self):
        # why: α=β=0.05 の境界は ±ln(19) になることが SPRT の仕様
        s = sprt.Sprt(elo0=0, elo1=35, alpha=0.05, beta=0.05)
        self.assertAlmostEqual(s.upper, math.log(19), places=12)
        self.assertAlmostEqual(s.lower, -math.log(19), places=12)

    def test_no_games_is_undecided(self):
        # why: 対局前は LLR 0 で未決でなければならない
        s = sprt.Sprt(elo0=0, elo1=35, alpha=0.05, beta=0.05)
        self.assertEqual(s.llr(), 0.0)
        self.assertIsNone(s.status())


class TestStopping(unittest.TestCase):
    def make(self):
        return sprt.Sprt(elo0=0, elo1=35, alpha=0.05, beta=0.05)

    def test_all_wins_accepts_h1_at_handcomputed_count(self):
        # why: 引き分けなしの全勝では1局の LLR 増分が
        # ln(μ1/μ0)（μ は Elo 期待勝率）と手計算でき、境界を
        # 越える局数を仕様として固定できる
        mu1 = 1.0 / (1.0 + 10.0 ** (-35 / 400.0))
        inc = math.log(mu1 / 0.5)
        k = math.ceil(math.log(19) / inc)
        s = feed(self.make(), "W" * (k - 1))
        self.assertIsNone(s.status())
        s.add_result("W")
        self.assertEqual(s.status(), "H1")
        self.assertEqual(s.games, k)

    def test_all_losses_accepts_h0_at_handcomputed_count(self):
        # why: 全敗では増分が ln((1-μ1)/(1-μ0)) と手計算でき、
        # 下側境界を越える局数を仕様として固定できる
        mu1 = 1.0 / (1.0 + 10.0 ** (-35 / 400.0))
        inc = -math.log((1.0 - mu1) / 0.5)
        k = math.ceil(math.log(19) / inc)
        s = feed(self.make(), "L" * (k - 1))
        self.assertIsNone(s.status())
        s.add_result("L")
        self.assertEqual(s.status(), "H0")

    def test_even_results_never_accept_h1(self):
        # why: 勝率50%（互角）の系列で H1（+35 Elo）を誤採択
        # しないこと。LLR は負に沈み、200局でも未決のはず
        s = feed(self.make(), "WL" * 100)
        self.assertIsNone(s.status())
        self.assertLess(s.llr(), 0.0)

    def test_all_draws_llr_stays_zero(self):
        # why: このモデルでは引き分け率は両仮説で共通の母数なので、
        # 引き分けだけでは LLR は動かず止まらない（仕様の明示）
        s = feed(self.make(), "D" * 500)
        self.assertEqual(s.llr(), 0.0)
        self.assertIsNone(s.status())

    def test_wins_with_draws_still_accept_h1(self):
        # why: 実対局に近い引き分け混じりの系列でも、十分な
        # 勝ち越しがあれば H1 に到達すること
        s = feed(self.make(), "WWD" * 20)
        self.assertEqual(s.status(), "H1")


class TestContract(unittest.TestCase):
    def test_counts_and_games(self):
        # why: ドライバは A 視点の勝敗を数えて局数を参照する契約
        s = feed(sprt.Sprt(0, 35, 0.05, 0.05), "WWDLW")
        self.assertEqual((s.wins, s.draws, s.losses), (3, 1, 1))
        self.assertEqual(s.games, 5)

    def test_unknown_result_rejected(self):
        # why: 想定外の結果文字列を黙って数えないこと
        s = sprt.Sprt(0, 35, 0.05, 0.05)
        with self.assertRaises(ValueError):
            s.add_result("X")

    def test_invalid_parameters_rejected(self):
        # why: elo1 <= elo0 や範囲外の α/β は誤設定として早期に落とす
        with self.assertRaises(ValueError):
            sprt.Sprt(elo0=35, elo1=35, alpha=0.05, beta=0.05)
        with self.assertRaises(ValueError):
            sprt.Sprt(elo0=0, elo1=35, alpha=0.5, beta=0.05)
        with self.assertRaises(ValueError):
            sprt.Sprt(elo0=0, elo1=35, alpha=0.05, beta=0.0)


if __name__ == "__main__":
    unittest.main()
