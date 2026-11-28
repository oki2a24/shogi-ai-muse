// 探索（C++版）。Python版 search.py と同じアルゴリズム・同じ定数で
// 実装する: ネガマックス+αβ、PVS、静止探索、置換表、反復深化、
// キラー手・履歴による手の並び替え、静止探索のデルタプルーニング、
// 王手局面での探索延長、千日手は2回目の出現を引き分けとして扱う。
#pragma once

#include <array>
#include <chrono>
#include <cstdint>
#include <unordered_map>
#include <vector>

#include "board.h"

namespace shogi {

constexpr int MATE_SCORE = 1000000;
constexpr int INF_SCORE = 10000000;

class Searcher {
public:
    Searcher() { history_.fill(0); }

    // 反復深化で最善手を探し、(手, 手番視点の評価値) を返す。
    // 合法手がない場合は (-1, -MATE_SCORE) を返す。
    std::pair<int, int> search_bestmove(Board& board, int max_depth,
                                        double time_limit_sec = -1,
                                        long node_limit = -1);

    long nodes = 0;

private:
    struct Timeout {};
    struct TTEntry {
        int depth;
        int flag;  // 0=exact, 1=lower, 2=upper
        int value;
        int move;
    };
    // 手を実行し、スコープを抜けるとき（例外時も）取り消すガード。
    struct MoveGuard {
        Board& board;
        explicit MoveGuard(Board& b, int move) : board(b) {
            board.make_move(move);
        }
        ~MoveGuard() { board.unmake_move(); }
        MoveGuard(const MoveGuard&) = delete;
        MoveGuard& operator=(const MoveGuard&) = delete;
    };

    std::unordered_map<uint64_t, TTEntry> tt_;
    std::vector<std::array<int, 2>> killers_;
    std::array<int, 32768> history_;
    std::chrono::time_point<std::chrono::steady_clock,
                            std::chrono::duration<double>> deadline_;
    bool has_deadline_ = false;
    long node_limit_ = -1;

    void check_limit();
    std::pair<int, int> search_root(Board& board, int depth);
    int negamax(Board& board, int depth, int alpha, int beta, int ply);
    int quiescence(Board& board, int alpha, int beta, int ply);
    bool is_capture(const Board& board, int move) const;
    void record_killer(int ply, int move);
    std::vector<int> ordered_moves(const Board& board,
                                   const std::vector<int>& moves,
                                   int tt_move, int ply);
};

}  // namespace shogi
