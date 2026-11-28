// 静的評価関数（C++版）。Python版 evaluate.py と同じ計算を行う。
// 評価値は先手視点で、歩を約100とする単位で返す。
#pragma once

#include "board.h"

namespace shogi {

// 駒種ごとの盤上の価値（Python版 PIECE_VALUES と同じ）。
constexpr int PIECE_VALUES[15] = {
    0, 100, 300, 320, 440, 490, 820, 880, 0,
    520, 520, 520, 520, 1050, 1150,
};

int evaluate(const Board& board);

}  // namespace shogi
