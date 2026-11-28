// board.h の実装。Python版 board.py と同じ意味論で実装する。
#include "board.h"

#include <cctype>
#include <sstream>

namespace shogi {
namespace {

// 駒種とSFEN文字の対応。
constexpr char PIECE_LETTER[15] = {
    '?', 'P', 'L', 'N', 'S', 'G', 'B', 'R', 'K', '?', '?', '?', '?', '?', '?',
};

int letter_to_piece(char ch) {
    switch (std::toupper(static_cast<unsigned char>(ch))) {
        case 'P': return PAWN;
        case 'L': return LANCE;
        case 'N': return KNIGHT;
        case 'S': return SILVER;
        case 'G': return GOLD;
        case 'B': return BISHOP;
        case 'R': return ROOK;
        case 'K': return KING;
        default: return EMPTY;
    }
}

// 成りと成り戻しの対応（該当しない駒種は 0）。
constexpr int PROMOTE_TO[15] = {
    0, PPAWN, PLANCE, PKNIGHT, PSILVER, 0, HORSE, DRAGON, 0,
    0, 0, 0, 0, 0, 0,
};
constexpr int DEMOTE_TO[15] = {
    0, 0, 0, 0, 0, 0, 0, 0, 0,
    PAWN, LANCE, KNIGHT, SILVER, BISHOP, ROOK,
};

bool is_promotable(int piece_type) {
    return piece_type == PAWN || piece_type == LANCE || piece_type == KNIGHT
        || piece_type == SILVER || piece_type == BISHOP || piece_type == ROOK;
}

// 先手から見た1マスの移動量。後手は dy の符号を反転して使う。
struct StepTable {
    int count;
    int dx[8];
    int dy[8];
};

StepTable step_table(int piece_type) {
    StepTable t{};
    auto set = [&t](std::initializer_list<std::pair<int, int>> dirs) {
        t.count = 0;
        for (auto d : dirs) {
            t.dx[t.count] = d.first;
            t.dy[t.count] = d.second;
            ++t.count;
        }
    };
    switch (piece_type) {
        case PAWN: set({{0, -1}}); break;
        case KNIGHT: set({{-1, -2}, {1, -2}}); break;
        case SILVER: set({{0, -1}, {-1, -1}, {1, -1}, {-1, 1}, {1, 1}}); break;
        case GOLD:
        case PPAWN: case PLANCE: case PKNIGHT: case PSILVER:
            set({{0, -1}, {-1, -1}, {1, -1}, {-1, 0}, {1, 0}, {0, 1}});
            break;
        case KING:
            set({{-1, -1}, {0, -1}, {1, -1}, {-1, 0},
                 {1, 0}, {-1, 1}, {0, 1}, {1, 1}});
            break;
        case HORSE: set({{0, -1}, {0, 1}, {-1, 0}, {1, 0}}); break;
        case DRAGON: set({{-1, -1}, {1, -1}, {-1, 1}, {1, 1}}); break;
        default: t.count = 0; break;
    }
    return t;
}

StepTable slide_table(int piece_type) {
    StepTable t{};
    auto set = [&t](std::initializer_list<std::pair<int, int>> dirs) {
        t.count = 0;
        for (auto d : dirs) {
            t.dx[t.count] = d.first;
            t.dy[t.count] = d.second;
            ++t.count;
        }
    };
    switch (piece_type) {
        case LANCE: set({{0, -1}}); break;
        case BISHOP: case HORSE:
            set({{-1, -1}, {1, -1}, {-1, 1}, {1, 1}});
            break;
        case ROOK: case DRAGON:
            set({{0, -1}, {0, 1}, {-1, 0}, {1, 0}});
            break;
        default: t.count = 0; break;
    }
    return t;
}

// Zobristハッシュ用の乱数表。固定種の splitmix64 で生成する。
uint64_t splitmix64(uint64_t& state) {
    state += 0x9E3779B97F4A7C15ULL;
    uint64_t z = state;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
    return z ^ (z >> 31);
}

struct Zobrist {
    uint64_t piece[29][81];
    uint64_t hand[2][7][19];
    uint64_t side;
    Zobrist() {
        uint64_t state = 20261128ULL;
        for (auto& row : piece)
            for (auto& v : row) v = splitmix64(state);
        for (auto& by_color : hand)
            for (auto& by_type : by_color)
                for (auto& v : by_type) v = splitmix64(state);
        side = splitmix64(state);
    }
};

const Zobrist& zobrist() {
    static const Zobrist z;
    return z;
}

int color_index(int color) { return color == SENTE ? 0 : 1; }

bool is_last_rank(int color, int y) {
    return color == SENTE ? y == 0 : y == 8;
}

bool is_last_two_ranks(int color, int y) {
    return color == SENTE ? y <= 1 : y >= 7;
}

}  // namespace

std::string square_to_usi(int sq) {
    std::string s;
    s += static_cast<char>('0' + (9 - sq % 9));
    s += static_cast<char>('a' + sq / 9);
    return s;
}

std::string move_to_usi(int move) {
    std::string to = square_to_usi(move_to_sq(move));
    if (move_is_drop(move)) {
        return std::string(1, PIECE_LETTER[move_drop_type(move)]) + "*" + to;
    }
    std::string usi = square_to_usi(move_from_sq(move)) + to;
    if (move_is_promotion(move)) usi += "+";
    return usi;
}

// ----------------------------------------------------------------------
// SFEN
// ----------------------------------------------------------------------
Board Board::from_sfen(const std::string& sfen) {
    Board board;
    std::istringstream iss(sfen);
    std::string rows_part, turn_part, hand_part;
    int move_number = 1;
    iss >> rows_part >> turn_part >> hand_part >> move_number;
    board.move_number = move_number;
    int x = 0, y = 0;
    for (size_t i = 0; i < rows_part.size(); ++i) {
        char ch = rows_part[i];
        if (ch == '/') {
            ++y;
            x = 0;
            continue;
        }
        if (std::isdigit(static_cast<unsigned char>(ch))) {
            x += ch - '0';
            continue;
        }
        bool promoted = false;
        if (ch == '+') {
            promoted = true;
            ch = rows_part[++i];
        }
        int piece_type = letter_to_piece(ch);
        if (promoted) piece_type = PROMOTE_TO[piece_type];
        int color = std::isupper(static_cast<unsigned char>(ch)) ? SENTE : GOTE;
        board.squares[y * 9 + x] = color * piece_type;
        ++x;
    }
    board.turn = (turn_part == "w") ? GOTE : SENTE;
    if (!hand_part.empty() && hand_part != "-") {
        int count = 0;
        for (char ch : hand_part) {
            if (std::isdigit(static_cast<unsigned char>(ch))) {
                count = count * 10 + (ch - '0');
                continue;
            }
            int piece_type = letter_to_piece(ch);
            int color = std::isupper(static_cast<unsigned char>(ch))
                            ? SENTE : GOTE;
            board.hands[color_index(color)][HAND_INDEX[piece_type]] =
                count > 0 ? count : 1;
            count = 0;
        }
    }
    board.hash = board.compute_hash();
    board.history = {board.hash};
    return board;
}

std::string Board::to_sfen() const {
    std::string out;
    for (int y = 0; y < 9; ++y) {
        if (y) out += "/";
        int empty = 0;
        for (int x = 0; x < 9; ++x) {
            int piece = squares[y * 9 + x];
            if (piece == EMPTY) {
                ++empty;
                continue;
            }
            if (empty) {
                out += static_cast<char>('0' + empty);
                empty = 0;
            }
            int piece_type = piece > 0 ? piece : -piece;
            std::string letter;
            if (DEMOTE_TO[piece_type] != 0) {
                letter = "+" + std::string(
                    1, PIECE_LETTER[DEMOTE_TO[piece_type]]);
            } else {
                letter = std::string(1, PIECE_LETTER[piece_type]);
            }
            if (piece < 0) {
                for (auto& c : letter)
                    c = static_cast<char>(
                        std::tolower(static_cast<unsigned char>(c)));
            }
            out += letter;
        }
        if (empty) out += static_cast<char>('0' + empty);
    }
    out += (turn == SENTE) ? " b " : " w ";
    std::string hand_text;
    for (int color : {SENTE, GOTE}) {
        for (int i = 0; i < 7; ++i) {
            int n = hands[color_index(color)][i];
            if (n) {
                char letter = PIECE_LETTER[HAND_TYPES[i]];
                if (color == GOTE)
                    letter = static_cast<char>(
                        std::tolower(static_cast<unsigned char>(letter)));
                if (n > 1) hand_text += std::to_string(n);
                hand_text += letter;
            }
        }
    }
    out += hand_text.empty() ? "-" : hand_text;
    out += " " + std::to_string(move_number);
    return out;
}

uint64_t Board::compute_hash() const {
    const Zobrist& z = zobrist();
    uint64_t h = 0;
    for (int sq = 0; sq < 81; ++sq) {
        int piece = squares[sq];
        if (piece != EMPTY) h ^= z.piece[piece + 14][sq];
    }
    for (int color : {SENTE, GOTE}) {
        int ci = color_index(color);
        for (int i = 0; i < 7; ++i)
            h ^= z.hand[ci][i][hands[ci][i]];
    }
    if (turn == GOTE) h ^= z.side;
    return h;
}

// ----------------------------------------------------------------------
// 王手判定
// ----------------------------------------------------------------------
int Board::king_square(int color) const {
    int target = color * KING;
    for (int sq = 0; sq < 81; ++sq)
        if (squares[sq] == target) return sq;
    return -1;
}

bool Board::in_check(int color) const {
    return is_attacked(king_square(color), -color);
}

bool Board::is_attacked(int sq, int by) const {
    const int x = sq % 9, y = sq / 9;
    const int fwd = -by;
    const int pawn = by * PAWN, knight = by * KNIGHT, silver = by * SILVER;
    const int king = by * KING, dragon = by * DRAGON, horse = by * HORSE;
    const int lance = by * LANCE;

    int ny = y - fwd;
    if (0 <= ny && ny < 9 && squares[ny * 9 + x] == pawn) return true;
    ny = y - 2 * fwd;
    if (0 <= ny && ny < 9) {
        int row = ny * 9;
        if (x > 0 && squares[row + x - 1] == knight) return true;
        if (x < 8 && squares[row + x + 1] == knight) return true;
    }
    const int sdx[5] = {0, -1, 1, -1, 1};
    const int sdy[5] = {-fwd, -fwd, -fwd, fwd, fwd};
    for (int i = 0; i < 5; ++i) {
        int nx = x + sdx[i], yy = y + sdy[i];
        if (0 <= nx && nx < 9 && 0 <= yy && yy < 9
                && squares[yy * 9 + nx] == silver)
            return true;
    }
    const int gdx[6] = {0, -1, 1, -1, 1, 0};
    const int gdy[6] = {-fwd, -fwd, -fwd, 0, 0, fwd};
    for (int i = 0; i < 6; ++i) {
        int nx = x + gdx[i], yy = y + gdy[i];
        if (0 <= nx && nx < 9 && 0 <= yy && yy < 9) {
            int piece = squares[yy * 9 + nx];
            int t = piece > 0 ? piece : -piece;
            if (piece != EMPTY && (piece > 0) == (by > 0)
                    && (t == GOLD || t == PPAWN || t == PLANCE
                        || t == PKNIGHT || t == PSILVER)
                    && piece == by * t)
                return true;
        }
    }
    for (int dx = -1; dx <= 1; ++dx) {
        for (int dy = -1; dy <= 1; ++dy) {
            if (dx == 0 && dy == 0) continue;
            int nx = x + dx, yy = y + dy;
            if (0 <= nx && nx < 9 && 0 <= yy && yy < 9
                    && squares[yy * 9 + nx] == king)
                return true;
        }
    }
    const int diag[4][2] = {{-1, -1}, {1, -1}, {-1, 1}, {1, 1}};
    for (auto& d : diag) {
        int nx = x + d[0], yy = y + d[1];
        if (0 <= nx && nx < 9 && 0 <= yy && yy < 9
                && squares[yy * 9 + nx] == dragon)
            return true;
        while (0 <= nx && nx < 9 && 0 <= yy && yy < 9) {
            int piece = squares[yy * 9 + nx];
            if (piece != EMPTY) {
                if (piece == by * BISHOP || piece == by * HORSE) return true;
                break;
            }
            nx += d[0];
            yy += d[1];
        }
    }
    const int ortho[4][2] = {{0, -1}, {0, 1}, {-1, 0}, {1, 0}};
    for (auto& d : ortho) {
        int nx = x + d[0], yy = y + d[1];
        if (0 <= nx && nx < 9 && 0 <= yy && yy < 9
                && squares[yy * 9 + nx] == horse)
            return true;
        while (0 <= nx && nx < 9 && 0 <= yy && yy < 9) {
            int piece = squares[yy * 9 + nx];
            if (piece != EMPTY) {
                if (piece == by * ROOK || piece == by * DRAGON) return true;
                break;
            }
            nx += d[0];
            yy += d[1];
        }
    }
    ny = y - fwd;
    while (0 <= ny && ny < 9) {
        int piece = squares[ny * 9 + x];
        if (piece != EMPTY) {
            if (piece == lance) return true;
            break;
        }
        ny -= fwd;
    }
    return false;
}

// ----------------------------------------------------------------------
// 手生成
// ----------------------------------------------------------------------
void Board::append_board_move(std::vector<int>& moves, int color, int frm,
                              int to, int piece_type) const {
    int target = squares[to];
    if (target != EMPTY && (target > 0) == (color > 0)) return;
    if (is_promotable(piece_type)) {
        bool in_zone;
        bool forced;
        int to_y = to / 9;
        if (color > 0) {
            in_zone = frm < 27 || to < 27;
            forced = ((piece_type == PAWN || piece_type == LANCE) && to_y == 0)
                || (piece_type == KNIGHT && to_y <= 1);
        } else {
            in_zone = frm >= 54 || to >= 54;
            forced = ((piece_type == PAWN || piece_type == LANCE) && to_y == 8)
                || (piece_type == KNIGHT && to_y >= 7);
        }
        if (in_zone) {
            if (forced) {
                moves.push_back(pack_move(frm, to, true));
            } else {
                moves.push_back(pack_move(frm, to, false));
                moves.push_back(pack_move(frm, to, true));
            }
            return;
        }
    }
    moves.push_back(pack_move(frm, to, false));
}

bool Board::file_has_unpromoted_pawn(int color, int x) const {
    for (int y = 0; y < 9; ++y)
        if (squares[y * 9 + x] == color * PAWN) return true;
    return false;
}

void Board::pseudo_legal_moves(int color, std::vector<int>& moves) const {
    moves.clear();
    for (int sq = 0; sq < 81; ++sq) {
        int piece = squares[sq];
        if (piece == EMPTY || (piece > 0) != (color > 0)) continue;
        int piece_type = piece > 0 ? piece : -piece;
        int x = sq % 9, y = sq / 9;
        StepTable steps = step_table(piece_type);
        for (int i = 0; i < steps.count; ++i) {
            int nx = x + steps.dx[i], ny = y + steps.dy[i] * color;
            if (0 <= nx && nx < 9 && 0 <= ny && ny < 9)
                append_board_move(moves, color, sq, ny * 9 + nx, piece_type);
        }
        StepTable slides = slide_table(piece_type);
        for (int i = 0; i < slides.count; ++i) {
            int nx = x + slides.dx[i], ny = y + slides.dy[i] * color;
            while (0 <= nx && nx < 9 && 0 <= ny && ny < 9) {
                int to = ny * 9 + nx;
                int target = squares[to];
                if (target != EMPTY && (target > 0) == (color > 0)) break;
                append_board_move(moves, color, sq, to, piece_type);
                if (target != EMPTY) break;
                nx += slides.dx[i];
                ny += slides.dy[i] * color;
            }
        }
    }
    const auto& hand = hands[color_index(color)];
    for (int i = 0; i < 7; ++i) {
        if (hand[i] == 0) continue;
        int piece_type = HAND_TYPES[i];
        for (int sq = 0; sq < 81; ++sq) {
            if (squares[sq] != EMPTY) continue;
            int y = sq / 9;
            if ((piece_type == PAWN || piece_type == LANCE)
                    && is_last_rank(color, y))
                continue;
            if (piece_type == KNIGHT && is_last_two_ranks(color, y)) continue;
            if (piece_type == PAWN
                    && file_has_unpromoted_pawn(color, sq % 9))
                continue;
            moves.push_back(pack_move(DROP_BASE + i, sq, false));
        }
    }
}

bool Board::has_any_legal_move() {
    int color = turn;
    std::vector<int> moves;
    pseudo_legal_moves(color, moves);
    for (int move : moves) {
        make_move(move);
        bool ok = !is_attacked(king_square(color), -color);
        unmake_move();
        if (ok) return true;
    }
    return false;
}

std::vector<int> Board::legal_moves() {
    int color = turn;
    std::vector<int> pseudo;
    pseudo_legal_moves(color, pseudo);
    std::vector<int> result;
    for (int move : pseudo) {
        make_move(move);
        if (is_attacked(king_square(color), -color)) {
            unmake_move();
            continue;
        }
        if (move_is_drop(move) && move_drop_type(move) == PAWN
                && in_check(-color) && !has_any_legal_move()) {
            unmake_move();
            continue;
        }
        result.push_back(move);
        unmake_move();
    }
    return result;
}

// ----------------------------------------------------------------------
// 手の実行と取り消し
// ----------------------------------------------------------------------
void Board::make_move(int move) {
    const Zobrist& z = zobrist();
    int color = turn;
    int to = move_to_sq(move);
    int frm = move_from_sq(move);
    int captured = EMPTY;
    int ci = color_index(color);
    if (move_is_drop(move)) {
        int piece_type = move_drop_type(move);
        int idx = HAND_INDEX[piece_type];
        int old = hands[ci][idx];
        hash ^= z.hand[ci][idx][old] ^ z.hand[ci][idx][old - 1];
        hands[ci][idx] = old - 1;
        squares[to] = color * piece_type;
        hash ^= z.piece[color * piece_type + 14][to];
    } else {
        int piece = squares[frm];
        captured = squares[to];
        if (captured != EMPTY) {
            int cap_type = captured > 0 ? captured : -captured;
            int base_type = DEMOTE_TO[cap_type] != 0
                                ? DEMOTE_TO[cap_type] : cap_type;
            int idx = HAND_INDEX[base_type];
            int old = hands[ci][idx];
            hash ^= z.hand[ci][idx][old] ^ z.hand[ci][idx][old + 1];
            hands[ci][idx] = old + 1;
            hash ^= z.piece[captured + 14][to];
        }
        squares[frm] = EMPTY;
        hash ^= z.piece[piece + 14][frm];
        int piece_type = piece > 0 ? piece : -piece;
        int new_piece = move_is_promotion(move)
                            ? color * PROMOTE_TO[piece_type] : piece;
        squares[to] = new_piece;
        hash ^= z.piece[new_piece + 14][to];
    }
    hash ^= z.side;
    turn = -color;
    if (color == GOTE) ++move_number;
    undo_stack_.push_back({move, captured});
    history.push_back(hash);
}

void Board::unmake_move() {
    const Zobrist& z = zobrist();
    Undo undo = undo_stack_.back();
    undo_stack_.pop_back();
    history.pop_back();
    int move = undo.move;
    int captured = undo.captured;
    int color = -turn;
    if (color == GOTE) --move_number;
    turn = color;
    hash ^= z.side;
    int to = move_to_sq(move);
    int frm = move_from_sq(move);
    int ci = color_index(color);
    if (move_is_drop(move)) {
        int piece_type = move_drop_type(move);
        int idx = HAND_INDEX[piece_type];
        hash ^= z.piece[color * piece_type + 14][to];
        squares[to] = EMPTY;
        int old = hands[ci][idx];
        hash ^= z.hand[ci][idx][old] ^ z.hand[ci][idx][old + 1];
        hands[ci][idx] = old + 1;
    } else {
        int new_piece = squares[to];
        int new_type = new_piece > 0 ? new_piece : -new_piece;
        int piece = move_is_promotion(move)
                        ? color * DEMOTE_TO[new_type] : new_piece;
        hash ^= z.piece[new_piece + 14][to];
        squares[to] = EMPTY;
        squares[frm] = piece;
        hash ^= z.piece[piece + 14][frm];
        if (captured != EMPTY) {
            int cap_type = captured > 0 ? captured : -captured;
            int base_type = DEMOTE_TO[cap_type] != 0
                                ? DEMOTE_TO[cap_type] : cap_type;
            int idx = HAND_INDEX[base_type];
            int old = hands[ci][idx];
            hash ^= z.hand[ci][idx][old] ^ z.hand[ci][idx][old - 1];
            hands[ci][idx] = old - 1;
            squares[to] = captured;
            hash ^= z.piece[captured + 14][to];
        }
    }
}

int Board::parse_usi_move(const std::string& usi) const {
    if (usi.size() >= 2 && usi[1] == '*') {
        int piece_type = letter_to_piece(usi[0]);
        int to = (usi[3] - 'a') * 9 + (9 - (usi[2] - '0'));
        return pack_move(DROP_BASE + HAND_INDEX[piece_type], to, false);
    }
    int frm = (usi[1] - 'a') * 9 + (9 - (usi[0] - '0'));
    int to = (usi[3] - 'a') * 9 + (9 - (usi[2] - '0'));
    return pack_move(frm, to, usi.size() > 4 && usi[4] == '+');
}

uint64_t perft(Board& board, int depth) {
    if (depth == 0) return 1;
    uint64_t total = 0;
    for (int move : board.legal_moves()) {
        board.make_move(move);
        total += perft(board, depth - 1);
        board.unmake_move();
    }
    return total;
}

}  // namespace shogi
