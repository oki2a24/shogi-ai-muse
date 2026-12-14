//! df-pn詰み探索の解析用ツール。
//!
//! 使い方: mate "<SFEN>" [ノード上限]
//! 手番側を攻め方として、詰み・詰みなし・不明と、詰みの場合は
//! 読み筋をUSI表記で表示する。対局エンジンには組み込まない。

use shogi_ai_rs::board::{move_to_usi, Board};
use shogi_ai_rs::mate::{solve_mate, MateResult};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.len() > 3 {
        eprintln!("使い方: mate \"<SFEN>\" [ノード上限]");
        std::process::exit(2);
    }
    let node_limit: u64 = if args.len() == 3 {
        match args[2].parse() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("ノード上限は整数で指定してください: {}", args[2]);
                std::process::exit(2);
            }
        }
    } else {
        1_000_000
    };
    let mut board = Board::from_sfen(&args[1]);
    let solved = solve_mate(&mut board, node_limit);
    match solved.result {
        MateResult::Mate(pv) => {
            let moves: Vec<String> = pv.iter().map(|&m| move_to_usi(m)).collect();
            println!("mate {} nodes={}", moves.join(" "), solved.nodes);
        }
        MateResult::NoMate => println!("no-mate nodes={}", solved.nodes),
        MateResult::Unknown => println!("unknown nodes={}", solved.nodes),
    }
}
