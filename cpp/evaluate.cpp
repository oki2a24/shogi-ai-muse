// evaluate.h の実装。Python版 evaluate.py と同じ項・同じ定数で計算する。
#include "evaluate.h"

#include <cstdlib>

namespace shogi {
namespace {

// 持ち駒の価値（駒種順: 歩・香・桂・銀・金・角・飛ではなく HAND_TYPES 順）。
constexpr int HAND_VALUES[15] = {
    0, 110, 330, 350, 470, 520, 880, 950, 0, 0, 0, 0, 0, 0, 0,
};

constexpr int DEFENDER_BONUS = 22;
constexpr int ACTIVITY_PER_SQUARE = 4;
constexpr int PROXIMITY_PER_STEP = 3;
constexpr int BIG_PROXIMITY_PER_STEP = 2;

bool is_defender(int piece_type) {
    return piece_type == GOLD || piece_type == SILVER || piece_type == PPAWN
        || piece_type == PLANCE || piece_type == PKNIGHT
        || piece_type == PSILVER;
}

bool is_proximity_type(int piece_type) {
    return piece_type == GOLD || piece_type == SILVER || piece_type == PPAWN
        || piece_type == PLANCE || piece_type == PKNIGHT
        || piece_type == PSILVER;
}

int king_safety(const Board& board, int color) {
    int king_sq = board.king_square(color);
    int kx = king_sq % 9, ky = king_sq / 9;
    int count = 0;
    for (int dx = -1; dx <= 1; ++dx) {
        for (int dy = -1; dy <= 1; ++dy) {
            if (dx == 0 && dy == 0) continue;
            int nx = kx + dx, ny = ky + dy;
            if (0 <= nx && nx < 9 && 0 <= ny && ny < 9) {
                int piece = board.squares[ny * 9 + nx];
                if (piece != EMPTY && (piece > 0) == (color > 0)
                        && is_defender(piece > 0 ? piece : -piece))
                    ++count;
            }
        }
    }
    return count * DEFENDER_BONUS;
}

int slider_activity(const Board& board, int x, int y,
                    const int dirs[4][2]) {
    int count = 0;
    for (int i = 0; i < 4; ++i) {
        int nx = x + dirs[i][0], ny = y + dirs[i][1];
        while (0 <= nx && nx < 9 && 0 <= ny && ny < 9) {
            ++count;
            if (board.squares[ny * 9 + nx] != EMPTY) break;
            nx += dirs[i][0];
            ny += dirs[i][1];
        }
    }
    return count;
}

constexpr int BISHOP_DIRS[4][2] = {{1, 1}, {1, -1}, {-1, 1}, {-1, -1}};
constexpr int ROOK_DIRS[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};

}  // namespace

int evaluate(const Board& board) {
    int king_sq[2] = {board.king_square(SENTE), board.king_square(GOTE)};
    int king_x[2] = {king_sq[0] % 9, king_sq[1] % 9};
    int king_y[2] = {king_sq[0] / 9, king_sq[1] / 9};
    int total = 0;
    for (int sq = 0; sq < 81; ++sq) {
        int piece = board.squares[sq];
        if (piece == EMPTY) continue;
        int piece_type = piece > 0 ? piece : -piece;
        int color = piece > 0 ? SENTE : GOTE;
        int x = sq % 9, y = sq / 9;
        int xx = color == SENTE ? x : 8 - x;
        int yy = color == SENTE ? y : 8 - y;
        int value = PIECE_VALUES[piece_type];
        int center_file = 4 - std::abs(xx - 4);
        switch (piece_type) {
            case PAWN: value += std::max(0, 6 - yy) * 9; break;
            case LANCE: value += std::max(0, 6 - yy) * 3; break;
            case KNIGHT:
                value += center_file * 3 + std::max(0, 5 - yy) * 2;
                break;
            case SILVER:
                value += center_file * 4 + std::max(0, 5 - yy) * 2;
                break;
            case GOLD: case PPAWN: case PLANCE: case PKNIGHT: case PSILVER:
                value += center_file * 3;
                break;
            case BISHOP: case HORSE:
                value += center_file * 5 + (4 - std::abs(yy - 4)) * 2;
                break;
            case ROOK: value += center_file * 3; break;
            case DRAGON: value += center_file * 4; break;
            case KING:
                value += yy >= 4 ? (yy - 4) * 10 : (yy - 4) * 30;
                break;
            default: break;
        }
        int enemy = color == SENTE ? 1 : 0;
        int distance = std::abs(x - king_x[enemy]) + std::abs(y - king_y[enemy]);
        if (distance < 6) {
            if (is_proximity_type(piece_type))
                value += (6 - distance) * PROXIMITY_PER_STEP;
            else if (piece_type == HORSE || piece_type == DRAGON)
                value += (6 - distance) * BIG_PROXIMITY_PER_STEP;
        }
        if (piece_type == BISHOP || piece_type == HORSE)
            value += slider_activity(board, x, y, BISHOP_DIRS)
                     * ACTIVITY_PER_SQUARE;
        else if (piece_type == ROOK || piece_type == DRAGON)
            value += slider_activity(board, x, y, ROOK_DIRS)
                     * ACTIVITY_PER_SQUARE;
        total += color * value;
    }
    for (int color : {SENTE, GOTE}) {
        int ci = color == SENTE ? 0 : 1;
        for (int i = 0; i < 7; ++i)
            total += color * HAND_VALUES[HAND_TYPES[i]] * board.hands[ci][i];
        total += color * king_safety(board, color);
    }
    return total;
}

}  // namespace shogi
