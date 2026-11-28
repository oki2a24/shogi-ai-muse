//! 序盤の定跡データ（Rust版）。Python版 book.py と同じ手順を収録する。
//! 手順を初期局面から再生し、局面ハッシュから次の一手への対応表を作る。

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::board::{Board, STARTPOS_SFEN};

/// 収録する定跡手順（矢倉の基本手順と横歩取りの出だし）。
const LINES: [&[&str]; 2] = [
    &["7g7f", "3c3d", "6g6f", "4c4d", "7i6h", "3a3b", "6i7h"],
    &["7g7f", "8c8d", "2g2f", "8d8e", "2f2e"],
];

/// 局面ハッシュから次の一手（USI表記）への対応表を返す。
fn table() -> &'static HashMap<u64, String> {
    static TABLE: OnceLock<HashMap<u64, String>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = HashMap::new();
        for line in LINES {
            let mut board = Board::from_sfen(STARTPOS_SFEN);
            for usi_move in line {
                t.entry(board.hash)
                    .or_insert_with(|| usi_move.to_string());
                let m = board.parse_usi_move(usi_move);
                board.make_move(m);
            }
        }
        t
    })
}

/// 局面が定跡にあれば次の一手（USI表記）を、なければ None を返す。
pub fn lookup(board: &Board) -> Option<String> {
    table().get(&board.hash).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 初期局面から USI の手順を再生した局面を返す。
    fn board_after(moves: &[&str]) -> Board {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        for usi_move in moves {
            let m = board.parse_usi_move(usi_move);
            board.make_move(m);
        }
        board
    }

    // why: 定跡表が空やダミーに化けると序盤の指し手が変わるため、
    // 初期局面と手順の途中で収録どおりの手が返ることを確認する。
    #[test]
    fn lookup_returns_book_moves() {
        assert_eq!(lookup(&board_after(&[])), Some("7g7f".to_string()));
        assert_eq!(lookup(&board_after(&["7g7f"])), Some("3c3d".to_string()));
        assert_eq!(
            lookup(&board_after(&["7g7f", "3c3d", "6g6f"])),
            Some("4c4d".to_string())
        );
        assert_eq!(
            lookup(&board_after(&["7g7f", "8c8d"])),
            Some("2g2f".to_string())
        );
    }

    // why: 定跡にない手の後は None を返し、通常探索に委ねる仕様を守る。
    #[test]
    fn lookup_returns_none_outside_book() {
        assert_eq!(lookup(&board_after(&["5g5f"])), None);
    }
}
