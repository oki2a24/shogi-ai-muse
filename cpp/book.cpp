// book.h の実装。手順を初期局面から再生し、局面ハッシュから
// 次の一手への対応表を作る（Python版 book.py と同じ）。
#include "book.h"

#include <unordered_map>
#include <vector>

namespace shogi {
namespace {

const std::vector<std::vector<std::string>>& lines() {
    static const std::vector<std::vector<std::string>> kLines = {
        // 矢倉の基本手順。
        {"7g7f", "3c3d", "6g6f", "4c4d", "7i6h", "3a3b", "6i7h"},
        // 横歩取りの出だし。
        {"7g7f", "8c8d", "2g2f", "8d8e", "2f2e"},
    };
    return kLines;
}

const std::unordered_map<uint64_t, std::string>& table() {
    static const auto kTable = [] {
        std::unordered_map<uint64_t, std::string> t;
        for (const auto& line : lines()) {
            Board board = Board::from_sfen(STARTPOS_SFEN);
            for (const auto& usi_move : line) {
                if (t.find(board.hash) == t.end()) t[board.hash] = usi_move;
                board.make_move(board.parse_usi_move(usi_move));
            }
        }
        return t;
    }();
    return kTable;
}

}  // namespace

std::string book_lookup(const Board& board) {
    auto it = table().find(board.hash);
    return it == table().end() ? std::string() : it->second;
}

}  // namespace shogi
