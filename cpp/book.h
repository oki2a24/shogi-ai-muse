// 序盤の定跡データ（C++版）。Python版 book.py と同じ手順を収録する。
#pragma once

#include <string>

#include "board.h"

namespace shogi {

// 局面が定跡にあれば次の一手（USI表記）を、なければ空文字列を返す。
std::string book_lookup(const Board& board);

}  // namespace shogi
