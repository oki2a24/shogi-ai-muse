// USIプロトコルの入出力（C++版）。Python版 usi.py と同じコマンドに
// 同じ規則で応答する。検証用に perft / eval コマンドも受け付ける。
#include <algorithm>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

#include "board.h"
#include "book.h"
#include "evaluate.h"
#include "search.h"

namespace {

using namespace shogi;

constexpr int DEFAULT_DEPTH = 30;

std::vector<std::string> split(const std::string& line) {
    std::istringstream iss(line);
    std::vector<std::string> tokens;
    std::string token;
    while (iss >> token) tokens.push_back(token);
    return tokens;
}

struct Engine {
    Board board = Board::from_sfen(STARTPOS_SFEN);
    Searcher searcher;

    void set_position(const std::vector<std::string>& tokens) {
        size_t idx;
        if (tokens[1] == "startpos") {
            board = Board::from_sfen(STARTPOS_SFEN);
            idx = 2;
        } else {
            std::string sfen;
            for (int i = 0; i < 4; ++i) {
                if (i) sfen += " ";
                sfen += tokens[2 + i];
            }
            board = Board::from_sfen(sfen);
            idx = 6;
        }
        if (idx < tokens.size() && tokens[idx] == "moves") {
            for (size_t i = idx + 1; i < tokens.size(); ++i)
                board.make_move(board.parse_usi_move(tokens[i]));
        }
    }

    // go の引数から (最大深さ, 制限時間[秒], ノード上限) を決める。
    // Python版 _parse_go と同じ規則。
    void parse_go(const std::vector<std::string>& tokens, int& max_depth,
                  double& time_limit, long& node_limit) {
        std::unordered_map<std::string, long> params;
        std::vector<std::string> flags;
        for (size_t i = 1; i < tokens.size();) {
            const std::string& key = tokens[i];
            if ((key == "btime" || key == "wtime" || key == "byoyomi"
                 || key == "binc" || key == "winc" || key == "movetime"
                 || key == "depth" || key == "nodes")
                    && i + 1 < tokens.size()) {
                params[key] = std::stol(tokens[i + 1]);
                i += 2;
            } else {
                flags.push_back(key);
                ++i;
            }
        }
        time_limit = -1;
        node_limit = -1;
        auto has = [&](const char* k) { return params.count(k) > 0; };
        if (has("depth")) {
            max_depth = static_cast<int>(params["depth"]);
            return;
        }
        if (has("nodes")) {
            max_depth = DEFAULT_DEPTH;
            node_limit = params["nodes"];
            return;
        }
        if (has("movetime")) {
            max_depth = DEFAULT_DEPTH;
            time_limit = params["movetime"] / 1000.0 * 0.95;
            return;
        }
        if (has("byoyomi") && params["byoyomi"] != 0) {
            max_depth = DEFAULT_DEPTH;
            time_limit = params["byoyomi"] / 1000.0 * 0.8;
            return;
        }
        const char* remaining = board.turn > 0 ? "btime" : "wtime";
        const char* inc = board.turn > 0 ? "binc" : "winc";
        if (has(remaining)) {
            double limit = params[remaining] / 1000.0 / 15
                + (has(inc) ? params[inc] : 0) / 1000.0 * 0.5;
            max_depth = DEFAULT_DEPTH;
            time_limit = std::max(0.05, std::min(limit, 30.0));
            return;
        }
        max_depth = 4;
    }

    std::string go(const std::vector<std::string>& tokens) {
        std::string book_move = book_lookup(board);
        if (!book_move.empty()) return "bestmove " + book_move;
        int max_depth;
        double time_limit;
        long node_limit;
        parse_go(tokens, max_depth, time_limit, node_limit);
        auto result = searcher.search_bestmove(board, max_depth, time_limit,
                                               node_limit);
        if (result.first < 0) return "bestmove resign";
        return "bestmove " + move_to_usi(result.first);
    }
};

}  // namespace

int main() {
    Engine engine;
    std::string line;
    while (std::getline(std::cin, line)) {
        auto tokens = split(line);
        if (tokens.empty()) continue;
        const std::string& command = tokens[0];
        if (command == "quit") break;
        if (command == "usi") {
            std::cout << "id name shogi-ai-cpp\nid author Muse\nusiok\n";
        } else if (command == "isready") {
            std::cout << "readyok\n";
        } else if (command == "usinewgame") {
            engine.searcher = shogi::Searcher();
            engine.board = shogi::Board::from_sfen(shogi::STARTPOS_SFEN);
        } else if (command == "position") {
            engine.set_position(tokens);
        } else if (command == "go") {
            std::cout << engine.go(tokens) << "\n";
        } else if (command == "d") {
            std::cout << engine.board.to_sfen() << "\n";
        } else if (command == "perft" && tokens.size() >= 2) {
            shogi::Board board = engine.board;
            std::cout << "perft " << shogi::perft(board, std::stoi(tokens[1]))
                      << "\n";
        } else if (command == "eval") {
            std::cout << "eval " << shogi::evaluate(engine.board) << "\n";
        }
        std::cout.flush();
    }
    return 0;
}
