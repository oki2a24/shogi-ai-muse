"""tools/match_sprt.py のユニットテスト（純粋な関数だけを対象にする）。

実行: python3 -m unittest discover -s tools -p 'test_*.py'
"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))

import match_sprt


class TestAssignment(unittest.TestCase):
    def test_pairs_share_opening_and_swap_colors(self):
        # why: ペア化の核は「同じ局面を A 先手・A 後手で2局指す」
        # こと。割当てがこの順序を守らなければ分散削減にならない
        got = [match_sprt.game_assignment(g, 3) for g in range(7)]
        self.assertEqual(got, [(0, True), (0, False),
                               (1, True), (1, False),
                               (2, True), (2, False),
                               (0, True)])

    def test_result_mapping_from_winner(self):
        # why: play_game の勝者表記（A/B/draw）を A 視点の
        # W/L/D へ正しく写すことが SPRT 投入の契約
        self.assertEqual(match_sprt.result_from_winner("A"), "W")
        self.assertEqual(match_sprt.result_from_winner("B"), "L")
        self.assertEqual(match_sprt.result_from_winner("draw"), "D")


class TestOpeningsAndState(unittest.TestCase):
    def test_load_openings_skips_comments_and_blanks(self):
        # why: 局面集ファイルのコメント行・空行を局面と誤読しないこと
        with tempfile.NamedTemporaryFile(
                "w", suffix=".txt", delete=False) as f:
            f.write("# コメント\n\nsfen1 b - 1\n# 途中\nsfen2 w - 2\n")
            path = f.name
        try:
            self.assertEqual(match_sprt.load_openings(path),
                             ["sfen1 b - 1", "sfen2 w - 2"])
        finally:
            os.unlink(path)

    def test_restore_rebuilds_counts_and_next_index(self):
        # why: 再起動後の再開では、記録済み結果から SPRT の数と
        # 次の局番号が正確に戻らなければならない
        lines = [
            {"game": 1, "opening": 0, "a_sente": True, "result": "W"},
            {"game": 2, "opening": 0, "a_sente": False, "result": "D"},
            {"game": 3, "opening": 1, "a_sente": True, "result": "L"},
        ]
        s, next_index = match_sprt.restore(lines, 0, 35, 0.05, 0.05)
        self.assertEqual((s.wins, s.draws, s.losses), (1, 1, 1))
        self.assertEqual(next_index, 3)


class TestResolveParams(unittest.TestCase):
    """判定パラメータの解決（ADR-0017 の3段判定プリセット）。"""

    def test_no_preset_keeps_legacy_defaults(self):
        # why: プリセット未指定時は従来の既定値（大きい試みの
        # 本判定条件）と一致し、既存の運用が変わらないこと
        got = match_sprt.resolve_params(
            preset=None, movetime=None, elo0=None, elo1=None,
            max_games=None)
        self.assertEqual(got, {"movetime": "300", "elo0": 0.0,
                               "elo1": 35.0, "max_games": 1000})

    def test_small_primary_preset(self):
        # why: 小さい改良の一次判定は固定60kノード・H1=+15・
        # 上限6,000局（ADR-0017再検討条件の発動で2026-12-18に
        # 3,000局から引き上げ）。手入力の取り違えを防ぐ
        got = match_sprt.resolve_params(
            preset="small-primary", movetime=None, elo0=None,
            elo1=None, max_games=None)
        self.assertEqual(got, {"movetime": "n60000", "elo0": 0.0,
                               "elo1": 15.0, "max_games": 6000})

    def test_small_secondary_preset(self):
        # why: 小さい改良の二次判定は300msの非劣性確認
        # （H0: -35 / H1: 0、上限600局。ADR-0017）
        got = match_sprt.resolve_params(
            preset="small-secondary", movetime=None, elo0=None,
            elo1=None, max_games=None)
        self.assertEqual(got, {"movetime": "300", "elo0": -35.0,
                               "elo1": 0.0, "max_games": 600})

    def test_explicit_flag_overrides_preset(self):
        # why: 実験記録に明記したうえでのパラメータ変更
        # （adoption-procedure.md の規則）を可能に保つため、
        # 明示指定はプリセットより優先される
        got = match_sprt.resolve_params(
            preset="small-primary", movetime=None, elo0=None,
            elo1=20.0, max_games=None)
        self.assertEqual(got["elo1"], 20.0)
        self.assertEqual(got["movetime"], "n60000")

    def test_unknown_preset_is_rejected(self):
        # why: 未知のプリセット名を黙って既定値に倒すと、
        # 意図しない条件で判定が走るため、明示的に失敗させる
        with self.assertRaises(ValueError):
            match_sprt.resolve_params(
                preset="unknown", movetime=None, elo0=None,
                elo1=None, max_games=None)


if __name__ == "__main__":
    unittest.main()
