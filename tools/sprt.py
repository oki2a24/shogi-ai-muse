"""SPRT（逐次確率比検定）の統計計算。

採用判定の本判定で、固定局数ではなく証拠が十分に溜まった時点で
対局を打ち切るために使う。仮説は Elo 差に対する2つで、
H0: elo0（差なし等）／H1: elo1（採用に値する差）。

各局の結果は A 視点の勝ち・引き分け・負けの三項で数える。
勝敗の確率は Elo ロジスティックモデルから決め、引き分け率は
観測された割合を両仮説で共通の母数として使う（cutechess の
SPRT と同じ方式）。このため引き分けそのものは LLR に寄与せず、
勝敗の偏りだけが証拠になる。
"""

import math


def expected_score(elo):
    """Elo 差 elo のときの期待勝率（引き分けを 0.5 と数える）。"""
    return 1.0 / (1.0 + 10.0 ** (-elo / 400.0))


class Sprt:
    """A 視点の勝敗系列に対する SPRT の状態と判定。"""

    def __init__(self, elo0, elo1, alpha, beta):
        """仮説の Elo と誤り率（α=第1種、β=第2種）で初期化する。

        elo1 > elo0、α・β は (0, 0.5) の範囲でなければならない。
        """
        if not elo1 > elo0:
            raise ValueError("elo1 は elo0 より大きくなければならない")
        if not (0.0 < alpha < 0.5 and 0.0 < beta < 0.5):
            raise ValueError("alpha・beta は (0, 0.5) の範囲でなければならない")
        self.elo0 = elo0
        self.elo1 = elo1
        self.alpha = alpha
        self.beta = beta
        self.lower = math.log(beta / (1.0 - alpha))
        self.upper = math.log((1.0 - beta) / alpha)
        self.wins = 0
        self.draws = 0
        self.losses = 0

    @property
    def games(self):
        """これまでに数えた局数。"""
        return self.wins + self.draws + self.losses

    def add_result(self, result):
        """A 視点の結果（"W" / "D" / "L"）を1局分追加する。"""
        if result == "W":
            self.wins += 1
        elif result == "D":
            self.draws += 1
        elif result == "L":
            self.losses += 1
        else:
            raise ValueError(f"未知の結果: {result!r}")

    def llr(self):
        """現在までの対数尤度比（H1 側が正）。

        引き分け率は観測割合を使うが、勝敗の確率が正になるよう
        両仮説の期待勝率から決まる上限でクランプする。
        """
        n = self.games
        if n == 0:
            return 0.0
        mu0 = expected_score(self.elo0)
        mu1 = expected_score(self.elo1)
        draw_rate = self.draws / n
        cap = 2.0 * min(mu0, 1.0 - mu0, mu1, 1.0 - mu1) - 1e-9
        draw_rate = min(draw_rate, max(cap, 0.0))
        p_win0 = mu0 - draw_rate / 2.0
        p_win1 = mu1 - draw_rate / 2.0
        p_loss0 = (1.0 - mu0) - draw_rate / 2.0
        p_loss1 = (1.0 - mu1) - draw_rate / 2.0
        value = 0.0
        if self.wins:
            value += self.wins * math.log(p_win1 / p_win0)
        if self.losses:
            value += self.losses * math.log(p_loss1 / p_loss0)
        return value

    def status(self):
        """境界に達していれば "H1" / "H0"、継続なら None を返す。"""
        value = self.llr()
        if value >= self.upper:
            return "H1"
        if value <= self.lower:
            return "H0"
        return None
