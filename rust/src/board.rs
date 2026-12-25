//! 盤面表現、SFENの読み書き、合法手生成を担当するモジュール（Rust版）。
//!
//! Python版（shogi_ai/board.py）と同じ意味論で実装する。
//! 座標系は sq = y * 9 + x。x は 0 が 9筋、8 が 1筋、
//! y は 0 が一段目、8 が九段目であり、SFENの記述順と一致する。
//! 駒は符号付き整数で表し、正が先手、負が後手、絶対値が駒種を表す。

/// 先手を表す符号。
pub const SENTE: i8 = 1;
/// 後手を表す符号。
pub const GOTE: i8 = -1;
/// 空きマス。
pub const EMPTY: i8 = 0;

/// 歩。
pub const PAWN: i8 = 1;
/// 香。
pub const LANCE: i8 = 2;
/// 桂。
pub const KNIGHT: i8 = 3;
/// 銀。
pub const SILVER: i8 = 4;
/// 金。
pub const GOLD: i8 = 5;
/// 角。
pub const BISHOP: i8 = 6;
/// 飛。
pub const ROOK: i8 = 7;
/// 玉。
pub const KING: i8 = 8;
/// と金。
pub const PPAWN: i8 = 9;
/// 成香。
pub const PLANCE: i8 = 10;
/// 成桂。
pub const PKNIGHT: i8 = 11;
/// 成銀。
pub const PSILVER: i8 = 12;
/// 馬。
pub const HORSE: i8 = 13;
/// 龍。
pub const DRAGON: i8 = 14;

/// 持ち駒の並び順（飛・角・金・銀・桂・香・歩）。
pub const HAND_TYPES: [i8; 7] = [ROOK, BISHOP, GOLD, SILVER, KNIGHT, LANCE, PAWN];

/// 駒種から持ち駒配列の位置を返す（持ち駒にならない駒種は -1）。
pub fn hand_index(piece_type: i8) -> i32 {
    match piece_type {
        ROOK => 0,
        BISHOP => 1,
        GOLD => 2,
        SILVER => 3,
        KNIGHT => 4,
        LANCE => 5,
        PAWN => 6,
        _ => -1,
    }
}

/// 初期局面のSFEN。
pub const STARTPOS_SFEN: &str = "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1";

/// 打ち手の移動元に使う基数。from = DROP_BASE + 持ち駒位置 で打ち手を表す。
pub const DROP_BASE: u16 = 81;

/// ヌルムーブ（パス）を表す番兵の手。通常の手とは決して衝突しない。
pub const NULL_MOVE: u16 = u16::MAX;

/// 手から移動先のマスを取り出す。
pub fn move_to_sq(m: u16) -> usize {
    (m & 0x7F) as usize
}

/// 手から移動元（打ち手では DROP_BASE + 持ち駒位置）を取り出す。
pub fn move_from_sq(m: u16) -> u16 {
    (m >> 7) & 0x7F
}

/// 手が成りかどうかを返す。
pub fn move_is_promotion(m: u16) -> bool {
    m & (1 << 14) != 0
}

/// 手が持ち駒を打つ手かどうかを返す。
pub fn move_is_drop(m: u16) -> bool {
    move_from_sq(m) >= DROP_BASE
}

/// 打ち手で打つ駒種を返す。
pub fn move_drop_type(m: u16) -> i8 {
    HAND_TYPES[(move_from_sq(m) - DROP_BASE) as usize]
}

/// 手の構成要素を整数に詰める。
pub fn pack_move(frm: u16, to: u16, promote: bool) -> u16 {
    to | (frm << 7) | if promote { 1 << 14 } else { 0 }
}

/// 駒種のSFEN文字を返す。
fn piece_letter(piece_type: i8) -> char {
    match piece_type {
        PAWN => 'P',
        LANCE => 'L',
        KNIGHT => 'N',
        SILVER => 'S',
        GOLD => 'G',
        BISHOP => 'B',
        ROOK => 'R',
        KING => 'K',
        _ => '?',
    }
}

/// SFEN文字から駒種を返す。
fn letter_to_piece(ch: char) -> i8 {
    match ch.to_ascii_uppercase() {
        'P' => PAWN,
        'L' => LANCE,
        'N' => KNIGHT,
        'S' => SILVER,
        'G' => GOLD,
        'B' => BISHOP,
        'R' => ROOK,
        'K' => KING,
        _ => EMPTY,
    }
}

/// 成り先の駒種を返す（成れない駒種は 0）。
pub fn promote_to(piece_type: i8) -> i8 {
    match piece_type {
        PAWN => PPAWN,
        LANCE => PLANCE,
        KNIGHT => PKNIGHT,
        SILVER => PSILVER,
        BISHOP => HORSE,
        ROOK => DRAGON,
        _ => 0,
    }
}

/// 成り駒から元の駒種を返す（成り駒でなければ 0）。
pub fn demote_to(piece_type: i8) -> i8 {
    match piece_type {
        PPAWN => PAWN,
        PLANCE => LANCE,
        PKNIGHT => KNIGHT,
        PSILVER => SILVER,
        HORSE => BISHOP,
        DRAGON => ROOK,
        _ => 0,
    }
}

/// 駒種が成れるかどうかを返す。
fn is_promotable(piece_type: i8) -> bool {
    matches!(piece_type, PAWN | LANCE | KNIGHT | SILVER | BISHOP | ROOK)
}

/// 先手から見た1マスの移動量の一覧を返す。後手は dy の符号を反転して使う。
fn step_moves(piece_type: i8) -> &'static [(i32, i32)] {
    match piece_type {
        PAWN => &[(0, -1)],
        KNIGHT => &[(-1, -2), (1, -2)],
        SILVER => &[(0, -1), (-1, -1), (1, -1), (-1, 1), (1, 1)],
        GOLD | PPAWN | PLANCE | PKNIGHT | PSILVER => {
            &[(0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0), (0, 1)]
        }
        KING => &[
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ],
        HORSE => &[(0, -1), (0, 1), (-1, 0), (1, 0)],
        DRAGON => &[(-1, -1), (1, -1), (-1, 1), (1, 1)],
        _ => &[],
    }
}

/// 駒種の滑り移動の方向一覧を返す。
fn slide_moves(piece_type: i8) -> &'static [(i32, i32)] {
    match piece_type {
        LANCE => &[(0, -1)],
        BISHOP | HORSE => &[(-1, -1), (1, -1), (-1, 1), (1, 1)],
        ROOK | DRAGON => &[(0, -1), (0, 1), (-1, 0), (1, 0)],
        _ => &[],
    }
}

/// マス番号をUSIのマス表記（例: 7f）に変換する。
pub fn square_to_usi(sq: usize) -> String {
    let mut s = String::with_capacity(2);
    s.push(char::from_digit(9 - (sq % 9) as u32, 10).unwrap());
    s.push((b'a' + (sq / 9) as u8) as char);
    s
}

/// 手をUSI文字列に変換する。
pub fn move_to_usi(m: u16) -> String {
    let to = square_to_usi(move_to_sq(m));
    if move_is_drop(m) {
        return format!("{}*{}", piece_letter(move_drop_type(m)), to);
    }
    let mut usi = format!("{}{}", square_to_usi(move_from_sq(m) as usize), to);
    if move_is_promotion(m) {
        usi.push('+');
    }
    usi
}

// Zobristハッシュ用の乱数表。固定種の splitmix64 でコンパイル時に生成する。
struct Zobrist {
    piece: [[u64; 81]; 29],
    hand: [[[u64; 19]; 7]; 2],
    side: u64,
}

const fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

static ZOBRIST: Zobrist = {
    let mut state: u64 = 20261128;
    let mut piece = [[0u64; 81]; 29];
    let mut i = 0;
    while i < 29 {
        let mut j = 0;
        while j < 81 {
            piece[i][j] = splitmix64(&mut state);
            j += 1;
        }
        i += 1;
    }
    let mut hand = [[[0u64; 19]; 7]; 2];
    let mut c = 0;
    while c < 2 {
        let mut t = 0;
        while t < 7 {
            let mut n = 0;
            while n < 19 {
                hand[c][t][n] = splitmix64(&mut state);
                n += 1;
            }
            t += 1;
        }
        c += 1;
    }
    let side = splitmix64(&mut state);
    Zobrist { piece, hand, side }
};

/// 手番をZobrist表の添字に変換する。
fn color_index(color: i8) -> usize {
    if color == SENTE {
        0
    } else {
        1
    }
}

/// 段 y が color 側にとって行き場のなくなる段かを返す。
/// 製品コードは空きマス列の区間で判定するため、参照実装である
/// テストだけが使う。
#[cfg(test)]
fn is_last_rank(color: i8, y: i32) -> bool {
    if color == SENTE {
        y == 0
    } else {
        y == 8
    }
}

/// 段 y が桂の行き場のなくなる2段以内かを返す。テスト専用
/// （is_last_rank と同じ理由）。
#[cfg(test)]
fn is_last_two_ranks(color: i8, y: i32) -> bool {
    if color == SENTE {
        y <= 1
    } else {
        y >= 7
    }
}

/// 将棋の局面を表す構造体。
///
/// 公開APIは SFEN の読み書き（from_sfen / to_sfen）、合法手生成
/// （legal_moves）、手の実行と取り消し（make_move / unmake_move）、
/// 王手判定（in_check）を中心とする。
#[derive(Clone)]
pub struct Board {
    /// 盤上の駒。符号付きで、正が先手、負が後手、絶対値が駒種。
    pub squares: [i8; 81],
    /// 持ち駒。[手番の添字][持ち駒位置]。手番の添字は先手0・後手1。
    pub hands: [[u8; 7]; 2],
    /// 手番（SENTE または GOTE）。
    pub turn: i8,
    /// 手数。
    pub move_number: u32,
    /// 局面のZobristハッシュ。
    pub hash: u64,
    /// 両玉のマス。[手番の添字]。探索と評価で頻繁に使うため保持する。
    pub king_sqs: [usize; 2],
    /// 初期局面から現在までのハッシュ履歴。千日手判定に使う。
    pub history: Vec<u64>,
    /// history と並行する、各局面で手番側が王手されているか。
    /// 連続王手千日手の判定（循環区間の手がすべて王手か）に使う。
    /// 着手のたびに王手判定をすると探索が遅くなるため、着手時は
    /// None（未確定）を積み、探索ノードの入口や棋譜再生時に
    /// resolve_check_history で確定させる。未確定のまま判定に
    /// 使われた区間は王手でないものとして扱われ、連続王手とは
    /// 判定されない（従来の引き分け扱いに落ちる）。
    pub check_history: Vec<Option<bool>>,
    undo: Vec<(u16, i8)>,
}

impl Default for Board {
    /// 空の盤面で初期化する。通常は from_sfen から生成する。
    fn default() -> Self {
        Board {
            squares: [EMPTY; 81],
            hands: [[0; 7]; 2],
            turn: SENTE,
            move_number: 1,
            hash: 0,
            king_sqs: [0, 0],
            history: vec![0],
            check_history: vec![None],
            undo: Vec::new(),
        }
    }
}

impl Board {
    /// SFEN文字列から局面を生成する。
    pub fn from_sfen(sfen: &str) -> Board {
        let mut board = Board::default();
        let parts: Vec<&str> = sfen.split_whitespace().collect();
        let mut x: i32 = 0;
        let mut y: i32 = 0;
        let chars: Vec<char> = parts[0].chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '/' {
                y += 1;
                x = 0;
                i += 1;
                continue;
            }
            if ch.is_ascii_digit() {
                x += ch.to_digit(10).unwrap() as i32;
                i += 1;
                continue;
            }
            let mut promoted = false;
            let mut ch = ch;
            if ch == '+' {
                promoted = true;
                i += 1;
                ch = chars[i];
            }
            let mut piece_type = letter_to_piece(ch);
            if promoted {
                piece_type = promote_to(piece_type);
            }
            let color = if ch.is_ascii_uppercase() { SENTE } else { GOTE };
            board.squares[(y * 9 + x) as usize] = color * piece_type;
            x += 1;
            i += 1;
        }
        board.turn = if parts.len() < 2 || parts[1] == "b" {
            SENTE
        } else {
            GOTE
        };
        if parts.len() >= 3 && parts[2] != "-" {
            let mut count: u8 = 0;
            for ch in parts[2].chars() {
                if ch.is_ascii_digit() {
                    count = count * 10 + ch.to_digit(10).unwrap() as u8;
                    continue;
                }
                let piece_type = letter_to_piece(ch);
                let color = if ch.is_ascii_uppercase() { SENTE } else { GOTE };
                let idx = hand_index(piece_type) as usize;
                board.hands[color_index(color)][idx] = if count > 0 { count } else { 1 };
                count = 0;
            }
        }
        if parts.len() >= 4 {
            board.move_number = parts[3].parse().unwrap_or(1);
        }
        board.hash = board.compute_hash();
        board.history = vec![board.hash];
        for color in [SENTE, GOTE] {
            let target = color * KING;
            board.king_sqs[color_index(color)] =
                board.squares.iter().position(|&p| p == target).unwrap_or(0);
        }
        board.check_history = vec![Some(board.in_check(board.turn))];
        board
    }

    /// 局面をSFEN文字列に変換する。
    pub fn to_sfen(&self) -> String {
        let mut out = String::new();
        for y in 0..9 {
            if y > 0 {
                out.push('/');
            }
            let mut empty = 0;
            for x in 0..9 {
                let piece = self.squares[y * 9 + x];
                if piece == EMPTY {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    out.push(char::from_digit(empty, 10).unwrap());
                    empty = 0;
                }
                let piece_type = piece.abs();
                let mut letter = String::new();
                let demoted = demote_to(piece_type);
                if demoted != 0 {
                    letter.push('+');
                    letter.push(piece_letter(demoted));
                } else {
                    letter.push(piece_letter(piece_type));
                }
                if piece < 0 {
                    letter = letter.to_ascii_lowercase();
                }
                out.push_str(&letter);
            }
            if empty > 0 {
                out.push(char::from_digit(empty, 10).unwrap());
            }
        }
        out.push_str(if self.turn == SENTE { " b " } else { " w " });
        let mut hand_text = String::new();
        for color in [SENTE, GOTE] {
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                let n = self.hands[color_index(color)][i];
                if n > 0 {
                    let mut letter = piece_letter(piece_type);
                    if color == GOTE {
                        letter = letter.to_ascii_lowercase();
                    }
                    if n > 1 {
                        hand_text.push_str(&n.to_string());
                    }
                    hand_text.push(letter);
                }
            }
        }
        out.push_str(if hand_text.is_empty() {
            "-"
        } else {
            &hand_text
        });
        out.push_str(&format!(" {}", self.move_number));
        out
    }

    /// 局面全体からZobristハッシュを計算する。
    fn compute_hash(&self) -> u64 {
        let mut h = 0u64;
        for (sq, &piece) in self.squares.iter().enumerate() {
            if piece != EMPTY {
                h ^= ZOBRIST.piece[(piece + 14) as usize][sq];
            }
        }
        for color in [SENTE, GOTE] {
            let ci = color_index(color);
            for i in 0..7 {
                h ^= ZOBRIST.hand[ci][i][self.hands[ci][i] as usize];
            }
        }
        if self.turn == GOTE {
            h ^= ZOBRIST.side;
        }
        h
    }

    /// 指定した側の玉のマスを返す（保持している値を返す）。
    pub fn king_square(&self, color: i8) -> usize {
        self.king_sqs[color_index(color)]
    }

    /// 手番側が入玉宣言勝ち（27点法）を宣言できるか。
    ///
    /// 条件: 玉が敵陣（相手側の3段）に入り、王手されておらず、
    /// 敵陣内の自駒（玉を除く）が10枚以上、持ち点（敵陣内の自駒と
    /// 持ち駒、大駒5点・小駒1点）が先手28点以上／後手27点以上。
    /// 探索の各ノードから呼ばれるため、玉が敵陣にない通常局面では
    /// 王手判定や盤面走査をせず即座に偽を返す。
    #[inline]
    pub fn can_declare_nyugyoku(&self) -> bool {
        let color = self.turn;
        // マス番号は段*9+筋のため、敵陣は先手で26以下、後手で54以上。
        let in_camp = |sq: usize| {
            if color == SENTE {
                sq <= 26
            } else {
                sq >= 54
            }
        };
        if !in_camp(self.king_square(color)) {
            return false;
        }
        if self.in_check(color) {
            return false;
        }
        let mut camp_pieces = 0;
        let mut points = 0;
        for (sq, &piece) in self.squares.iter().enumerate() {
            if piece.signum() != color || piece.abs() == KING || !in_camp(sq) {
                continue;
            }
            camp_pieces += 1;
            points += if matches!(piece.abs(), ROOK | BISHOP | HORSE | DRAGON) {
                5
            } else {
                1
            };
        }
        let hand = &self.hands[if color == SENTE { 0 } else { 1 }];
        for (idx, &count) in hand.iter().enumerate() {
            // HAND_TYPES の先頭2種（飛・角）が大駒。
            points += i32::from(count) * if idx < 2 { 5 } else { 1 };
        }
        let threshold = if color == SENTE { 28 } else { 27 };
        camp_pieces >= 10 && points >= threshold
    }

    /// 指定した側の玉に王手がかかっているかを返す。
    pub fn in_check(&self, color: i8) -> bool {
        self.is_attacked(self.king_square(color), -color)
    }

    /// マス sq が by 側の駒に利いているかを返す。
    pub fn is_attacked(&self, sq: usize, by: i8) -> bool {
        let x = (sq % 9) as i32;
        let y = (sq / 9) as i32;
        let squares = &self.squares;
        let at = |nx: i32, ny: i32| -> i8 {
            if (0..9).contains(&nx) && (0..9).contains(&ny) {
                squares[(ny * 9 + nx) as usize]
            } else {
                // 盤外はどの駒とも一致しない値で表す。
                i8::MAX
            }
        };
        let fwd = -(by as i32);
        // 歩は手前1マス、桂は手前2マス。
        if at(x, y - fwd) == by * PAWN {
            return true;
        }
        let ny = y - 2 * fwd;
        if at(x - 1, ny) == by * KNIGHT || at(x + 1, ny) == by * KNIGHT {
            return true;
        }
        // 銀は斜めと前方。
        for (dx, dy) in [(0, -fwd), (-1, -fwd), (1, -fwd), (-1, fwd), (1, fwd)] {
            if at(x + dx, y + dy) == by * SILVER {
                return true;
            }
        }
        // 金と成り駒（金と同じ動き）。
        for (dx, dy) in [(0, -fwd), (-1, -fwd), (1, -fwd), (-1, 0), (1, 0), (0, fwd)] {
            let piece = at(x + dx, y + dy);
            if piece != EMPTY && piece != i8::MAX && (piece > 0) == (by > 0) {
                let t = piece.abs();
                if t == GOLD || t == PPAWN || t == PLANCE || t == PKNIGHT || t == PSILVER {
                    return true;
                }
            }
        }
        // 玉は周囲8マス。
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                if at(x + dx, y + dy) == by * KING {
                    return true;
                }
            }
        }
        // 斜め方向: 角・馬と、隣接する龍。
        for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            if at(x + dx, y + dy) == by * DRAGON {
                return true;
            }
            let (mut nx, mut ny) = (x + dx, y + dy);
            while (0..9).contains(&nx) && (0..9).contains(&ny) {
                let piece = squares[(ny * 9 + nx) as usize];
                if piece != EMPTY {
                    if piece == by * BISHOP || piece == by * HORSE {
                        return true;
                    }
                    break;
                }
                nx += dx;
                ny += dy;
            }
        }
        // 縦横方向: 飛・龍と、隣接する馬。
        for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
            if at(x + dx, y + dy) == by * HORSE {
                return true;
            }
            let (mut nx, mut ny) = (x + dx, y + dy);
            while (0..9).contains(&nx) && (0..9).contains(&ny) {
                let piece = squares[(ny * 9 + nx) as usize];
                if piece != EMPTY {
                    if piece == by * ROOK || piece == by * DRAGON {
                        return true;
                    }
                    break;
                }
                nx += dx;
                ny += dy;
            }
        }
        // 香は前方への滑り。
        let mut ny = y - fwd;
        while (0..9).contains(&ny) {
            let piece = squares[(ny * 9 + x) as usize];
            if piece != EMPTY {
                if piece == by * LANCE {
                    return true;
                }
                break;
            }
            ny -= fwd;
        }
        false
    }
}

/// 配置 squares のもとで、マス sq に利いている color 側の駒を
/// (マス, 駒種) の一覧で返す。
///
/// SEE（静的交換評価）の交換計算では、駒を取り除いた仮想配置でも
/// 利きを数える必要があるため、盤面は Board ではなくマス配列で
/// 受け取る。滑り駒の利きは squares 上の駒に遮られるものとして
/// 判定し、対象マス自体は（取る駒が乗っていても）利きが届く扱いに
/// する。
pub fn attackers_to(squares: &[i8; 81], sq: usize, color: i8) -> Vec<(usize, i8)> {
    // 旧81マス走査と列挙順まで一致させるため、最後にマス番号
    // 昇順へ整列する。同価値攻撃駒の選択が最小マス番号になる
    // 現行規則を保つためであり、順序を変えるとSEE値が変わり得る。
    let mut result: Vec<(usize, i8)> = Vec::new();
    for_each_attacker(squares, sq, color, |from, piece_type| {
        result.push((from, piece_type));
    });
    result.sort_unstable();
    result.dedup();
    result
}

/// マス sq に利いている color 側の駒のうち、value（駒種）が
/// 最小のものを返す。同価値ではマス番号が最小のものを選ぶ
/// （attackers_to を整列して先頭の最小値を取る現行規則と同一）。
///
/// SEEの交換計算は最安の攻撃駒だけを必要とするため、一覧の
/// 割り当てと整列を省く専用入口にする（Round 56段階0）。
pub fn cheapest_attacker_to(
    squares: &[i8; 81],
    sq: usize,
    color: i8,
    value: impl Fn(i8) -> i32,
) -> Option<(usize, i8)> {
    let mut best: Option<(i32, usize, i8)> = None;
    for_each_attacker(squares, sq, color, |from, piece_type| {
        let key = (value(piece_type), from);
        if best.is_none_or(|(bv, bf, _)| key < (bv, bf)) {
            best = Some((key.0, from, piece_type));
        }
    });
    best.map(|(_, from, piece_type)| (from, piece_type))
}

/// マス sq に利いている color 側の駒を (マス, 駒種) で列挙する。
///
/// 対象マスから逆探索し、利き得る位置だけを調べる。列挙順は
/// 保証しない（順序が要る呼び出し側は attackers_to を使う）。
/// 馬・龍の隣接利きは1マス駒と滑り駒の両経路で見つかり得る
/// ため、同じ駒が2回列挙されることがある。
fn for_each_attacker(squares: &[i8; 81], sq: usize, color: i8, mut f: impl FnMut(usize, i8)) {
    let tx = (sq % 9) as i32;
    let ty = (sq / 9) as i32;
    // 1マス駒（桂の2マス先を含む）が居得る周囲を調べる。
    for dy in -2..=2i32 {
        for dx in -1..=1i32 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let (x, y) = (tx + dx, ty + dy);
            if !(0..9).contains(&x) || !(0..9).contains(&y) {
                continue;
            }
            let from = (y * 9 + x) as usize;
            let piece = squares[from];
            if piece == EMPTY || (piece > 0) != (color > 0) {
                continue;
            }
            let piece_type = piece.abs();
            // 駒から対象マスへの移動量が移動表にあるか。
            let need = (-dx, -dy * color as i32);
            if step_moves(piece_type).contains(&need) {
                f(from, piece_type);
            }
        }
    }
    // 滑り駒は対象マスから8方向へ進み、最初に当たった駒だけが
    // 候補になる（その背後は敵味方を問わず遮られる）。
    for (dx, dy) in [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ] {
        let (mut x, mut y) = (tx + dx, ty + dy);
        while (0..9).contains(&x) && (0..9).contains(&y) {
            let from = (y * 9 + x) as usize;
            let piece = squares[from];
            if piece != EMPTY {
                if (piece > 0) == (color > 0) {
                    let piece_type = piece.abs();
                    // 駒から対象マスへの方向が滑り移動表にあるか。
                    let need = (-dx, -dy * color as i32);
                    if slide_moves(piece_type).contains(&need) {
                        f(from, piece_type);
                    }
                }
                break;
            }
            x += dx;
            y += dy;
        }
    }
}

impl Board {
    /// 盤上の駒の移動手を追加する。成りの可否と強制成りを処理する。
    fn append_board_move(
        &self,
        moves: &mut Vec<u16>,
        color: i8,
        frm: usize,
        to: usize,
        piece_type: i8,
    ) {
        let target = self.squares[to];
        if target != EMPTY && (target > 0) == (color > 0) {
            return;
        }
        if is_promotable(piece_type) {
            let (in_zone, forced) = if color > 0 {
                (
                    frm < 27 || to < 27,
                    ((piece_type == PAWN || piece_type == LANCE) && to / 9 == 0)
                        || (piece_type == KNIGHT && to / 9 <= 1),
                )
            } else {
                (
                    frm >= 54 || to >= 54,
                    ((piece_type == PAWN || piece_type == LANCE) && to / 9 == 8)
                        || (piece_type == KNIGHT && to / 9 >= 7),
                )
            };
            if in_zone {
                if forced {
                    moves.push(pack_move(frm as u16, to as u16, true));
                } else {
                    moves.push(pack_move(frm as u16, to as u16, false));
                    moves.push(pack_move(frm as u16, to as u16, true));
                }
                return;
            }
        }
        moves.push(pack_move(frm as u16, to as u16, false));
    }

    /// 盤上の駒の移動手（疑似合法）を生成する。
    ///
    /// `captures_only` が真の場合は相手の駒を取る手だけを生成する。
    /// 生成順はどちらの場合も同じ走査順であり、駒取りだけの列は
    /// 全移動手の列から駒取りを抽出した列と一致する（静止探索が
    /// 探索木を変えずに駒取り専用生成へ切り替えるための前提）。
    fn pseudo_legal_board_moves(&self, color: i8, moves: &mut Vec<u16>, captures_only: bool) {
        for sq in 0..81usize {
            let piece = self.squares[sq];
            if piece == EMPTY || (piece > 0) != (color > 0) {
                continue;
            }
            let piece_type = piece.abs();
            let x = (sq % 9) as i32;
            let y = (sq / 9) as i32;
            for &(dx, dy) in step_moves(piece_type) {
                let nx = x + dx;
                let ny = y + dy * color as i32;
                if (0..9).contains(&nx) && (0..9).contains(&ny) {
                    let to = (ny * 9 + nx) as usize;
                    if captures_only {
                        let target = self.squares[to];
                        if target == EMPTY || (target > 0) == (color > 0) {
                            continue;
                        }
                    }
                    self.append_board_move(moves, color, sq, to, piece_type);
                }
            }
            for &(dx, dy) in slide_moves(piece_type) {
                let mut nx = x + dx;
                let mut ny = y + dy * color as i32;
                while (0..9).contains(&nx) && (0..9).contains(&ny) {
                    let to = (ny * 9 + nx) as usize;
                    let target = self.squares[to];
                    if target != EMPTY && (target > 0) == (color > 0) {
                        break;
                    }
                    if !captures_only || target != EMPTY {
                        self.append_board_move(moves, color, sq, to, piece_type);
                    }
                    if target != EMPTY {
                        break;
                    }
                    nx += dx;
                    ny += dy * color as i32;
                }
            }
        }
    }

    /// 玉の安全を除く制約を満たす駒を取る手だけを生成する（疑似合法）。
    ///
    /// 静止探索専用。全疑似合法手を生成して駒取り以外を捨てる代わりに、
    /// 打ち手生成と取らない手の生成を省く。列は疑似合法手列から
    /// 駒取りを抽出したものと順序まで一致する。
    pub fn pseudo_legal_captures(&self, color: i8, moves: &mut Vec<u16>) {
        moves.clear();
        self.pseudo_legal_board_moves(color, moves, true);
    }

    /// 玉の安全を除く制約を満たす手（疑似合法手）を生成する。
    ///
    /// 二歩と行き場のない駒の打ちはここで除外する。
    /// 打ち歩詰めは合法手生成の段階で判定する。
    ///
    /// 打ち手は駒種の順・マス番号の昇順に生成する。空きマスと
    /// 二歩判定用の歩のある筋を盤面1回の走査で集めてから駒種ごとに
    /// 空きマスだけを回すことで、駒種ごとの全マス走査を避ける
    /// （ラウンド45段階0。生成順は従来と同一）。
    pub fn pseudo_legal_moves(&self, color: i8, moves: &mut Vec<u16>) {
        moves.clear();
        self.pseudo_legal_board_moves(color, moves, false);
        let hand = &self.hands[color_index(color)];
        if hand.iter().all(|&n| n == 0) {
            return;
        }
        let mut empty_sqs = [0u8; 81];
        let mut empty_count = 0usize;
        // 二歩判定用に、自歩（未成）のある筋をビットで持つ。
        let mut pawn_files: u16 = 0;
        for (sq, &piece) in self.squares.iter().enumerate() {
            if piece == EMPTY {
                empty_sqs[empty_count] = sq as u8;
                empty_count += 1;
            } else if piece == color * PAWN {
                pawn_files |= 1 << (sq % 9);
            }
        }
        let empty_sqs = &empty_sqs[..empty_count];
        // 行き場のない段は空きマス列の前後の区間として切り出す
        // （マス番号は段の昇順に並ぶため）。歩・香は最奥の1段、
        // 桂は最奥の2段を除く。
        let (last_rank_lo, last_rank_hi) = if color == SENTE {
            (empty_sqs.partition_point(|&sq| sq < 9), empty_count)
        } else {
            (0, empty_sqs.partition_point(|&sq| sq < 72))
        };
        let (knight_lo, knight_hi) = if color == SENTE {
            (empty_sqs.partition_point(|&sq| sq < 18), empty_count)
        } else {
            (0, empty_sqs.partition_point(|&sq| sq < 63))
        };
        for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
            if hand[i] == 0 {
                continue;
            }
            let (lo, hi) = match piece_type {
                PAWN | LANCE => (last_rank_lo, last_rank_hi),
                KNIGHT => (knight_lo, knight_hi),
                _ => (0, empty_count),
            };
            for &sq in &empty_sqs[lo..hi] {
                if piece_type == PAWN && pawn_files & (1 << (sq % 9)) != 0 {
                    continue;
                }
                moves.push(pack_move(DROP_BASE + i as u16, u16::from(sq), false));
            }
        }
    }

    /// 現在の手番側に、玉の安全を満たす手が1つでもあるかを返す。
    ///
    /// 打ち歩詰め判定の補助であり、相手の逃げ手の有無だけを見るため、
    /// 打ち歩詰めの再帰判定は行わない。
    fn has_any_legal_move(&mut self) -> bool {
        let color = self.turn;
        let mut moves = Vec::new();
        self.pseudo_legal_moves(color, &mut moves);
        for m in moves {
            self.make_move(m);
            let ok = !self.is_attacked(self.king_square(color), -color);
            self.unmake_move();
            if ok {
                return true;
            }
        }
        false
    }

    /// color 側の玉に対してピンされている自駒のマス一覧を返す。
    ///
    /// 玉から8方向へ進み、最初に当たった自駒の背後に、その方向へ
    /// 滑って利く敵駒（縦横は飛・龍、斜めは角・馬、香は敵の前方から
    /// 玉へ向かう縦方向のみ）があれば、その自駒はピンされている。
    /// ピンされていない駒を動かしても、敵の滑り駒の利きが新たに
    /// 玉へ通ることはない（1マス駒と桂の利きは遮断で変わらない）。
    fn pinned_squares(&self, color: i8) -> [bool; 81] {
        let king_sq = self.king_square(color);
        let kx = (king_sq % 9) as i32;
        let ky = (king_sq / 9) as i32;
        let mut pinned = [false; 81];
        for (dx, dy) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            let mut candidate: Option<usize> = None;
            let (mut x, mut y) = (kx + dx, ky + dy);
            while (0..9).contains(&x) && (0..9).contains(&y) {
                let sq = (y * 9 + x) as usize;
                let piece = self.squares[sq];
                if piece != EMPTY {
                    match candidate {
                        None => {
                            if (piece > 0) != (color > 0) {
                                // 敵駒が先に当たればピンはない。
                                break;
                            }
                            candidate = Some(sq);
                        }
                        Some(cand) => {
                            if (piece > 0) != (color > 0) {
                                let piece_type = piece.abs();
                                let slides_here = if dx != 0 && dy != 0 {
                                    piece_type == BISHOP || piece_type == HORSE
                                } else if dx != 0 {
                                    piece_type == ROOK || piece_type == DRAGON
                                } else {
                                    piece_type == ROOK
                                        || piece_type == DRAGON
                                        // 香は敵の前方へ滑るため、玉から見て
                                        // 敵の前方と反対側にある場合だけ利く。
                                        || (piece_type == LANCE && dy == -(color as i32))
                                };
                                if slides_here {
                                    pinned[cand] = true;
                                }
                            }
                            break;
                        }
                    }
                }
                x += dx;
                y += dy;
            }
        }
        pinned
    }

    /// 王手局面で、玉以外の駒の回避手が着地し得るマスの集合を返す
    /// （ラウンド50段階0、EXP-0061）。単一王手では王手駒のマスと、
    /// 滑り駒（香・角・飛・馬・龍）の王手では合駒マスが対象になる。
    /// 両王手では空集合で、回避できるのは玉の移動だけである。
    /// 対象マス以外への移動・駒打ちは王手を解消できないため、
    /// 着手と自玉安全判定を省略できる（候補手は従来どおり全判定を
    /// 通すので、合法手列は順序まで従来と一致する）。
    fn evasion_target_squares(&self, color: i8, king_sq: usize) -> [bool; 81] {
        let attackers = attackers_to(&self.squares, king_sq, -color);
        let mut target = [false; 81];
        if attackers.len() == 1 {
            let (atk_sq, atk_type) = attackers[0];
            target[atk_sq] = true;
            if matches!(atk_type, LANCE | BISHOP | ROOK | HORSE | DRAGON) {
                let kx = (king_sq % 9) as i32;
                let ky = (king_sq / 9) as i32;
                let ax = (atk_sq % 9) as i32;
                let ay = (atk_sq / 9) as i32;
                let dx = ax - kx;
                let dy = ay - ky;
                // 馬・龍の隣接王手のように滑り方向でない場合は合駒
                // マスがない。王手駒のマスだけが対象になる。
                if dx == 0 || dy == 0 || dx.abs() == dy.abs() {
                    let sx = dx.signum();
                    let sy = dy.signum();
                    let dist = dx.abs().max(dy.abs());
                    for i in 1..dist {
                        target[((ky + sy * i) * 9 + (kx + sx * i)) as usize] = true;
                    }
                }
            }
        }
        target
    }

    /// 手番側の合法手の一覧を返す。打ち歩詰めもここで除外する。
    ///
    /// 非王手局面では、着手と自玉安全確認を省略できる手が多い
    /// （ラウンド41・45段階0、ビット一致の高速化）。
    /// - 駒打ちは空きマスへの自駒追加であり、敵の利きを新たに自玉へ
    ///   通さないため常に自玉安全である。歩打ちだけは打ち歩詰めの
    ///   判定が要るが、それも相手玉の正面に打って王手になる場合に
    ///   限られる。
    /// - 盤上の駒の移動は、玉自身の移動とピンされた駒の移動を除き、
    ///   敵の滑り駒の利きを新たに自玉へ通すことがないため自玉安全
    ///   である（pinned_squares 参照）。
    ///
    /// 王手局面では、玉の移動と対象マス（evasion_target_squares）
    /// への移動・駒打ちだけを候補として着手と自玉安全確認を行う。
    /// 候補でない手は王手を解消できないため着手せず捨てる。
    pub fn legal_moves(&mut self) -> Vec<u16> {
        let color = self.turn;
        let mut pseudo = Vec::new();
        self.pseudo_legal_moves(color, &mut pseudo);
        let mut result = Vec::new();
        let in_check = self.in_check(color);
        let pinned = if in_check {
            [false; 81]
        } else {
            self.pinned_squares(color)
        };
        let king_sq = self.king_square(color);
        // 歩打ちが王手になるのは相手玉の正面のマスに打つ場合だけ。
        let opp_king_sq = self.king_square(-color);
        let pawn_check_sq = {
            let y = (opp_king_sq / 9) as i32 + color as i32;
            if (0..9).contains(&y) {
                Some((y as usize) * 9 + opp_king_sq % 9)
            } else {
                None
            }
        };
        let evasion_target = if in_check {
            self.evasion_target_squares(color, king_sq)
        } else {
            [false; 81]
        };
        for m in pseudo {
            // 駒打ちの移動元はDROP_BASE以上で玉のマスと一致しないため、
            // 玉の移動かどうかは移動元だけで判定できる。
            if in_check && move_from_sq(m) as usize != king_sq && !evasion_target[move_to_sq(m)] {
                continue;
            }
            if !in_check {
                if move_is_drop(m) {
                    if move_drop_type(m) != PAWN || Some(move_to_sq(m)) != pawn_check_sq {
                        result.push(m);
                        continue;
                    }
                } else {
                    let frm = move_from_sq(m) as usize;
                    if frm != king_sq && !pinned[frm] {
                        result.push(m);
                        continue;
                    }
                }
            }
            self.make_move(m);
            if self.is_attacked(self.king_square(color), -color) {
                self.unmake_move();
                continue;
            }
            if move_is_drop(m)
                && move_drop_type(m) == PAWN
                && self.in_check(-color)
                && !self.has_any_legal_move()
            {
                self.unmake_move();
                continue;
            }
            result.push(m);
            self.unmake_move();
        }
        result
    }

    /// 手を実行する。unmake_move で取り消せる。
    pub fn make_move(&mut self, m: u16) {
        let color = self.turn;
        let to = move_to_sq(m);
        let frm = move_from_sq(m);
        let mut captured = EMPTY;
        let ci = color_index(color);
        if move_is_drop(m) {
            let piece_type = move_drop_type(m);
            let idx = hand_index(piece_type) as usize;
            let old = self.hands[ci][idx];
            self.hash ^=
                ZOBRIST.hand[ci][idx][old as usize] ^ ZOBRIST.hand[ci][idx][(old - 1) as usize];
            self.hands[ci][idx] = old - 1;
            self.squares[to] = color * piece_type;
            self.hash ^= ZOBRIST.piece[(color * piece_type + 14) as usize][to];
        } else {
            let piece = self.squares[frm as usize];
            captured = self.squares[to];
            if captured != EMPTY {
                let cap_type = captured.abs();
                let demoted = demote_to(cap_type);
                let base_type = if demoted != 0 { demoted } else { cap_type };
                let idx = hand_index(base_type) as usize;
                let old = self.hands[ci][idx];
                self.hash ^=
                    ZOBRIST.hand[ci][idx][old as usize] ^ ZOBRIST.hand[ci][idx][(old + 1) as usize];
                self.hands[ci][idx] = old + 1;
                self.hash ^= ZOBRIST.piece[(captured + 14) as usize][to];
            }
            self.squares[frm as usize] = EMPTY;
            self.hash ^= ZOBRIST.piece[(piece + 14) as usize][frm as usize];
            if piece.abs() == KING {
                self.king_sqs[ci] = to;
            }
            let new_piece = if move_is_promotion(m) {
                color * promote_to(piece.abs())
            } else {
                piece
            };
            self.squares[to] = new_piece;
            self.hash ^= ZOBRIST.piece[(new_piece + 14) as usize][to];
        }
        self.hash ^= ZOBRIST.side;
        self.turn = -color;
        if color == GOTE {
            self.move_number += 1;
        }
        self.undo.push((m, captured));
        self.history.push(self.hash);
        self.check_history.push(None);
    }

    /// ヌルムーブ（手番だけを渡す）を行う。unmake_move で取り消せる。
    ///
    /// 将棋にパスは存在しないが、ヌルムーブ剪定の検証用に使う。
    pub fn make_null_move(&mut self) {
        let color = self.turn;
        self.hash ^= ZOBRIST.side;
        self.turn = -color;
        if color == GOTE {
            self.move_number += 1;
        }
        self.undo.push((NULL_MOVE, EMPTY));
        self.history.push(self.hash);
        self.check_history.push(None);
    }

    /// 直前の make_move（または make_null_move）を取り消す。
    pub fn unmake_move(&mut self) {
        let (m, captured) = self.undo.pop().unwrap();
        self.history.pop();
        self.check_history.pop();
        let color = -self.turn;
        if color == GOTE {
            self.move_number -= 1;
        }
        self.turn = color;
        self.hash ^= ZOBRIST.side;
        if m == NULL_MOVE {
            return;
        }
        let to = move_to_sq(m);
        let frm = move_from_sq(m);
        let ci = color_index(color);
        if move_is_drop(m) {
            let piece_type = move_drop_type(m);
            let idx = hand_index(piece_type) as usize;
            self.hash ^= ZOBRIST.piece[(color * piece_type + 14) as usize][to];
            self.squares[to] = EMPTY;
            let old = self.hands[ci][idx];
            self.hash ^=
                ZOBRIST.hand[ci][idx][old as usize] ^ ZOBRIST.hand[ci][idx][(old + 1) as usize];
            self.hands[ci][idx] = old + 1;
        } else {
            let new_piece = self.squares[to];
            let piece = if move_is_promotion(m) {
                color * demote_to(new_piece.abs())
            } else {
                new_piece
            };
            self.hash ^= ZOBRIST.piece[(new_piece + 14) as usize][to];
            self.squares[to] = EMPTY;
            self.squares[frm as usize] = piece;
            if piece.abs() == KING {
                self.king_sqs[ci] = frm as usize;
            }
            self.hash ^= ZOBRIST.piece[(piece + 14) as usize][frm as usize];
            if captured != EMPTY {
                let cap_type = captured.abs();
                let demoted = demote_to(cap_type);
                let base_type = if demoted != 0 { demoted } else { cap_type };
                let idx = hand_index(base_type) as usize;
                let old = self.hands[ci][idx];
                self.hash ^=
                    ZOBRIST.hand[ci][idx][old as usize] ^ ZOBRIST.hand[ci][idx][(old - 1) as usize];
                self.hands[ci][idx] = old - 1;
                self.squares[to] = captured;
                self.hash ^= ZOBRIST.piece[(captured + 14) as usize][to];
            }
        }
    }

    /// 現在局面の王手状態を確定させる（未確定の場合のみ計算する）。
    ///
    /// 探索ノードの入口と、棋譜を再生する側（USIの position 等）が
    /// 着手ごとに呼ぶことで、千日手判定に必要な区間の王手履歴が
    /// 揃う。合法手生成などの一時的な着手では呼ばないため、
    /// 探索速度への影響はノード入口の1回分に限られる。
    #[inline]
    pub fn resolve_check_history(&mut self) {
        if self.check_history.last() == Some(&None) {
            let in_check = self.in_check(self.turn);
            if let Some(top) = self.check_history.last_mut() {
                *top = Some(in_check);
            }
        }
    }

    /// USI文字列をこの局面における手に変換する。
    pub fn parse_usi_move(&self, usi: &str) -> u16 {
        let b = usi.as_bytes();
        if usi.len() >= 2 && b[1] == b'*' {
            let piece_type = letter_to_piece(b[0] as char);
            let to = ((b[3] - b'a') as usize) * 9 + (9 - (b[2] - b'0') as usize);
            return pack_move(DROP_BASE + hand_index(piece_type) as u16, to as u16, false);
        }
        let frm = ((b[1] - b'a') as usize) * 9 + (9 - (b[0] - b'0') as usize);
        let to = ((b[3] - b'a') as usize) * 9 + (9 - (b[2] - b'0') as usize);
        pack_move(frm as u16, to as u16, usi.len() > 4 && b[4] == b'+')
    }
}

/// 深さ depth の perft（合法手の総数）を返す。手生成の検証用。
pub fn perft(board: &mut Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut total = 0;
    for m in board.legal_moves() {
        board.make_move(m);
        total += perft(board, depth - 1);
        board.unmake_move();
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{board_after, check_playout, random_playout, usi_history};

    // why: SEEの土台として、利きの列挙が歩のような1マス駒と
    // 金のような1マス駒の両方で正しいことを固定する。
    #[test]
    fn attackers_to_finds_step_pieces() {
        let board = Board::from_sfen("4k4/9/4g4/4r4/4P4/9/9/9/4K4 b - 1");
        // 5d（マス31）への先手の利きは5eの歩だけ。
        let sente = attackers_to(&board.squares, 31, SENTE);
        assert_eq!(sente, vec![(40, PAWN)]);
        // 後手の利きは5cの金だけ（5dの飛車自身は含まない）。
        let gote = attackers_to(&board.squares, 31, GOTE);
        assert_eq!(gote, vec![(22, GOLD)]);
    }

    // why: 交換計算では、前の駒が消えた後に背後の滑り駒の利きが
    // 現れる（X線）ことが本質になるため、その挙動を固定する。
    #[test]
    fn attackers_to_xray_through_vacated_square() {
        let board = Board::from_sfen("k3r4/9/9/4p4/9/9/4R4/4R4/8K b - 1");
        // 5gの飛車が5dを利かせ、5hの飛車は背後に隠れている。
        let before = attackers_to(&board.squares, 31, SENTE);
        assert_eq!(before, vec![(58, ROOK)]);
        // 5gの飛車を取り除くと5hの飛車の利きが現れる。
        let mut squares = board.squares;
        squares[58] = EMPTY;
        let after = attackers_to(&squares, 31, SENTE);
        assert_eq!(after, vec![(67, ROOK)]);
    }

    /// 旧81マス走査の参照実装（attackers_to局所化の等価性検証用）。
    fn attackers_to_reference(squares: &[i8; 81], sq: usize, color: i8) -> Vec<(usize, i8)> {
        let tx = (sq % 9) as i32;
        let ty = (sq / 9) as i32;
        let mut result = Vec::new();
        for from in 0..81usize {
            let piece = squares[from];
            if piece == EMPTY || (piece > 0) != (color > 0) {
                continue;
            }
            let piece_type = piece.abs();
            let x = (from % 9) as i32;
            let y = (from / 9) as i32;
            let mut attacks = false;
            for &(dx, dy) in step_moves(piece_type) {
                if x + dx == tx && y + dy * color as i32 == ty {
                    attacks = true;
                    break;
                }
            }
            if !attacks {
                for &(dx, dy) in slide_moves(piece_type) {
                    let dy = dy * color as i32;
                    let (mut nx, mut ny) = (x + dx, y + dy);
                    while (0..9).contains(&nx) && (0..9).contains(&ny) {
                        if nx == tx && ny == ty {
                            attacks = true;
                            break;
                        }
                        if squares[(ny * 9 + nx) as usize] != EMPTY {
                            break;
                        }
                        nx += dx;
                        ny += dy;
                    }
                    if attacks {
                        break;
                    }
                }
            }
            if attacks {
                result.push((from, piece_type));
            }
        }
        result
    }

    // why: 局所化は列挙順まで含めて旧81マス走査と一致しなければ、
    // 同価値攻撃駒の選択（最小価値の中で最小マス番号）が変わって
    // SEE値と探索木が変わるため、ランダム局面の全マス・両色で
    // 参照実装と比較する。駒を取り除いた仮想配置でも比較し、
    // 交換途中の形を覆う。
    #[test]
    fn prop_attackers_to_matches_reference_on_random_playouts() {
        for seed in 1..=4 {
            check_playout(seed, 200, |board| {
                let mut variants = vec![board.squares];
                let mut removed = board.squares;
                for sq in (0..81).step_by(7) {
                    removed[sq] = EMPTY;
                }
                variants.push(removed);
                for squares in &variants {
                    for sq in 0..81usize {
                        for color in [SENTE, GOTE] {
                            let got = attackers_to(squares, sq, color);
                            let want = attackers_to_reference(squares, sq, color);
                            if got != want {
                                return Err(format!(
                                    "attackers_to不一致 sq={sq} color={color} \
                                     got={got:?} want={want:?}"
                                ));
                            }
                        }
                    }
                }
                Ok(())
            });
        }
    }

    // why: SEE専用の最安攻撃駒取得は割当と整列を省く代わりに
    // 列挙結果から直接最小値を選ぶため、同価値では最小マス番号を
    // 選ぶ現行規則（整列後の先頭最小）まで含めて、attackers_to
    // からの選択と一致することをランダム局面で固定する。価値関数
    // は同点が多発するものと駒種そのものの2通りで比べる。
    #[test]
    fn prop_cheapest_attacker_matches_attackers_to() {
        for seed in 1..=4 {
            check_playout(seed, 200, |board| {
                let mut variants = vec![board.squares];
                let mut removed = board.squares;
                for sq in (0..81).step_by(7) {
                    removed[sq] = EMPTY;
                }
                variants.push(removed);
                for squares in &variants {
                    for sq in 0..81usize {
                        for color in [SENTE, GOTE] {
                            let all = attackers_to(squares, sq, color);
                            for value in [
                                (|t: i8| t as i32) as fn(i8) -> i32,
                                (|t: i8| (t as i32 * 7) % 5) as fn(i8) -> i32,
                            ] {
                                let want = all
                                    .iter()
                                    .min_by_key(|(from, t)| (value(*t), *from))
                                    .copied();
                                let got = cheapest_attacker_to(squares, sq, color, value);
                                if got != want {
                                    return Err(format!(
                                        "cheapest_attacker_to不一致 sq={sq} \
                                         color={color} got={got:?} want={want:?}"
                                    ));
                                }
                            }
                        }
                    }
                }
                Ok(())
            });
        }
    }

    // why: 逆探索は駒種ごとに候補位置と方向判定が異なり、香の
    // 向きや馬・龍の1マス利き、遮蔽を取り違えやすいため、
    // 駒種ごとに列挙結果を固定する。
    #[test]
    fn attackers_to_piece_kinds_and_shielding() {
        // 先手の香は前方（上）にだけ利き、途中の駒に遮られる。
        let board = Board::from_sfen("4k4/9/9/4P4/9/4L4/9/9/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 31, SENTE), vec![(49, LANCE)]);
        assert_eq!(attackers_to(&board.squares, 13, SENTE), vec![]);
        // 後手の香は下向きに利く。
        let board = Board::from_sfen("4k4/4l4/9/9/4p4/9/9/9/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 40, GOTE), vec![(13, LANCE)]);
        // 桂は2マス先の斜めにだけ利く。
        let board = Board::from_sfen("4k4/9/9/9/4P4/9/3N5/9/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 40, SENTE), vec![(57, KNIGHT)]);
        // 馬は斜めに滑り、縦横に1マス利く。
        let board = Board::from_sfen("4k4/9/9/9/4P4/9/9/1+B7/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 40, SENTE), vec![(64, HORSE)]);
        let board = Board::from_sfen("4k4/9/9/9/9/9/4P4/4+B4/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 58, SENTE), vec![(67, HORSE)]);
        // 龍の射線は途中の駒に遮られる。
        let board = Board::from_sfen("4k4/9/9/9/4p4/9/4P4/4+R4/4K4 b - 1");
        assert_eq!(attackers_to(&board.squares, 49, SENTE), vec![(58, PAWN)]);
        assert_eq!(attackers_to(&board.squares, 40, SENTE), vec![]);
        // 盤の隅の対象マスでも筋をまたいで誤判定しない。
        let board = Board::from_sfen("k8/9/9/9/9/9/9/8P/8K b - 1");
        assert_eq!(attackers_to(&board.squares, 0, SENTE), vec![]);
        assert_eq!(attackers_to(&board.squares, 62, SENTE), vec![(71, PAWN)]);
    }

    // why: 手生成の正しさは既知の perft 値でしか保証できないため、
    // Python版と一致した値を固定する。
    #[test]
    fn perft_startpos() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        assert_eq!(perft(&mut board, 1), 30);
        assert_eq!(perft(&mut board, 2), 900);
        assert_eq!(perft(&mut board, 3), 25470);
    }

    // why: SFENの読み書きが往復で壊れないことを保証する
    // （持ち駒と成り駒を含む局面で確認する）。
    #[test]
    fn sfen_roundtrip() {
        let sfen = "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28";
        assert_eq!(Board::from_sfen(sfen).to_sfen(), sfen);
    }

    // why: make/unmake を繰り返しても局面とハッシュが元に戻ることを
    // 保証する（探索の前提条件）。
    #[test]
    fn make_unmake_restores() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let before = board.to_sfen();
        let hash = board.hash;
        for m in board.legal_moves() {
            board.make_move(m);
            board.unmake_move();
            assert_eq!(board.to_sfen(), before);
            assert_eq!(board.hash, hash);
        }
    }

    // why: 持ち駒と成り駒を含む局面でも、打つ手・取る手を含む
    // 全合法手の往復で局面とハッシュが戻ることを保証する。
    #[test]
    fn make_unmake_restores_with_hands() {
        let sfen = "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28";
        let mut board = Board::from_sfen(sfen);
        let before = board.to_sfen();
        let hash = board.hash;
        for m in board.legal_moves() {
            board.make_move(m);
            board.unmake_move();
            assert_eq!(board.to_sfen(), before);
            assert_eq!(board.hash, hash);
        }
    }

    // why: SFENの往復は具体例1局面でしか保証できていなかった。
    // ランダム対局の全局面で往復が壊れないことを保証する
    // （持ち駒・成り駒・手数が絡む局面を広く踏むため）。
    #[test]
    fn prop_sfen_roundtrip_on_random_playouts() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let sfen = board.to_sfen();
                if Board::from_sfen(&sfen).to_sfen() != sfen {
                    return Err(format!("SFEN往復が一致しない: {sfen}"));
                }
                Ok(())
            });
        }
    }

    // why: make/unmake の復元は具体例・1手分でしか保証できて
    // いなかった。ランダム対局の全局面で、全合法手について
    // 指して戻すと局面とハッシュが復元することを保証する。
    #[test]
    fn prop_make_unmake_restores_on_random_playouts() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let before = board.to_sfen();
                let hash = board.hash;
                for m in board.legal_moves() {
                    board.make_move(m);
                    board.unmake_move();
                    if board.to_sfen() != before || board.hash != hash {
                        return Err(format!("make/unmake で復元しない: 手={}", move_to_usi(m)));
                    }
                }
                Ok(())
            });
        }
    }

    // why: 複数手を進めてから全て戻す系列でも復元が崩れないことを
    // 保証する（1手ごとの往復では見えない、undo情報の積み重ねの
    // 破壊を検出するため）。失敗時は最小の手数に絞って報告する。
    #[test]
    fn prop_unmake_all_restores_startpos() {
        for seed in 1..=8 {
            let moves = random_playout(seed, 200);
            for k in 1..=moves.len() {
                let mut board = board_after(&moves[..k]);
                for _ in 0..k {
                    board.unmake_move();
                }
                assert_eq!(
                    board.to_sfen(),
                    STARTPOS_SFEN,
                    "seed={seed} plies={k} moves={}",
                    usi_history(&moves[..k])
                );
                assert_eq!(board.hash, Board::from_sfen(STARTPOS_SFEN).hash);
            }
        }
    }

    // why: 増分更新されるハッシュが、SFEN経由で一から計算した
    // ハッシュと常に一致することを保証する（置換表の前提であり、
    // 増分更新の取りこぼしは具体例では拾いきれないため）。
    #[test]
    fn prop_hash_matches_recompute_on_random_playouts() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let recomputed = Board::from_sfen(&board.to_sfen()).hash;
                if board.hash != recomputed {
                    return Err(format!(
                        "ハッシュが再計算と一致しない: 増分={} 再計算={}",
                        board.hash, recomputed
                    ));
                }
                Ok(())
            });
        }
    }

    // why: 合法手は「指しても自玉が王手状態にならず、相手の玉を
    // 取らない」ことを、ランダム対局の全局面で保証する。手生成の
    // フィルタ漏れを、生成側とは独立に終端条件で検証するため。
    #[test]
    fn prop_legal_moves_are_sound_on_random_playouts() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let mover = board.turn;
                for m in board.legal_moves() {
                    board.make_move(m);
                    let kings_ok = board.squares.iter().filter(|&&p| p == KING).count() == 1
                        && board.squares.iter().filter(|&&p| p == -KING).count() == 1;
                    let own_king_safe = !board.is_attacked(board.king_square(mover), -mover);
                    board.unmake_move();
                    if !kings_ok {
                        return Err(format!("合法手で玉が消える: 手={}", move_to_usi(m)));
                    }
                    if !own_king_safe {
                        return Err(format!(
                            "合法手が自玉を王手状態に晒す: 手={}",
                            move_to_usi(m)
                        ));
                    }
                }
                Ok(())
            });
        }
    }

    // why: 静止探索専用の駒取り生成は、疑似合法手列から駒取りだけを
    // 抽出した列と順序まで完全一致しなければならない。順序が変わると
    // 並び替えの同点処理を通じて探索木が変わり、ビット一致の前提が
    // 崩れるため、ランダム対局の全局面・両色で固定する（ラウンド40
    // 段階0）。
    #[test]
    fn prop_capture_generation_matches_filtered_pseudo_legal() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                for color in [SENTE, GOTE] {
                    let mut pseudo = Vec::new();
                    board.pseudo_legal_moves(color, &mut pseudo);
                    let expected: Vec<u16> = pseudo
                        .into_iter()
                        .filter(|&m| !move_is_drop(m) && board.squares[move_to_sq(m)] != EMPTY)
                        .collect();
                    let mut captures = Vec::new();
                    board.pseudo_legal_captures(color, &mut captures);
                    if captures != expected {
                        return Err(format!(
                            "駒取り列が疑似合法手の抽出と一致しない: color={color} \
                             専用={captures:?} 抽出={expected:?}"
                        ));
                    }
                }
                Ok(())
            });
        }
    }

    // why: 駒打ち生成の走査削減（ラウンド45段階0）で打ち手の
    // 取りこぼしや順序変化が起きると、探索木が静かに変わる。
    // 疑似合法手列の打ち手部分が、駒種×全マスの素朴な走査で作る
    // 参照列と順序まで完全一致することを、ランダム対局の全局面・
    // 両色で固定する（二歩・行き場のない駒の除外を含む）。
    #[test]
    fn prop_drop_generation_matches_naive_reference() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                for color in [SENTE, GOTE] {
                    let mut pseudo = Vec::new();
                    board.pseudo_legal_moves(color, &mut pseudo);
                    let actual: Vec<u16> =
                        pseudo.into_iter().filter(|&m| move_is_drop(m)).collect();
                    let hand = &board.hands[color_index(color)];
                    let mut expected = Vec::new();
                    for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                        if hand[i] == 0 {
                            continue;
                        }
                        for sq in 0..81usize {
                            if board.squares[sq] != EMPTY {
                                continue;
                            }
                            let y = (sq / 9) as i32;
                            if (piece_type == PAWN || piece_type == LANCE) && is_last_rank(color, y)
                            {
                                continue;
                            }
                            if piece_type == KNIGHT && is_last_two_ranks(color, y) {
                                continue;
                            }
                            if piece_type == PAWN
                                && (0..9).any(|yy| board.squares[yy * 9 + sq % 9] == color * PAWN)
                            {
                                continue;
                            }
                            expected.push(pack_move(DROP_BASE + i as u16, sq as u16, false));
                        }
                    }
                    if actual != expected {
                        return Err(format!(
                            "打ち手列が参照実装と一致しない: color={color} \
                             実際={actual:?} 参照={expected:?}"
                        ));
                    }
                }
                Ok(())
            });
        }
    }

    // why: 非王手局面では駒打ちとピンされていない駒の移動について
    // 合法性判定を省略する（ラウンド41・45段階0）ため、合法手列が
    // 全手に着手・自玉安全確認・打ち歩詰め判定を行う素朴な参照実装と
    // 順序まで完全一致することをランダム対局の全局面で固定する。
    // 王手局面への誤適用（反則手の混入）やピンの見落としもこの一致で
    // 検出する。
    #[test]
    fn prop_legal_moves_match_brute_force_reference() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let color = board.turn;
                let mut pseudo = Vec::new();
                board.pseudo_legal_moves(color, &mut pseudo);
                let mut expected = Vec::new();
                for m in pseudo {
                    board.make_move(m);
                    let illegal = board.is_attacked(board.king_square(color), -color)
                        || (move_is_drop(m)
                            && move_drop_type(m) == PAWN
                            && board.in_check(-color)
                            && !board.has_any_legal_move());
                    board.unmake_move();
                    if !illegal {
                        expected.push(m);
                    }
                }
                let actual = board.legal_moves();
                if actual != expected {
                    return Err(format!(
                        "合法手列が参照実装と一致しない: 実際={actual:?} 参照={expected:?}"
                    ));
                }
                Ok(())
            });
        }
    }

    // why: 王手局面では対象マス集合方式（ラウンド50段階0）で候補を
    // 絞るため、両王手・遠距離滑り王手の合駒・馬龍の隣接王手など、
    // 対象マスの定義を間違えると合法な回避手が落ちる形を明示ケースで
    // 固定する。各局面で素朴な参照実装（全手に着手・安全判定）と
    // 順序まで一致することも確認する。
    #[test]
    fn evasion_target_filter_matches_brute_force_on_crafted_checks() {
        let sfens = [
            // 両王手（飛＋角）: 玉の移動だけが候補。
            "4r4/9/9/9/8b/9/9/9/4K4 b GS 1",
            // 遠距離の飛王手: 合駒（5筋への金打ち）が候補に入る。
            "4r4/9/9/9/9/9/9/9/4K4 b G 1",
            // 香の王手、桂の王手、歩の王手。
            "9/9/9/9/4l4/9/9/9/4K4 b G 1",
            "9/9/9/9/9/9/3n5/9/4K4 b - 1",
            "9/9/9/9/9/9/9/4p4/4K4 b - 1",
            // 馬の遠距離王手と隣接王手、龍の隣接王手。
            "9/9/9/9/8+b/9/9/9/4K4 b G 1",
            "9/9/9/9/9/9/9/4+b4/4K4 b - 1",
            "9/9/9/9/9/9/9/5+r3/4K4 b - 1",
            // 龍の遠距離王手、守られた王手駒、詰み局面、後手番の王手。
            "4+r4/9/9/9/9/9/9/9/4K4 b G 1",
            "9/9/9/9/9/9/9/3gr4/4K4 b - 1",
            "9/9/9/9/9/9/9/3gr4/r3K4 b - 1",
            "4k4/9/9/9/9/9/9/9/4R4 w g 1",
            // 角・銀・金の王手、盤端の玉への王手。
            "9/9/9/9/9/9/9/5b3/4K4 b G 1",
            "9/9/9/9/9/9/9/4s4/4K4 b - 1",
            "9/9/9/9/9/9/9/4g4/4K4 b - 1",
            "r8/9/9/9/9/9/9/9/K8 b G 1",
            "8r/9/9/9/9/9/9/9/8K b - 1",
        ];
        for sfen in sfens {
            let mut board = Board::from_sfen(sfen);
            assert!(board.in_check(board.turn), "{sfen}");
            let color = board.turn;
            let mut pseudo = Vec::new();
            board.pseudo_legal_moves(color, &mut pseudo);
            let mut expected = Vec::new();
            for m in pseudo {
                board.make_move(m);
                let illegal = board.is_attacked(board.king_square(color), -color)
                    || (move_is_drop(m)
                        && move_drop_type(m) == PAWN
                        && board.in_check(-color)
                        && !board.has_any_legal_move());
                board.unmake_move();
                if !illegal {
                    expected.push(m);
                }
            }
            assert_eq!(board.legal_moves(), expected, "{sfen}");
            assert_eq!(board.to_sfen(), sfen, "{sfen}");
        }
        // 合駒が実際に合法手へ残ること（対象マスから落ちていない）。
        let legal: Vec<String> = Board::from_sfen("4r4/9/9/9/9/9/9/9/4K4 b G 1")
            .legal_moves()
            .iter()
            .map(|m| move_to_usi(*m))
            .collect();
        assert!(legal.contains(&"G*5h".to_string()), "{legal:?}");
        assert!(!legal.contains(&"G*4h".to_string()), "{legal:?}");
    }

    // why: 対象マス集合が全マス真でも合法手列は正しいまま（従来動作）
    // ため、合法手の一致テストだけでは高速化の消失を検出できない。
    // 集合そのものを固定し、単一滑り王手・両王手・桂王手の形を見る。
    #[test]
    fn evasion_target_squares_shape() {
        // 飛5aから玉5iへの王手: 王手駒5a(4)と合駒5b〜5h(13..67)。
        let board = Board::from_sfen("4r4/9/9/9/9/9/9/9/4K4 b G 1");
        let target = board.evasion_target_squares(SENTE, board.king_square(SENTE));
        let squares: Vec<usize> = (0..81).filter(|&sq| target[sq]).collect();
        assert_eq!(squares, vec![4, 13, 22, 31, 40, 49, 58, 67]);
        // 両王手では空集合（玉の移動だけが候補）。
        let board = Board::from_sfen("4r4/9/9/9/8b/9/9/9/4K4 b GS 1");
        let target = board.evasion_target_squares(SENTE, board.king_square(SENTE));
        assert!(target.iter().all(|&t| !t));
        // 桂6g(57)からの王手では王手駒のマスだけ。
        let board = Board::from_sfen("9/9/9/9/9/9/3n5/9/4K4 b - 1");
        let target = board.evasion_target_squares(SENTE, board.king_square(SENTE));
        let squares: Vec<usize> = (0..81).filter(|&sq| target[sq]).collect();
        assert_eq!(squares, vec![57]);
    }

    // why: 打ち歩詰めの歩打ちは、手番側が王手されていなくても合法手に
    // 入れてはいけない。非王手局面で歩以外の駒打ちの判定を省略する
    // 高速化（ラウンド41段階0）が歩打ちまで省略すると、この手が
    // 混入するため固定する。
    #[test]
    fn pawn_drop_mate_is_illegal_when_not_in_check() {
        // 後手玉5a、5bへの歩打ちは詰みになるが打ち歩詰めで反則。
        // 4aは3c桂、6aは7c桂、4b・6b・5bは5c金が利いている。
        let mut board = Board::from_sfen("4k4/9/2N1G1N2/9/9/9/9/9/4K4 b P 1");
        assert!(!board.in_check(SENTE));
        let legal: Vec<String> = board
            .legal_moves()
            .iter()
            .map(|m| move_to_usi(*m))
            .collect();
        assert!(!legal.contains(&"P*5b".to_string()), "{legal:?}");
        assert!(legal.contains(&"P*5d".to_string()), "{legal:?}");
    }

    // why: ピンされた駒（自玉と敵の滑り駒の間にある駒）の合法性は
    // 移動方向で決まる。ピン判定で合法性テストを省略する高速化
    // （ラウンド45段階0）が、ピン駒の横移動を合法にしたり、ピンの
    // 線上移動・ピン駒による敵駒捕獲を違法にしたりしないよう、
    // 縦・斜め・香の各ピンと、香が逆向きでピンにならない場合を固定する。
    #[test]
    fn pinned_pieces_legal_moves() {
        let legal_usi = |sfen: &str| -> Vec<String> {
            Board::from_sfen(sfen)
                .legal_moves()
                .iter()
                .map(|m| move_to_usi(*m))
                .collect()
        };
        // 飛の縦ピン: 先手飛5hは5筋の移動と敵飛の捕獲のみ合法。
        let legal = legal_usi("4k4/9/9/9/4r4/9/9/4R4/4K4 b - 1");
        assert!(legal.contains(&"5h5e".to_string()), "{legal:?}");
        assert!(legal.contains(&"5h5g".to_string()), "{legal:?}");
        assert!(!legal.contains(&"5h4h".to_string()), "{legal:?}");
        // 角の斜めピン: 先手桂6hはどちらの跳び先も斜め線を離れるため
        // 合法手が1つもない。
        let legal = legal_usi("4k4/9/9/9/9/1b7/9/3N5/4K4 b - 1");
        assert!(!legal.iter().any(|m| m.starts_with("6h")), "{legal:?}");
        // 香のピン: 後手香5aと先手玉5iの間の先手金5hは、5筋上への
        // 移動のみ合法。
        let legal = legal_usi("4l3k/9/9/9/9/9/9/4G4/4K4 b - 1");
        assert!(legal.contains(&"5h5g".to_string()), "{legal:?}");
        assert!(!legal.contains(&"5h4h".to_string()), "{legal:?}");
        // 逆向きの香はピンにならない: 先手玉5eの後ろの金5fは横へ
        // 動ける（後手香5iの利きは盤外向き）。
        let legal = legal_usi("4k4/9/9/9/4K4/4G4/9/9/4l4 b - 1");
        assert!(legal.contains(&"5f4f".to_string()), "{legal:?}");
        // 後手側の香ピンも向きを対称に扱う: 先手香5iと後手玉5aの間の
        // 後手金5bは5筋上への移動のみ合法。
        let legal = legal_usi("4k4/4g4/9/9/9/9/9/9/K3L4 w - 1");
        assert!(legal.contains(&"5b5c".to_string()), "{legal:?}");
        assert!(!legal.contains(&"5b4b".to_string()), "{legal:?}");
    }

    // why: 非王手局面の歩打ちで打ち歩詰め判定が要るのは、相手玉の
    // 正面に打って王手になる場合だけである。判定省略の高速化
    // （ラウンド45段階0）が、詰みでない歩打ち王手まで除外しない
    // ことを固定する。
    #[test]
    fn pawn_drop_check_not_mate_is_legal() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b P 1");
        let legal: Vec<String> = board
            .legal_moves()
            .iter()
            .map(|m| move_to_usi(*m))
            .collect();
        assert!(legal.contains(&"P*5b".to_string()), "{legal:?}");
    }

    // why: 手順が違っても同じ局面は同じハッシュになることが
    // 置換表の前提であり、ハッシュ計算の経路依存ミスを検出する。
    #[test]
    fn hash_matches_for_transposition() {
        let play = |moves: &[&str]| {
            let mut board = Board::from_sfen(STARTPOS_SFEN);
            for u in moves {
                let m = board.parse_usi_move(u);
                board.make_move(m);
            }
            board
        };
        let a = play(&["7g7f", "3c3d", "2g2f"]);
        let b = play(&["2g2f", "3c3d", "7g7f"]);
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.to_sfen(), b.to_sfen());
    }

    // why: is_attacked は王手判定の要であり、駒種ごとの利きの違い
    // （銀と金、桂の跳び、大駒の遮断）を切り分けて確認する。
    #[test]
    fn is_attacked_by_each_piece() {
        let sq = |x: usize, y: usize| y * 9 + x;
        // 先手の銀（5e）: 前・斜め前・斜め後ろに利き、真後ろと横には利かない
        let board = Board::from_sfen("4k4/9/9/9/4S4/9/9/9/4K4 b - 1");
        assert!(board.is_attacked(sq(4, 3), SENTE));
        assert!(board.is_attacked(sq(3, 3), SENTE));
        assert!(board.is_attacked(sq(5, 5), SENTE));
        assert!(!board.is_attacked(sq(4, 5), SENTE));
        assert!(!board.is_attacked(sq(3, 4), SENTE));
        // 後手の銀は向きが逆になる
        let board = Board::from_sfen("4k4/9/9/9/4s4/9/9/9/4K4 b - 1");
        assert!(board.is_attacked(sq(4, 5), -SENTE));
        assert!(!board.is_attacked(sq(4, 3), -SENTE));
        // 桂は前方2・横1にだけ利く
        let board = Board::from_sfen("4k4/9/9/9/4N4/9/9/9/4K4 b - 1");
        assert!(board.is_attacked(sq(3, 2), SENTE));
        assert!(board.is_attacked(sq(5, 2), SENTE));
        assert!(!board.is_attacked(sq(4, 2), SENTE));
        // 金は斜め後ろに利かない
        let board = Board::from_sfen("4k4/9/9/9/4G4/9/9/9/4K4 b - 1");
        assert!(board.is_attacked(sq(4, 5), SENTE));
        assert!(board.is_attacked(sq(3, 4), SENTE));
        assert!(!board.is_attacked(sq(3, 5), SENTE));
        // 飛車は遮る駒の先に利かない（歩自身が利かせる(4,1)は避け、
        // その先の(4,0)で確認する）
        let board = Board::from_sfen("4k4/9/4P4/9/4R4/9/9/9/4K4 b - 1");
        assert!(board.is_attacked(sq(4, 2), SENTE));
        assert!(!board.is_attacked(sq(4, 0), SENTE));
        assert!(board.is_attacked(sq(0, 4), SENTE));
    }

    // why: 金と銀は動ける方向が一部だけ違う。その違いが手生成に
    // 正しく表れることを、行き先の集合で確認する。
    #[test]
    fn gold_and_silver_move_destinations() {
        let dests = |sfen: &str| {
            let mut board = Board::from_sfen(sfen);
            let mut v: Vec<usize> = board
                .legal_moves()
                .iter()
                .filter(|&&m| move_from_sq(m) == 40)
                .map(|&m| move_to_sq(m))
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(
            dests("4k4/9/9/9/4G4/9/9/9/4K4 b - 1"),
            vec![30, 31, 32, 39, 41, 49]
        );
        assert_eq!(
            dests("4k4/9/9/9/4S4/9/9/9/4K4 b - 1"),
            vec![30, 31, 32, 48, 50]
        );
    }

    // why: USI表記の解釈（成り・打ち・駒種）が手の内部表現に
    // 正しく写ることを確認する。
    #[test]
    fn parse_usi_move_variants() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        let m = board.parse_usi_move("7g7f");
        assert!(!move_is_promotion(m));
        assert!(!move_is_drop(m));
        assert_eq!(move_to_usi(m), "7g7f");
        let m = board.parse_usi_move("7g7f+");
        assert!(move_is_promotion(m));
        let board = Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        let m = board.parse_usi_move("G*5b");
        assert!(move_is_drop(m));
        assert_eq!(move_drop_type(m), GOLD);
        assert_eq!(move_to_usi(m), "G*5b");
    }

    // why: 二歩は打ち手生成で除外されなければならない。歩のある
    // 筋への歩打ちが合法手に含まれず、他の筋には打てることを確認する。
    #[test]
    fn pawn_drop_respects_nifu() {
        let mut board = Board::from_sfen("4k4/9/9/4P4/9/9/9/9/4K4 b P 1");
        let moves = board.legal_moves();
        assert!(moves
            .iter()
            .all(|&m| !(move_is_drop(m) && move_drop_type(m) == PAWN && move_to_sq(m) % 9 == 4)));
        assert!(moves
            .iter()
            .any(|&m| move_is_drop(m) && move_drop_type(m) == PAWN && move_to_sq(m) % 9 != 4));
    }

    // why: ヌルムーブは手番側のハッシュを反転させるだけであり、
    // 2回行えば元のハッシュに戻らなければならない。XOR以外の
    // 演算への書き換え（|= など）ではこの復元が壊れる。
    #[test]
    fn null_move_toggles_hash_and_restores() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let h0 = board.hash;
        board.make_null_move();
        assert_ne!(board.hash, h0);
        assert_eq!(board.turn, GOTE);
        board.make_null_move();
        assert_eq!(board.hash, h0);
        assert_eq!(board.turn, SENTE);
        board.unmake_move();
        board.unmake_move();
        assert_eq!(board.hash, h0);
        assert_eq!(board.turn, SENTE);
    }

    // why: 連続王手千日手の判定は「その局面で手番側が王手されて
    // いるか」の履歴に依存するため、着手・取り消し・ヌルムーブで
    // ハッシュ履歴と並行して正しく積み下ろしされることを固定する。
    #[test]
    fn check_history_tracks_in_check() {
        // 後手玉2b、先手飛車2e。後手番で王手されている局面から始める。
        let mut board = Board::from_sfen("9/7k1/9/9/7R1/9/9/9/4K4 w - 1");
        assert_eq!(board.check_history, vec![Some(true)]);
        // △1b玉（王手解除）▲1e飛（王手）△2b玉 ▲2e飛（王手）。
        // 着手直後は未確定（None）で、resolve で確定する。
        for usi in ["2b1b", "2e1e", "1b2b", "1e2e"] {
            let m = board.parse_usi_move(usi);
            board.make_move(m);
            assert_eq!(board.check_history.last(), Some(&None));
            board.resolve_check_history();
        }
        assert_eq!(
            board.check_history,
            vec![Some(true), Some(false), Some(true), Some(false), Some(true)]
        );
        assert_eq!(board.check_history.len(), board.history.len());
        board.unmake_move();
        assert_eq!(
            board.check_history,
            vec![Some(true), Some(false), Some(true), Some(false)]
        );
        // ヌルムーブでは盤面が変わらないため、王手状態は手番の
        // 入れ替わりで決まる（先手玉は王手されていない）。
        board.make_null_move();
        board.resolve_check_history();
        assert_eq!(board.check_history.last(), Some(&Some(false)));
        board.unmake_move();
        assert_eq!(
            board.check_history,
            vec![Some(true), Some(false), Some(true), Some(false)]
        );
    }

    // why: 入玉宣言は条件をすべて満たしたときだけ成立する実戦ルールであり、
    // 点数・枚数・王手・玉位置の各境界を取り違えると誤宣言になるため。
    #[test]
    fn nyugyoku_declaration_conditions() {
        // 先手: 敵陣内の自駒13枚、点数29（大駒4枚=20点＋金9枚）で成立。
        let board = Board::from_sfen("1R2K2R1/1B5B1/GGGGGGGGG/9/9/9/9/9/4k4 b - 1");
        assert!(board.can_declare_nyugyoku());
        // 点数不足（飛車1枚減で24点）では成立しない。
        let board = Board::from_sfen("5K2R1/1B5B1/GGGGGGGGG/9/9/9/9/9/4k4 b - 1");
        assert!(!board.can_declare_nyugyoku());
        // 枚数不足（敵陣内4枚）では持ち駒で点数が足りても成立しない。
        let board = Board::from_sfen("1R2K2R1/1B5B1/9/9/9/9/9/9/4k4 b 2R2B 1");
        assert!(!board.can_declare_nyugyoku());
        // 王手されている間は成立しない（5iの後手飛車が5bの玉を利かせる）。
        let board = Board::from_sfen("1R2K2R1/1B5B1/GGGG1GGGG/9/9/9/9/9/4r3k b - 1");
        assert!(!board.can_declare_nyugyoku());
        // 玉が敵陣の外（4段目）では成立しない。
        let board = Board::from_sfen("1R4R2/1B5B1/GGGGGGGGG/4K4/9/9/9/9/4k4 b - 1");
        assert!(!board.can_declare_nyugyoku());
    }

    // why: 後手の宣言点数は先手より1点低い27点であり、この非対称を
    // 取り違えると後手の宣言可否がずれるため。
    #[test]
    fn nyugyoku_gote_threshold_is_27() {
        // 後手: 敵陣（7〜9段目）内の自駒13枚、点数27（大駒4枚＋金7枚）で成立。
        let board = Board::from_sfen("4K4/9/9/9/9/9/ggggggg2/1b5b1/1r2k2r1 w - 1");
        assert!(board.can_declare_nyugyoku());
        // 26点では成立しない。
        let board = Board::from_sfen("4K4/9/9/9/9/9/gggggg3/1b5b1/1r2k2r1 w - 1");
        assert!(!board.can_declare_nyugyoku());
    }

    // why: 持ち駒の点数（大駒5点）が宣言可否を決める境界があり、
    // 盤上だけ数えると誤判定になるため。
    #[test]
    fn nyugyoku_hand_points_count() {
        // 敵陣内10枚・盤上10点＋持ち駒2R2B=20点で合計30点、成立。
        let board = Board::from_sfen("GGGGGGGGG/G3K4/9/9/9/9/9/9/4k4 b 2R2B 1");
        assert!(board.can_declare_nyugyoku());
        // 持ち駒が小駒だけ（金4枚=4点）では合計14点で不成立。
        let board = Board::from_sfen("GGGGGGGGG/G3K4/9/9/9/9/9/9/4k4 b 4G 1");
        assert!(!board.can_declare_nyugyoku());
    }
}
