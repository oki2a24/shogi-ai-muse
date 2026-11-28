// 盤面表現、SFENの読み書き、合法手生成を担当するモジュール（C++版）。
//
// Python版（shogi_ai/board.py）と同じ意味論で実装する。
// 座標系は sq = y * 9 + x。x は 0 が 9筋、8 が 1筋、
// y は 0 が一段目、8 が九段目であり、SFENの記述順と一致する。
// 駒は符号付き整数で表し、正が先手、負が後手、絶対値が駒種を表す。
#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <vector>

namespace shogi {

constexpr int SENTE = 1;
constexpr int GOTE = -1;
constexpr int EMPTY = 0;

enum PieceType {
    PAWN = 1, LANCE, KNIGHT, SILVER, GOLD, BISHOP, ROOK, KING,
    PPAWN, PLANCE, PKNIGHT, PSILVER, HORSE, DRAGON,
};

// 持ち駒の並び順（飛・角・金・銀・桂・香・歩）。
constexpr int HAND_TYPES[7] = {ROOK, BISHOP, GOLD, SILVER, KNIGHT, LANCE, PAWN};
// 駒種から持ち駒配列の位置への対応（該当しない駒種は -1）。
constexpr int HAND_INDEX[15] = {
    -1, 6, 5, 4, 3, 2, 1, 0, -1, -1, -1, -1, -1, -1, -1,
};

constexpr const char* STARTPOS_SFEN =
    "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1";

constexpr int DROP_BASE = 81;

// 手の詰め込み: to | from<<7 | 成り<<14。打ち手は from = DROP_BASE + 持ち駒位置。
inline int move_to_sq(int move) { return move & 0x7F; }
inline int move_from_sq(int move) { return (move >> 7) & 0x7F; }
inline bool move_is_promotion(int move) { return (move & (1 << 14)) != 0; }
inline bool move_is_drop(int move) { return move_from_sq(move) >= DROP_BASE; }
inline int move_drop_type(int move) {
    return HAND_TYPES[move_from_sq(move) - DROP_BASE];
}
inline int pack_move(int frm, int to, bool promote = false) {
    return to | (frm << 7) | (promote ? (1 << 14) : 0);
}

std::string square_to_usi(int sq);
std::string move_to_usi(int move);

// 局面クラス。公開APIは SFEN の読み書き、合法手生成、手の実行と
// 取り消し、王手判定を中心とする。
class Board {
public:
    std::array<int, 81> squares{};
    // 持ち駒。[手番の添字][持ち駒位置]。手番の添字は先手0・後手1。
    std::array<std::array<int, 7>, 2> hands{};
    int turn = SENTE;
    int move_number = 1;
    uint64_t hash = 0;
    std::vector<uint64_t> history;

    Board() { squares.fill(EMPTY); hands[0].fill(0); hands[1].fill(0); }

    static Board from_sfen(const std::string& sfen);
    std::string to_sfen() const;

    int king_square(int color) const;
    bool in_check(int color) const;
    bool is_attacked(int sq, int by) const;

    void pseudo_legal_moves(int color, std::vector<int>& out) const;
    std::vector<int> legal_moves();
    void make_move(int move);
    void unmake_move();
    int parse_usi_move(const std::string& usi) const;

private:
    struct Undo {
        int move;
        int captured;
    };
    std::vector<Undo> undo_stack_;

    uint64_t compute_hash() const;
    bool has_any_legal_move();
    bool file_has_unpromoted_pawn(int color, int x) const;
    void append_board_move(std::vector<int>& moves, int color, int frm,
                           int to, int piece_type) const;
};

uint64_t perft(Board& board, int depth);

}  // namespace shogi
