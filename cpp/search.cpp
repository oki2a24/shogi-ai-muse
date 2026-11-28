// search.h の実装。Python版 search.py の処理順・条件をそのまま移す。
#include "search.h"

#include <algorithm>

#include "evaluate.h"

namespace shogi {

void Searcher::check_limit() {
    ++nodes;
    if (node_limit_ >= 0 && nodes >= node_limit_) throw Timeout{};
    if (has_deadline_ && nodes % 1024 == 0
            && std::chrono::steady_clock::now() >= deadline_)
        throw Timeout{};
}

std::pair<int, int> Searcher::search_bestmove(Board& board, int max_depth,
                                              double time_limit_sec,
                                              long node_limit) {
    nodes = 0;
    killers_.clear();
    has_deadline_ = time_limit_sec >= 0;
    if (has_deadline_)
        deadline_ = std::chrono::steady_clock::now()
            + std::chrono::duration<double>(time_limit_sec);
    node_limit_ = node_limit;
    std::vector<int> legal = board.legal_moves();
    if (legal.empty()) return {-1, -MATE_SCORE};
    int best_move = legal[0];
    int best_score = -INF_SCORE;
    for (int depth = 1; depth <= max_depth; ++depth) {
        std::pair<int, int> result;
        try {
            result = search_root(board, depth);
        } catch (const Timeout&) {
            break;
        }
        if (result.first >= 0) {
            best_move = result.first;
            best_score = result.second;
        }
        if (best_score > MATE_SCORE - 1000 || best_score < -MATE_SCORE + 1000)
            break;
    }
    return {best_move, best_score};
}

std::pair<int, int> Searcher::search_root(Board& board, int depth) {
    int alpha = -INF_SCORE;
    int best_move = -1;
    int best_score = -INF_SCORE;
    bool first = true;
    for (int move : ordered_moves(board, board.legal_moves(), -1, 0)) {
        int score;
        {
            MoveGuard guard(board, move);
            if (first) {
                score = -negamax(board, depth - 1, -INF_SCORE, -alpha, 1);
                first = false;
            } else {
                score = -negamax(board, depth - 1, -alpha - 1, -alpha, 1);
                if (score > alpha)
                    score = -negamax(board, depth - 1, -INF_SCORE, -alpha, 1);
            }
        }
        if (score > best_score) {
            best_move = move;
            best_score = score;
        }
        if (score > alpha) alpha = score;
    }
    return {best_move, best_score};
}

int Searcher::negamax(Board& board, int depth, int alpha, int beta, int ply) {
    check_limit();
    if (ply > 0) {
        int count = 0;
        for (uint64_t h : board.history)
            if (h == board.hash) ++count;
        if (count >= 2) return 0;
    }
    if (depth <= 0) return quiescence(board, alpha, beta, ply);
    int tt_move = -1;
    auto it = tt_.find(board.hash);
    if (it != tt_.end()) {
        const TTEntry& e = it->second;
        if (e.depth >= depth) {
            if (e.flag == 0) return e.value;
            if (e.flag == 1 && e.value >= beta) return e.value;
            if (e.flag == 2 && e.value <= alpha) return e.value;
        }
        tt_move = e.move;
    }
    std::vector<int> moves = board.legal_moves();
    if (moves.empty()) return -MATE_SCORE + ply;
    if (board.in_check(board.turn)) ++depth;
    int alpha_orig = alpha;
    int best_score = -INF_SCORE;
    int best_move = -1;
    bool first = true;
    for (int move : ordered_moves(board, moves, tt_move, ply)) {
        int score;
        {
            MoveGuard guard(board, move);
            if (first) {
                score = -negamax(board, depth - 1, -beta, -alpha, ply + 1);
                first = false;
            } else {
                score = -negamax(board, depth - 1, -alpha - 1, -alpha,
                                 ply + 1);
                if (alpha < score && score < beta)
                    score = -negamax(board, depth - 1, -beta, -alpha,
                                     ply + 1);
            }
        }
        if (score > best_score) {
            best_score = score;
            best_move = move;
        }
        if (score > alpha) alpha = score;
        if (alpha >= beta) {
            if (!is_capture(board, move)) {
                record_killer(ply, move);
                history_[move] += depth * depth;
            }
            break;
        }
    }
    int flag = best_score <= alpha_orig ? 2 : (best_score >= beta ? 1 : 0);
    tt_[board.hash] = TTEntry{depth, flag, best_score, best_move};
    return best_score;
}

int Searcher::quiescence(Board& board, int alpha, int beta, int ply) {
    check_limit();
    int color = board.turn;
    if (board.in_check(color)) {
        std::vector<int> moves = board.legal_moves();
        if (moves.empty()) return -MATE_SCORE + ply;
        int best = -INF_SCORE;
        for (int move : ordered_moves(board, moves, -1, ply)) {
            int score;
            {
                MoveGuard guard(board, move);
                score = -quiescence(board, -beta, -alpha, ply + 1);
            }
            if (score > best) best = score;
            if (score > alpha) alpha = score;
            if (alpha >= beta) break;
        }
        return best;
    }
    int stand_pat = color * evaluate(board);
    if (stand_pat >= beta) return beta;
    if (stand_pat > alpha) alpha = stand_pat;
    int best = stand_pat;
    std::vector<int> pseudo;
    board.pseudo_legal_moves(color, pseudo);
    std::vector<int> captures;
    for (int move : pseudo) {
        if (!move_is_drop(move) && board.squares[move_to_sq(move)] != EMPTY)
            captures.push_back(move);
    }
    for (int move : ordered_moves(board, captures, -1, ply)) {
        if (!move_is_promotion(move)) {
            int victim = board.squares[move_to_sq(move)];
            int victim_type = victim > 0 ? victim : -victim;
            if (stand_pat + PIECE_VALUES[victim_type] + 200 <= alpha)
                continue;
        }
        int score;
        {
            MoveGuard guard(board, move);
            if (board.is_attacked(board.king_square(color), -color))
                continue;
            score = -quiescence(board, -beta, -alpha, ply + 1);
        }
        if (score > best) best = score;
        if (score > alpha) alpha = score;
        if (alpha >= beta) break;
    }
    return best;
}

bool Searcher::is_capture(const Board& board, int move) const {
    return !move_is_drop(move) && board.squares[move_to_sq(move)] != EMPTY;
}

void Searcher::record_killer(int ply, int move) {
    if (static_cast<int>(killers_.size()) <= ply) killers_.resize(ply + 1, {-1, -1});
    auto& killers = killers_[ply];
    if (killers[0] == move) return;
    killers[1] = killers[0];
    killers[0] = move;
}

std::vector<int> Searcher::ordered_moves(const Board& board,
                                         const std::vector<int>& moves,
                                         int tt_move, int ply) {
    std::array<int, 2> killers = {-1, -1};
    if (ply < static_cast<int>(killers_.size())) killers = killers_[ply];
    auto key = [&](int move) {
        long score = 0;
        if (tt_move >= 0 && move == tt_move) score += 100000000L;
        if (!move_is_drop(move)) {
            int victim = board.squares[move_to_sq(move)];
            if (victim != EMPTY) {
                int attacker = board.squares[move_from_sq(move)];
                int vt = victim > 0 ? victim : -victim;
                int at = attacker > 0 ? attacker : -attacker;
                score += 10000000L + PIECE_VALUES[vt] * 16 - PIECE_VALUES[at];
            }
        }
        if (move == killers[0]) score += 1000000L;
        else if (move == killers[1]) score += 1000000L - 1000L;
        if (move_is_promotion(move)) score += 100000L;
        score += history_[move];
        return score;
    };
    std::vector<int> result = moves;
    std::stable_sort(result.begin(), result.end(),
                     [&](int a, int b) { return key(a) > key(b); });
    return result;
}

}  // namespace shogi
