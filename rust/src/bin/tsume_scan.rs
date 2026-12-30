//! 棋譜を再生し、指定した側の手番で詰みがあった局面をJSONLで出す
//! 解析用ツール。
//!
//! 使い方: tsume_scan [--max-ply <奇数>] "<初期局面SFEN>" <b|w> [USI手順...]
//! --max-ply は探す詰みの最大手数で、既定は5（7を指定すると
//! 7手詰めの見逃しも対象になる）。
//! 第2引数は問題化の対象（要）の駒の側で、bが先手、wが後手。
//! 香落ちのように後手から指し始める局でも、初期局面SFENの手番と
//! 対象の側から手番判定するため、そのまま使える。
//! 出力は対象の手番で最大手数以内の詰みがあった局面ごとに1行で、
//! 実戦手が詰み手順に入っていたか（逃したか）を含む。
//! 対局エンジンには組み込まない。

use shogi_ai_rs::board::{move_to_usi, Board, GOTE, SENTE};
use shogi_ai_rs::mate::solve_mate_bounded;

/// 文字列の配列をJSON配列の文字列表現にする。
/// 中身はUSI表記だけなので、引用符の逃避は不要である。
fn json_array(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| format!("\"{s}\"")).collect();
    format!("[{}]", quoted.join(","))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // --max-ply は先頭にだけ置ける。既定は5で、従来の呼び方と互換。
    let (max_ply, rest): (u32, &[String]) = if args.get(1).map(String::as_str) == Some("--max-ply")
    {
        let parsed = args.get(2).and_then(|v| v.parse::<u32>().ok());
        match parsed {
            Some(n) if n >= 1 && n % 2 == 1 => (n, &args[3.min(args.len())..]),
            _ => {
                eprintln!("--max-ply には1以上の奇数を指定してください");
                std::process::exit(2);
            }
        }
    } else {
        (5, &args[1.min(args.len())..])
    };
    if rest.len() < 2 {
        eprintln!("使い方: tsume_scan [--max-ply <奇数>] \"<初期局面SFEN>\" <b|w> [USI手順...]");
        std::process::exit(2);
    }
    let target = match rest[1].as_str() {
        "b" => SENTE,
        "w" => GOTE,
        other => {
            eprintln!("対象の側は b か w で指定してください: {other}");
            std::process::exit(2);
        }
    };
    let mut board = Board::from_sfen(&rest[0]);
    for (index, usi) in rest[2..].iter().enumerate() {
        let ply = index + 1;
        let actual = board.parse_usi_move(usi);
        if !board.legal_moves().contains(&actual) {
            eprintln!(
                "{ply}手目が非合法手です: {usi}（局面: {}）",
                board.to_sfen()
            );
            std::process::exit(1);
        }
        if board.turn == target {
            if let Some(solved) = solve_mate_bounded(&mut board, max_ply) {
                let first_moves: Vec<String> =
                    solved.first_moves.iter().map(|&m| move_to_usi(m)).collect();
                let pv: Vec<String> = solved
                    .principal_variation
                    .iter()
                    .map(|&m| move_to_usi(m))
                    .collect();
                let sfen = board.to_sfen();
                let hand = sfen.split_whitespace().nth(2).unwrap_or("-");
                let board_pieces = board.squares.iter().filter(|&&p| p != 0).count();
                let target_hand: u32 = board.hands[if target == SENTE { 0 } else { 1 }]
                    .iter()
                    .map(|&n| n as u32)
                    .sum();
                println!(
                    "{{\"ply\":{ply},\"mate_in\":{},\"first_moves\":{},\"actual_move\":\"{usi}\",\"missed\":{},\"sfen\":\"{sfen}\",\"principal_variation\":{},\"board_pieces\":{board_pieces},\"hand\":\"{hand}\",\"target_hand_count\":{target_hand}}}",
                    solved.mate_in,
                    json_array(&first_moves),
                    !solved.first_moves.contains(&actual),
                    json_array(&pv),
                );
            }
        }
        board.make_move(actual);
    }
}
