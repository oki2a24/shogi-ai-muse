//! NNUE型の学習型評価関数を担当するモジュール（Rust版）。
//!
//! 外部クレートを使わず、標準ライブラリだけで特徴量抽出・推論・
//! 学習（誤差逆伝播）を実装する。設計はPython版 nnue.py と同一で、
//! 重みファイル（JSON）も互換形式とする。
//!
//! - 特徴量: 両玉それぞれの視点から見た「玉との相対位置にある駒」と
//!   持ち駒を疎な特徴とする。相対位置は段の差（17通り）と、玉の筋を
//!   軸に左右を折り畳んだ筋の差（9通り）で表す。
//! - 第1層: 特徴に対応する重み行の合計（アキュムレータ）。視点ごとに
//!   64次元で、2視点分を連結する。
//! - 後段: 128→32→32→1 の小さな全結合層（活性化はReLU）。
//! - 出力: 先手視点の評価値。歩の価値を約100とする物差しに合わせ、
//!   学習時は目標スコアとの二乗誤差（尺度400で割って正規化）を取る。

use crate::board::{hand_index, Board, HAND_TYPES, KING, SENTE};

/// 第1層（アキュムレータ）の視点ごとの次元数の既定値。
///
/// 実際の幅は重みごとに決まる（Network::l1）。新規学習の既定と、
/// 幅を指定しない構築ではこの値を使う。Lv6・Lv7 の重みは 64。
pub const L1: usize = 64;
/// 後段の隠れ層の次元数。
pub const HIDDEN: usize = 32;
/// 評価値の物差し。歩の価値を約100とし、勝率変換の尺度にも使う。
pub const SCORE_SCALE: f64 = 400.0;

const BOARD_FEATURES: usize = 26 * 17 * 9;
/// 1視点分の特徴量数（盤上特徴＋持ち駒特徴）。
pub const INPUT_HALF: usize = BOARD_FEATURES + 32;
/// 特徴量の総数（2視点分）。
pub const INPUT_DIM: usize = INPUT_HALF * 2;
/// 特徴量版v2の1視点分の特徴量数（盤上＋持ち駒76＋手番1）。
///
/// v2は持ち駒枚数の区別上限を物理的最大まで引き上げ、手番特徴を
/// 足したもの（EXP-0044で定義、EXP-0067で再学習）。版は重み
/// ファイルのw1行数（v1=INPUT_DIM、v2=INPUT_DIM_V2）で判定し、
/// 既存レベルの重みと挙動は変えない。
pub const INPUT_HALF_V2: usize = BOARD_FEATURES + 76 + 1;
/// 特徴量版v2の特徴量の総数（2視点分）。
pub const INPUT_DIM_V2: usize = INPUT_HALF_V2 * 2;
const GRAD_CLIP: f64 = 0.05;

/// 量子化尾部でのアキュムレータの量子化スケール（2の冪）。
///
/// コーパス局面での実測ではアキュムレータは ±18 程度に収まる
/// ため、1024 倍で i16 化すると最大でも上限の 6 割弱に収まる
/// （EXP-0020 の測定）。
const Q_ACC_SCALE: f32 = 1024.0;
/// 量子化尾部での第1隠れ層（ReLU後）の量子化スケール（2の冪）。
///
/// 実測の最大は約 242 で、64 倍で i16 化すると最大約 15,500 と
/// 上限の半分程度に収まる（EXP-0020 の測定）。
const Q_H1_SCALE: f32 = 64.0;
/// 量子化尾部での第2隠れ層（ReLU後）の量子化スケール（2の冪）。
///
/// 実測の最大は約 1,052 で、16 倍で i16 化すると最大約 16,800
/// に収まる（EXP-0020 の測定）。
const Q_H2_SCALE: f32 = 16.0;
/// 量子化尾部の再量子化に使う固定小数点の小数ビット数。
///
/// 内積結果（i32）に倍率（i64）を掛けても i64 に収まる範囲で
/// 決める。内積の最悪値は約 5.3e8、倍率は最大でも約 1.3e9
/// （2^36 × 0.02 程度）で、積は約 7e17 と i64 上限の 1 割未満。
const Q_SHIFT: u32 = 36;
/// 再量子化の丸めオフセット（2^(Q_SHIFT-1)）。
///
/// 切り捨てのままだと、ちょうど整数に乗る値が固定小数点の
/// 丸め誤差で1量子下に落ちるため、最寄り丸めにする。
const Q_ROUND: i64 = 1 << (Q_SHIFT - 1);

/// 駒の絶対値から特徴量用の種別番号を引く表。玉（8）は特徴にしない。
const TYPE_INDEX: [i32; 15] = [-1, 0, 1, 2, 3, 4, 5, 6, -1, 7, 8, 9, 10, 11, 12];
/// 持ち駒特徴の個数上限。HAND_TYPESの順（飛・角・金・銀・桂・香・歩）。
const HAND_CAPS: [usize; 7] = [2, 2, 2, 2, 2, 2, 4];
/// 持ち駒特徴の開始位置。HAND_TYPESの順。
const HAND_OFFSETS: [usize; 7] = [0, 2, 4, 6, 8, 10, 12];
/// v2の持ち駒特徴の個数上限（物理的最大）。HAND_TYPESの順。
const HAND_CAPS_V2: [usize; 7] = [2, 2, 4, 4, 4, 4, 18];
/// v2の持ち駒特徴の開始位置。HAND_TYPESの順。
const HAND_OFFSETS_V2: [usize; 7] = [0, 2, 4, 8, 12, 16, 20];
/// v2で片側（自分または相手）の持ち駒特徴の総数。
const HAND_FEATURES_V2: usize = 38;

/// 指定視点での、盤上の駒1枚分の特徴量インデックスを返す。
///
/// king_sq は視点側の玉の位置（回転前の座標）。sq と piece は
/// 回転前の盤面座標と符号付き駒種。
pub fn piece_feature(perspective: i8, king_sq: usize, sq: usize, piece: i8) -> usize {
    piece_feature_in(perspective, king_sq, sq, piece, INPUT_HALF)
}

/// 特徴量版v2での盤上の駒1枚分の特徴量インデックスを返す。
///
/// 盤上特徴の並びはv1と同一で、後手視点の開始位置だけが
/// INPUT_HALF_V2 になる。
pub fn piece_feature_v2(perspective: i8, king_sq: usize, sq: usize, piece: i8) -> usize {
    piece_feature_in(perspective, king_sq, sq, piece, INPUT_HALF_V2)
}

/// 1視点分の特徴量数を指定して盤上特徴のインデックスを返す。
fn piece_feature_in(
    perspective: i8,
    king_sq: usize,
    sq: usize,
    piece: i8,
    input_half: usize,
) -> usize {
    let base = if perspective == SENTE { 0 } else { input_half };
    let (mut kx, mut ky) = ((king_sq % 9) as i32, (king_sq / 9) as i32);
    let (x, y) = ((sq % 9) as i32, (sq / 9) as i32);
    let (px, py, own) = if perspective == SENTE {
        (x, y, piece > 0)
    } else {
        kx = 8 - kx;
        ky = 8 - ky;
        (8 - x, 8 - y, piece < 0)
    };
    let code = TYPE_INDEX[piece.unsigned_abs() as usize] + if own { 0 } else { 13 };
    let rel_y = py - ky + 8;
    let rel_x = (px - kx).abs();
    base + (code as usize * 17 + rel_y as usize) * 9 + rel_x as usize
}

/// 指定視点での、持ち駒の特徴量インデックスを返す。
///
/// order は HAND_TYPES 内の位置、count はその駒の持ち駒数（1以上）。
pub fn hand_feature(perspective: i8, is_enemy: bool, order: usize, count: usize) -> usize {
    let base = if perspective == SENTE { 0 } else { INPUT_HALF };
    let bucket = count.min(HAND_CAPS[order]) - 1;
    base + BOARD_FEATURES + if is_enemy { 16 } else { 0 } + HAND_OFFSETS[order] + bucket
}

/// 特徴量版v2での持ち駒の特徴量インデックスを返す。
///
/// 枚数の区別上限は物理的最大（HAND_CAPS_V2）まで引き上げて
/// あるため、通常の局面では枚数そのものが区別される。
pub fn hand_feature_v2(perspective: i8, is_enemy: bool, order: usize, count: usize) -> usize {
    let base = if perspective == SENTE {
        0
    } else {
        INPUT_HALF_V2
    };
    let bucket = count.min(HAND_CAPS_V2[order]) - 1;
    base + BOARD_FEATURES
        + if is_enemy { HAND_FEATURES_V2 } else { 0 }
        + HAND_OFFSETS_V2[order]
        + bucket
}

/// 特徴量版v2の手番特徴のインデックスを返す。
///
/// この特徴は視点側が手番のときにだけ有効になる。着手のたびに
/// 両視点で有効・無効が入れ替わるため、差分更新では毎手
/// 両視点に1行ずつ現れる。
pub fn stm_feature(perspective: i8) -> usize {
    let base = if perspective == SENTE {
        0
    } else {
        INPUT_HALF_V2
    };
    base + BOARD_FEATURES + HAND_FEATURES_V2 * 2
}

/// 持ち駒枚数がv1の区別上限を超えているかを返す。
///
/// v2固有の持ち駒バケットが使われる局面・更新の判定に使う
/// （発火カウンタ用）。order は HAND_TYPES 内の位置。
pub fn hand_count_over_v1_cap(order: usize, count: usize) -> bool {
    count > HAND_CAPS[order]
}

/// 駒種（符号付き）から HAND_TYPES 内の位置を返す。持ち駒にならない
/// 駒種（玉・成り駒）では None を返す。
pub fn hand_order(piece_type: i8) -> Option<usize> {
    HAND_TYPES.iter().position(|&t| t == piece_type)
}

/// 局面から有効な特徴量のインデックス列を返す。
///
/// 玉を除く盤上の全駒と持ち駒が、先手玉の視点と後手玉の視点の
/// 両方について特徴になる。同じ特徴が複数の駒から生じる場合は
/// その回数だけ列に現れる（アキュムレータでその回数分加算される）。
pub fn extract_features(board: &Board) -> Vec<u32> {
    let mut features = Vec::with_capacity(80);
    for perspective in [SENTE, -SENTE] {
        let king_sq = board.king_square(perspective);
        for (sq, &piece) in board.squares.iter().enumerate() {
            if piece == 0 || piece.abs() == KING {
                continue;
            }
            features.push(piece_feature(perspective, king_sq, sq, piece) as u32);
        }
        for (is_enemy, color) in [(false, perspective), (true, -perspective)] {
            let hand = &board.hands[if color == SENTE { 0 } else { 1 }];
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                let count = hand[hand_index(piece_type) as usize] as usize;
                if count == 0 {
                    continue;
                }
                features.push(hand_feature(perspective, is_enemy, i, count) as u32);
            }
        }
    }
    features
}

/// 特徴量版v2で局面から有効な特徴量のインデックス列を返す。
///
/// 盤上・持ち駒の扱いは extract_features と同じで、持ち駒の
/// 枚数上限が物理的最大まで上がり、手番側の視点に手番特徴が
/// 1つ加わる点だけが違う。
pub fn extract_features_v2(board: &Board) -> Vec<u32> {
    let mut features = Vec::with_capacity(80);
    for perspective in [SENTE, -SENTE] {
        let king_sq = board.king_square(perspective);
        for (sq, &piece) in board.squares.iter().enumerate() {
            if piece == 0 || piece.abs() == KING {
                continue;
            }
            features.push(piece_feature_v2(perspective, king_sq, sq, piece) as u32);
        }
        for (is_enemy, color) in [(false, perspective), (true, -perspective)] {
            let hand = &board.hands[if color == SENTE { 0 } else { 1 }];
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                let count = hand[hand_index(piece_type) as usize] as usize;
                if count == 0 {
                    continue;
                }
                features.push(hand_feature_v2(perspective, is_enemy, i, count) as u32);
            }
        }
        if board.turn == perspective {
            features.push(stm_feature(perspective) as u32);
        }
    }
    features
}

/// 重みの特徴量総数（w1行数）に合わせて特徴量列を返す。
///
/// INPUT_DIM_V2 ならv2、それ以外はv1として抽出する。学習・
/// 評価ツールが初期重みの版に追随するための入口。
pub fn extract_features_for(board: &Board, input_dim: usize) -> Vec<u32> {
    if input_dim == INPUT_DIM_V2 {
        extract_features_v2(board)
    } else {
        extract_features(board)
    }
}

/// v2固有特徴の発火カウンタ（判定前の発火証拠用）。
///
/// stm は手番特徴行の適用回数、hand_over_cap はv1上限超の
/// 持ち駒バケット行の適用回数、forbidden はv1重みに対して
/// v2固有特徴を適用しようとした回数（配線が正しければ常に0）。
/// カウンタはスレッドローカルで、探索は単一スレッドのため
/// 競合はない。増分はv2経路でのみ行い、v1経路の速度には
/// 影響しない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct V2FiringCounters {
    /// 手番特徴行の適用回数。
    pub stm: u64,
    /// v1上限超の持ち駒バケット行の適用回数。
    pub hand_over_cap: u64,
    /// v1重みへのv2固有特徴の適用試行回数（禁止ケース）。
    pub forbidden: u64,
}

thread_local! {
    static V2_COUNTERS: std::cell::Cell<V2FiringCounters> =
        const { std::cell::Cell::new(V2FiringCounters { stm: 0, hand_over_cap: 0, forbidden: 0 }) };
}

/// v2発火カウンタの現在値を返す。
pub fn v2_firing_counters() -> V2FiringCounters {
    V2_COUNTERS.with(|c| c.get())
}

/// v2発火カウンタをゼロに戻す。
pub fn reset_v2_firing_counters() {
    V2_COUNTERS.with(|c| c.set(V2FiringCounters::default()));
}

/// 手番特徴行の適用を数える。v1重みへの適用は禁止ケースとして数える。
pub(crate) fn note_v2_stm_applied(is_v2: bool) {
    V2_COUNTERS.with(|c| {
        let mut v = c.get();
        if is_v2 {
            v.stm += 1;
        } else {
            v.forbidden += 1;
        }
        c.set(v);
    });
}

/// v1上限超の持ち駒バケット行の適用を数える。
/// v1重みへの適用は禁止ケースとして数える。
pub(crate) fn note_v2_hand_over_cap_applied(is_v2: bool) {
    V2_COUNTERS.with(|c| {
        let mut v = c.get();
        if is_v2 {
            v.hand_over_cap += 1;
        } else {
            v.forbidden += 1;
        }
        c.set(v);
    });
}

/// 局面の持ち駒のうち、v1上限超バケットが使われる件数を
/// 1視点分について数える（発火カウンタ用）。
fn hand_over_cap_instances(board: &Board) -> u64 {
    let mut n = 0;
    for hand in &board.hands {
        for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
            let count = hand[hand_index(piece_type) as usize] as usize;
            if hand_count_over_v1_cap(i, count) {
                n += 1;
            }
        }
    }
    n
}

/// splitmix64による決定的な乱数生成器（初期化と学習のシャッフル用）。
pub struct Rng(u64);

impl Rng {
    /// シードを指定して生成器を作る。
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_add(0x9E3779B97F4A7C15))
    }

    /// 次の64ビット乱数を返す。
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    /// [-幅, +幅] の一様乱数を返す。
    pub fn uniform(&mut self, width: f64) -> f64 {
        let unit = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        (unit * 2.0 - 1.0) * width
    }

    /// 0以上n未満の整数を返す。
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// 推論の中間値。学習時の誤差逆伝播に使う。
struct Cache {
    acc: Vec<f64>,
    h1_pre: [f64; HIDDEN],
    h1: [f64; HIDDEN],
    h2_pre: [f64; HIDDEN],
    h2: [f64; HIDDEN],
}

/// NNUE型ネットワークの重みと推論・学習を持つ構造体。
#[derive(Clone)]
pub struct Network {
    /// 第1層（アキュムレータ）の視点ごとの次元数。
    pub l1: usize,
    /// 第1層の重み。特徴量ごとに l1 個の行を持つ。
    pub w1: Vec<Vec<f64>>,
    /// 第1層のバイアス（2視点分を連結、長さ 2*l1）。
    pub b1: Vec<f64>,
    /// 第2層の重み（2*l1→32）。
    pub w2: Vec<Vec<f64>>,
    /// 第2層のバイアス。
    pub b2: [f64; HIDDEN],
    /// 第3層の重み（32→32）。
    pub w3: Vec<[f64; HIDDEN]>,
    /// 第3層のバイアス。
    pub b3: [f64; HIDDEN],
    /// 出力層の重み（32→1）。
    pub w4: [f64; HIDDEN],
    /// 出力層のバイアス。
    pub b4: f64,
}

impl Network {
    /// 固定シードで重みを初期化したネットワークを返す。
    ///
    /// 各層の活性化が極端に小さくならないよう、入力数に応じた
    /// 尺度（一様分布の幅）で初期化する。Python版と幅は同一だが、
    /// 乱数列そのものは一致しない（学習結果は乱数に依存しない範囲で
    /// 同等になる想定）。
    pub fn new(seed: u64) -> Network {
        Self::new_with_l1(seed, L1)
    }

    /// 第1層の幅を指定して、固定シードで重みを初期化した
    /// ネットワークを返す。
    ///
    /// 乱数の消費順序は幅によらず行優先で、幅が既定値の場合は
    /// 従来の new と完全に同じ重みになる。
    pub fn new_with_l1(seed: u64, l1: usize) -> Network {
        let mut rng = Rng::new(seed);
        let w1 = (0..INPUT_DIM)
            .map(|_| {
                let mut row = vec![0.0; l1];
                for v in row.iter_mut() {
                    *v = rng.uniform(0.19);
                }
                row
            })
            .collect();
        let w2 = (0..HIDDEN)
            .map(|_| {
                let mut row = vec![0.0; l1 * 2];
                for v in row.iter_mut() {
                    *v = rng.uniform(0.22);
                }
                row
            })
            .collect();
        let w3 = (0..HIDDEN)
            .map(|_| {
                let mut row = [0.0; HIDDEN];
                for v in row.iter_mut() {
                    *v = rng.uniform(0.43);
                }
                row
            })
            .collect();
        let mut w4 = [0.0; HIDDEN];
        for v in w4.iter_mut() {
            *v = rng.uniform(0.31);
        }
        Network {
            l1,
            w1,
            b1: vec![0.0; l1 * 2],
            w2,
            b2: [0.0; HIDDEN],
            w3,
            b3: [0.0; HIDDEN],
            w4,
            b4: 0.0,
        }
    }

    /// 第1層（アキュムレータ）の視点ごとの次元数を返す。
    pub fn l1(&self) -> usize {
        self.l1
    }

    /// 特徴量の総数（w1の行数）を返す。版の判定に使う。
    pub fn input_dim(&self) -> usize {
        self.w1.len()
    }

    /// 1視点分の特徴量数を返す。
    pub fn input_half(&self) -> usize {
        self.w1.len() / 2
    }

    /// 特徴量版v2かどうかを返す。
    pub fn is_v2(&self) -> bool {
        self.w1.len() == INPUT_DIM_V2
    }

    /// v1の重みを関数保存的にv2へ拡張したネットワークを返す。
    ///
    /// 盤上特徴行は同一位置へ移し、持ち駒は従来上限以下の
    /// バケット行をそのまま、上限超バケットは従来上限行の複製、
    /// 手番特徴行はゼロにする。拡張直後の評価は全局面で元の
    /// ネットワークと完全一致する。既にv2なら複製を返す。
    pub fn expand_to_v2(&self) -> Network {
        if self.is_v2() {
            return self.clone();
        }
        let mut w1 = vec![vec![0.0; self.l1]; INPUT_DIM_V2];
        for perspective in [SENTE, -SENTE] {
            let old_base = if perspective == SENTE { 0 } else { INPUT_HALF };
            let new_base = if perspective == SENTE {
                0
            } else {
                INPUT_HALF_V2
            };
            w1[new_base..new_base + BOARD_FEATURES]
                .clone_from_slice(&self.w1[old_base..old_base + BOARD_FEATURES]);
            for is_enemy in [false, true] {
                for (order, &cap) in HAND_CAPS_V2.iter().enumerate() {
                    for count in 1..=cap {
                        let old = hand_feature(perspective, is_enemy, order, count);
                        let new = hand_feature_v2(perspective, is_enemy, order, count);
                        w1[new] = self.w1[old].clone();
                    }
                }
            }
        }
        Network {
            l1: self.l1,
            w1,
            b1: self.b1.clone(),
            w2: self.w2.clone(),
            b2: self.b2,
            w3: self.w3.clone(),
            b3: self.b3,
            w4: self.w4,
            b4: self.b4,
        }
    }

    /// 特徴量列から先手視点の評価値（実数）を返す。
    pub fn forward(&self, features: &[u32]) -> f64 {
        self.forward_cache(features).0
    }

    /// 推論し、学習に必要な中間値も返す。
    fn forward_cache(&self, features: &[u32]) -> (f64, Cache) {
        let l1 = self.l1;
        let mut acc = self.b1.clone();
        let input_half = self.input_half();
        for &f in features {
            let row = &self.w1[f as usize];
            let half = if (f as usize) < input_half { 0 } else { l1 };
            for j in 0..l1 {
                acc[half + j] += row[j];
            }
        }
        let mut h1_pre = [0.0; HIDDEN];
        let mut h1 = [0.0; HIDDEN];
        for i in 0..HIDDEN {
            let mut sum = self.b2[i];
            for k in 0..l1 * 2 {
                sum += self.w2[i][k] * acc[k];
            }
            h1_pre[i] = sum;
            h1[i] = sum.max(0.0);
        }
        let mut h2_pre = [0.0; HIDDEN];
        let mut h2 = [0.0; HIDDEN];
        for i in 0..HIDDEN {
            let mut sum = self.b3[i];
            for k in 0..HIDDEN {
                sum += self.w3[i][k] * h1[k];
            }
            h2_pre[i] = sum;
            h2[i] = sum.max(0.0);
        }
        let mut out = self.b4;
        for k in 0..HIDDEN {
            out += self.w4[k] * h2[k];
        }
        (
            out,
            Cache {
                acc,
                h1_pre,
                h1,
                h2_pre,
                h2,
            },
        )
    }

    /// サンプル集合に対する平均二乗誤差（尺度400で正規化）を返す。
    ///
    /// サンプルは (特徴量列, 目標スコア) の組で、目標スコアは
    /// 出力と同じ評価値の物差しで与える。
    pub fn mean_loss(&self, samples: &[(Vec<u32>, f64)]) -> f64 {
        if samples.is_empty() {
            return 0.0;
        }
        let total: f64 = samples
            .iter()
            .map(|(features, target)| {
                let diff = (self.forward(features) - target) / SCORE_SCALE;
                diff * diff
            })
            .sum();
        total / samples.len() as f64
    }

    /// サンプル集合を1周し、確率的勾配降下で重みを更新する。
    pub fn train_epoch(&mut self, samples: &[(Vec<u32>, f64)], lr: f64) {
        for (features, target) in samples {
            self.train_sample(features, *target, lr);
        }
    }

    /// 1サンプルについて誤差逆伝播で重みを更新する。
    ///
    /// 出力勾配は ±GRAD_CLIP に切り取り、大きな誤差のサンプルが
    /// 一度に重みを壊して活性化を死なせることを防ぐ。
    pub fn train_sample(&mut self, features: &[u32], target: f64, lr: f64) {
        let (out, _) = self.forward_cache(features);
        let g = (2.0 * (out - target) / (SCORE_SCALE * SCORE_SCALE)).clamp(-GRAD_CLIP, GRAD_CLIP);
        self.train_sample_grad(features, g, lr);
    }

    /// 出力勾配を直接指定して1サンプル分の更新を行う。
    ///
    /// 差分損失（train_delta_pair）のように、目標値ではなく出力への
    /// 勾配そのものを外から与えたい場合に使う。勾配の切り取りは
    /// 呼び出し側の責任とする。
    pub fn train_sample_grad(&mut self, features: &[u32], g: f64, lr: f64) {
        let (_, cache) = self.forward_cache(features);
        let mut d2 = [0.0; HIDDEN];
        for j in 0..HIDDEN {
            if cache.h2_pre[j] > 0.0 {
                d2[j] = g * self.w4[j];
            }
        }
        let mut d1 = [0.0; HIDDEN];
        for i in 0..HIDDEN {
            if cache.h1_pre[i] > 0.0 {
                d1[i] = (0..HIDDEN).map(|j| d2[j] * self.w3[j][i]).sum();
            }
        }
        let l1 = self.l1;
        let mut dx = vec![0.0; l1 * 2];
        for k in 0..l1 * 2 {
            dx[k] = (0..HIDDEN).map(|i| d1[i] * self.w2[i][k]).sum();
        }
        for j in 0..HIDDEN {
            self.w4[j] -= lr * g * cache.h2[j];
        }
        self.b4 -= lr * g;
        for j in 0..HIDDEN {
            for i in 0..HIDDEN {
                self.w3[j][i] -= lr * d2[j] * cache.h1[i];
            }
            self.b3[j] -= lr * d2[j];
        }
        for i in 0..HIDDEN {
            for k in 0..l1 * 2 {
                self.w2[i][k] -= lr * d1[i] * cache.acc[k];
            }
            self.b2[i] -= lr * d1[i];
        }
        for k in 0..l1 * 2 {
            self.b1[k] -= lr * dx[k];
        }
        let input_half = self.input_half();
        for &f in features {
            let half = if (f as usize) < input_half { 0 } else { l1 };
            let row = &mut self.w1[f as usize];
            for j in 0..l1 {
                row[j] -= lr * dx[half + j];
            }
        }
    }

    /// 親子局面ペアについて、評価差が目標差に近づくよう更新する。
    ///
    /// 探索は評価の絶対値だけでなく、1手前後の評価の差（差分）の
    /// 一貫性にも依存する。水準の学習（train_sample）だけでは
    /// 差分の振れが大きいまま残ることが測定で分かったため
    /// （ADR-0011）、親局面と子局面の評価差そのものを損失にする。
    /// 目標差は呼び出し側が与える（train.rs では手作り評価の差）。
    /// 出力勾配は差分誤差から作り、子に +g・親に -g を与える。
    /// weight は水準損失に対する相対的な重み。
    pub fn train_delta_pair(
        &mut self,
        parent: &[u32],
        child: &[u32],
        delta_target: f64,
        weight: f64,
        lr: f64,
    ) {
        let d_pred = self.forward(child) - self.forward(parent);
        let g = (weight * 2.0 * (d_pred - delta_target) / (SCORE_SCALE * SCORE_SCALE))
            .clamp(-GRAD_CLIP, GRAD_CLIP);
        self.train_sample_grad(child, g, lr);
        self.train_sample_grad(parent, -g, lr);
    }

    /// 重みをJSONで保存する（Python版と互換の形式）。
    pub fn save(&self, path: &str) -> std::io::Result<()> {
        fn matrix<T: AsRef<[f64]>>(rows: &[T]) -> String {
            let mut s = String::from("[");
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push('[');
                for (j, v) in row.as_ref().iter().enumerate() {
                    if j > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!("{v:.6}"));
                }
                s.push(']');
            }
            s.push(']');
            s
        }
        fn vector(values: &[f64]) -> String {
            let mut s = String::from("[");
            for (j, v) in values.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push_str(&format!("{v:.6}"));
            }
            s.push(']');
            s
        }
        let text = format!(
            "{{\"w1\":{},\"b1\":{},\"w2\":{},\"b2\":{},\"w3\":{},\"b3\":{},\"w4\":{},\"b4\":{:.6}}}",
            matrix(&self.w1),
            vector(&self.b1),
            matrix(&self.w2),
            vector(&self.b2),
            matrix(&self.w3),
            vector(&self.b3),
            vector(&self.w4),
            self.b4,
        );
        std::fs::write(path, text)
    }

    /// 保存した重みを読み込んだネットワークを返す。
    pub fn load(path: &str) -> Result<Network, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let json = Json::parse(&text)?;
        let get = |key: &str| -> Result<&Json, String> {
            json.get(key)
                .ok_or_else(|| format!("キーがありません: {key}"))
        };
        let matrix = |key: &str| -> Result<Vec<Vec<f64>>, String> { get(key)?.as_matrix() };
        let vector = |key: &str| -> Result<Vec<f64>, String> { get(key)?.as_vector() };
        let w1_raw = matrix("w1")?;
        // 特徴量版はw1行数で判定する（v1=INPUT_DIM、v2=INPUT_DIM_V2）。
        if (w1_raw.len() != INPUT_DIM && w1_raw.len() != INPUT_DIM_V2) || w1_raw.is_empty() {
            return Err("w1の形状が想定と違います".to_string());
        }
        // 第1層の幅は重みファイルから決まる（行の長さ）。既存の
        // 重みはすべて 64 で、幅を広げた重みも同じ形式で読める。
        let l1 = w1_raw[0].len();
        if l1 == 0 || w1_raw.iter().any(|r| r.len() != l1) {
            return Err("w1の形状が想定と違います".to_string());
        }
        let w1: Vec<Vec<f64>> = w1_raw;
        let b1_vec = vector("b1")?;
        let w2_raw = matrix("w2")?;
        let w3_raw = matrix("w3")?;
        if b1_vec.len() != l1 * 2
            || w2_raw.len() != HIDDEN
            || w2_raw.iter().any(|r| r.len() != l1 * 2)
            || w3_raw.len() != HIDDEN
            || w3_raw.iter().any(|r| r.len() != HIDDEN)
        {
            return Err("重みの形状が想定と違います".to_string());
        }
        let w2: Vec<Vec<f64>> = w2_raw;
        let w3: Vec<[f64; HIDDEN]> = w3_raw
            .into_iter()
            .map(|r| {
                let mut row = [0.0; HIDDEN];
                row.copy_from_slice(&r);
                row
            })
            .collect();
        let b2_vec = vector("b2")?;
        let b3_vec = vector("b3")?;
        let w4_vec = vector("w4")?;
        if b2_vec.len() != HIDDEN || b3_vec.len() != HIDDEN || w4_vec.len() != HIDDEN {
            return Err("重みの形状が想定と違います".to_string());
        }
        let b1 = b1_vec;
        let mut b2 = [0.0; HIDDEN];
        b2.copy_from_slice(&b2_vec);
        let mut b3 = [0.0; HIDDEN];
        b3.copy_from_slice(&b3_vec);
        let mut w4 = [0.0; HIDDEN];
        w4.copy_from_slice(&w4_vec);
        let b4 = get("b4")?.as_number()?;
        Ok(Network {
            l1,
            w1,
            b1,
            w2,
            b2,
            w3,
            b3,
            w4,
            b4,
        })
    }
}

/// 推論専用のネットワーク（f32版）。探索中の高速な評価に使う。
///
/// 学習は f64 の Network で行い、読み込み時にこちらへ変換する。
/// 第1層はアキュムレータとして差分更新できるため、着手・取り消しに
/// 伴う再計算を「動いた駒の特徴だけ」に抑えられる。
pub struct InferenceNet {
    /// 第1層（アキュムレータ）の視点ごとの次元数。
    l1: usize,
    /// 1視点分の特徴量数。特徴量版（v1/v2）はこれで決まる。
    input_half: usize,
    /// 第1層の重み（特徴量×l1 を1本に平坦化したもの）。
    /// 行ごとの Vec にすると内積のたびに間接参照が増えて
    /// 探索が大きく遅くなるため、推論側は連続メモリに保つ。
    w1: Vec<f32>,
    b1: Vec<f32>,
    /// 第2層の重み（HIDDEN×2*l1 を1本に平坦化したもの）。
    w2: Vec<f32>,
    b2: [f32; HIDDEN],
    w3: Vec<[f32; HIDDEN]>,
    b3: [f32; HIDDEN],
    w4: [f32; HIDDEN],
    b4: f32,
    /// 第1層の重みを量子化したもの（Q_ACC_SCALE 倍して丸め、
    /// i16 へ飽和クランプしたもの）。整数アキュムレータ
    /// （accumulate_q 系）が使う。採用済み重みの量子化値は
    /// 最大でも約 4,363（Lv7）で i16 範囲に十分収まるため、
    /// 格納幅を i32 から半分にして重み表へのランダムアクセス
    /// のメモリ交通量を減らす（EXP-0040）。アキュムレータ
    /// 自体は i32 のままで、演算結果は従来とビット一致する。
    w1_q: Vec<i16>,
    /// 第1層のバイアスを量子化したもの。
    b1_q: Vec<i32>,
    /// 量子化した尾部（有効化した場合のみ）。forward_acc が
    /// こちらを使う。有効化しなければ従来の f32 計算のまま。
    tail: Option<QuantTail>,
}

impl InferenceNet {
    /// 学習用ネットワーク（f64）から推論用（f32）へ変換する。
    pub fn from_network(net: &Network) -> InferenceNet {
        fn cast_flat(rows: &[Vec<f64>]) -> Vec<f32> {
            rows.iter()
                .flat_map(|row| row.iter().map(|v| *v as f32))
                .collect()
        }
        fn cast_vec(values: &[f64]) -> Vec<f32> {
            values.iter().map(|v| *v as f32).collect()
        }
        fn cast_arr_rows<const N: usize>(rows: &[[f64; N]]) -> Vec<[f32; N]> {
            rows.iter()
                .map(|row| {
                    let mut out = [0.0f32; N];
                    for (i, v) in row.iter().enumerate() {
                        out[i] = *v as f32;
                    }
                    out
                })
                .collect()
        }
        fn cast_arr<const N: usize>(values: &[f64; N]) -> [f32; N] {
            let mut out = [0.0f32; N];
            for (i, v) in values.iter().enumerate() {
                out[i] = *v as f32;
            }
            out
        }
        let w1 = cast_flat(&net.w1);
        let b1 = cast_vec(&net.b1);
        let w1_q = w1.iter().map(|v| quantize_w1_to_i16(*v)).collect();
        let b1_q = b1
            .iter()
            .map(|v| (v * Q_ACC_SCALE).round() as i32)
            .collect();
        InferenceNet {
            l1: net.l1,
            input_half: net.input_half(),
            w1,
            b1,
            w1_q,
            b1_q,
            w2: cast_flat(&net.w2),
            b2: cast_arr(&net.b2),
            w3: cast_arr_rows(&net.w3),
            b3: cast_arr(&net.b3),
            w4: cast_arr(&net.w4),
            b4: net.b4 as f32,
            tail: None,
        }
    }

    /// 第1層（アキュムレータ）の視点ごとの次元数を返す。
    pub fn l1(&self) -> usize {
        self.l1
    }

    /// 特徴量版v2かどうかを返す。
    pub fn is_v2(&self) -> bool {
        self.input_half == INPUT_HALF_V2
    }

    /// 全計算でのv2固有特徴の適用を発火カウンタへ数える。
    ///
    /// perspectives は数える視点数（全計算は2、refreshは1）。
    /// 手番特徴は手番側の視点にだけ現れるため、数える視点に
    /// 手番側が含まれる場合に stm_perspectives で渡す。
    fn note_full_compute_v2(&self, board: &Board, perspectives: u64, stm_perspectives: u64) {
        if !self.is_v2() {
            return;
        }
        for _ in 0..stm_perspectives {
            note_v2_stm_applied(true);
        }
        for _ in 0..hand_over_cap_instances(board) * perspectives {
            note_v2_hand_over_cap_applied(true);
        }
    }

    /// 量子化した尾部を有効化する。
    ///
    /// 以後、forward_acc は尾部（128→32→32→1）を整数演算で
    /// 計算する。アキュムレータは EXP-0026 以降、探索側が整数
    /// （i32、Q_ACC_SCALE 単位）で維持し、forward_acc_q から
    /// 入るのが主経路。forward_acc（f32 入口）は計測用の
    /// 互換として残す。
    pub fn enable_quantized_tail(&mut self) {
        let tail = QuantTail::from_net(self);
        self.tail = Some(tail);
    }

    /// 局面のアキュムレータをゼロから計算する。
    pub fn accumulate(&self, board: &Board) -> Vec<f32> {
        self.note_full_compute_v2(board, 2, 1);
        let mut acc = self.b1.clone();
        for f in extract_features_for(board, self.input_half * 2) {
            self.acc_add(&mut acc, f as usize, 1.0);
        }
        acc
    }

    /// 指定視点の半分だけを局面から計算し直す（玉が動いたとき用）。
    pub fn refresh_half(&self, board: &Board, perspective: i8) -> Vec<f32> {
        let l1 = self.l1;
        let mut half = vec![0.0f32; l1];
        for j in 0..l1 {
            half[j] = self.b1[if perspective == SENTE { j } else { l1 + j }];
        }
        let king_sq = board.king_square(perspective);
        for (sq, &piece) in board.squares.iter().enumerate() {
            if piece == 0 || piece.abs() == KING {
                continue;
            }
            let f = if self.is_v2() {
                piece_feature_v2(perspective, king_sq, sq, piece)
            } else {
                piece_feature(perspective, king_sq, sq, piece)
            };
            let row = &self.w1[f * l1..(f + 1) * l1];
            for j in 0..l1 {
                half[j] += row[j];
            }
        }
        for (is_enemy, color) in [(false, perspective), (true, -perspective)] {
            let hand = &board.hands[if color == SENTE { 0 } else { 1 }];
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                let count = hand[hand_index(piece_type) as usize] as usize;
                if count == 0 {
                    continue;
                }
                let f = if self.is_v2() {
                    hand_feature_v2(perspective, is_enemy, i, count)
                } else {
                    hand_feature(perspective, is_enemy, i, count)
                };
                let row = &self.w1[f * l1..(f + 1) * l1];
                for j in 0..l1 {
                    half[j] += row[j];
                }
            }
        }
        if self.is_v2() && board.turn == perspective {
            let f = stm_feature(perspective);
            let row = &self.w1[f * l1..(f + 1) * l1];
            for j in 0..l1 {
                half[j] += row[j];
            }
        }
        self.note_full_compute_v2(board, 1, u64::from(board.turn == perspective));
        half
    }

    /// 局面の整数アキュムレータをゼロから計算する。
    ///
    /// 値は Q_ACC_SCALE 倍の量子化単位で持つ。重みを先に丸めて
    /// から足すため、小数で足してから丸める accumulate とは
    /// 丸め誤差の分だけずれる（評価への影響は EXP-0026 で測定）。
    pub fn accumulate_q(&self, board: &Board) -> Vec<i32> {
        self.note_full_compute_v2(board, 2, 1);
        let mut acc = self.b1_q.clone();
        for f in extract_features_for(board, self.input_half * 2) {
            self.acc_add_q(&mut acc, f as usize, 1);
        }
        acc
    }

    /// 指定視点の半分だけを整数で計算し直す（玉が動いたとき用）。
    pub fn refresh_half_q(&self, board: &Board, perspective: i8) -> Vec<i32> {
        let l1 = self.l1;
        let mut half = vec![0i32; l1];
        let b1_offset = if perspective == SENTE { 0 } else { l1 };
        half.copy_from_slice(&self.b1_q[b1_offset..b1_offset + l1]);
        // 行ごとに適用する。更新が数十件ある再計算では、1パス
        // 融合（acc_apply_rows_q）より行単位の連続アクセスの
        // 方が速いことを実測で確認した（ラウンド30）。
        let king_sq = board.king_square(perspective);
        for (sq, &piece) in board.squares.iter().enumerate() {
            if piece == 0 || piece.abs() == KING {
                continue;
            }
            let f = if self.is_v2() {
                piece_feature_v2(perspective, king_sq, sq, piece)
            } else {
                piece_feature(perspective, king_sq, sq, piece)
            };
            let row = &self.w1_q[f * l1..(f + 1) * l1];
            acc_add_row_q(&mut half, row, 1);
        }
        for (is_enemy, color) in [(false, perspective), (true, -perspective)] {
            let hand = &board.hands[if color == SENTE { 0 } else { 1 }];
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                let count = hand[hand_index(piece_type) as usize] as usize;
                if count == 0 {
                    continue;
                }
                let f = if self.is_v2() {
                    hand_feature_v2(perspective, is_enemy, i, count)
                } else {
                    hand_feature(perspective, is_enemy, i, count)
                };
                let row = &self.w1_q[f * l1..(f + 1) * l1];
                acc_add_row_q(&mut half, row, 1);
            }
        }
        if self.is_v2() && board.turn == perspective {
            let f = stm_feature(perspective);
            let row = &self.w1_q[f * l1..(f + 1) * l1];
            acc_add_row_q(&mut half, row, 1);
        }
        self.note_full_compute_v2(board, 1, u64::from(board.turn == perspective));
        half
    }

    /// 整数アキュムレータへ特徴量の重み行を加える（sign=-1で引く）。
    pub fn acc_add_q(&self, acc: &mut [i32], feature: usize, sign: i32) {
        let l1 = self.l1;
        let row = &self.w1_q[feature * l1..(feature + 1) * l1];
        let half = if feature < self.input_half { 0 } else { l1 };
        acc_add_row_q(&mut acc[half..half + l1], row, sign);
    }

    /// 整数アキュムレータの片方の半分へ、複数の特徴行の加減を
    /// 1パスで適用する。
    ///
    /// updates は (特徴量, 符号) の列で、すべて half_offset が
    /// 指す半分に属すること。1手分の更新をまとめることで、
    /// アキュムレータの読み書きが更新行数分から1回に減る。
    /// 整数加減算のみで、逐次適用とビット単位で一致する。
    pub fn acc_apply_q(&self, acc: &mut [i32], half_offset: usize, updates: &[(usize, i32)]) {
        if updates.is_empty() {
            return;
        }
        let l1 = self.l1;
        acc_apply_rows_q(
            &self.w1_q,
            l1,
            &mut acc[half_offset..half_offset + l1],
            updates,
        );
    }

    /// 指定した特徴行をキャッシュへ先読みする。
    ///
    /// 探索の差分更新では、重み行は大きな表からランダムに
    /// 引かれるため、適用時にメモリ待ちになりやすい。更新列が
    /// 確定した時点で先読みしておくと待ちを隠せる。ヒント命令
    /// のみで、計算結果には影響しない。
    pub fn prefetch_acc_rows(&self, updates: &[(usize, i32)]) {
        #[cfg(target_arch = "x86_64")]
        {
            use std::arch::x86_64::{_mm_prefetch, _MM_HINT_T0};
            let l1 = self.l1;
            for &(f, _) in updates {
                let row = self.w1_q.as_ptr().wrapping_add(f * l1);
                // Safety: 先読みはヒント命令であり、アドレスの
                // 有効性によらずメモリ安全性へ影響しない。
                unsafe {
                    _mm_prefetch::<_MM_HINT_T0>(row as *const i8);
                    _mm_prefetch::<_MM_HINT_T0>(row.wrapping_add(l1 / 2) as *const i8);
                }
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = updates;
        }
    }

    /// 整数アキュムレータから後段を計算し、先手視点の評価値を返す。
    ///
    /// 量子化した尾部が有効なら、入口の変換は i16 へのクランプ
    /// だけになる。尾部が無効（f32 推論の計測経路）なら逆量子化
    /// して従来の計算に渡す。
    pub fn forward_acc_q(&self, acc_q: &[i32]) -> f32 {
        if let Some(tail) = &self.tail {
            return tail.forward_q(acc_q);
        }
        let acc: Vec<f32> = acc_q.iter().map(|v| *v as f32 / Q_ACC_SCALE).collect();
        self.forward_acc(&acc)
    }

    /// アキュムレータへ特徴量の重み行を加える（sign=-1.0で引く）。
    pub fn acc_add(&self, acc: &mut [f32], feature: usize, sign: f32) {
        let l1 = self.l1;
        let row = &self.w1[feature * l1..(feature + 1) * l1];
        let half = if feature < self.input_half { 0 } else { l1 };
        for (dst, v) in acc[half..half + l1].iter_mut().zip(row.iter()) {
            *dst += sign * v;
        }
    }

    /// アキュムレータから後段を計算し、先手視点の評価値を返す。
    ///
    /// 量子化した尾部が有効化されていれば整数演算で計算する。
    pub fn forward_acc(&self, acc: &[f32]) -> f32 {
        if let Some(tail) = &self.tail {
            return tail.forward(acc);
        }
        let width = self.l1 * 2;
        let mut h1 = [0.0f32; HIDDEN];
        for i in 0..HIDDEN {
            let mut sum = self.b2[i];
            let row = &self.w2[i * width..(i + 1) * width];
            for k in 0..width {
                sum += row[k] * acc[k];
            }
            h1[i] = sum.max(0.0);
        }
        let mut out = self.b4;
        for i in 0..HIDDEN {
            let mut sum = self.b3[i];
            for k in 0..HIDDEN {
                sum += self.w3[i][k] * h1[k];
            }
            out += self.w4[i] * sum.max(0.0);
        }
        out
    }
}

/// 量子化した尾部（128→32→32→1 の整数演算版）。
///
/// 重みは i8、活性化は i16 で持ち、内積は i32 に蓄積する。
/// スケールは、重みについては層ごとの最大絶対値から変換時に
/// 決め（127 を最大絶対値に割り当てる）、活性化については
/// コーパス局面での実測範囲から決めた 2 の冪（Q_ACC_SCALE 等）
/// を使う。範囲を超える値は飽和クランプで i16 に収める
/// （ReLU の発散への対処。EXP-0020 の設計）。
struct QuantTail {
    /// 第2層の重み（i8、HIDDEN×2*l1 を1本に平坦化したもの）。
    w2: Vec<i8>,
    /// 第2層の重みの転置ペアインターリーブ配置（融合カーネル用）。
    ///
    /// 入力ペア p（入力 2p と 2p+1）×出力 j の順に、重みのペア
    /// (W[j][2p], W[j][2p+1]) が並ぶ。内容は w2 の並べ替えだけで、
    /// 値は変えていない。
    w2t: Vec<i8>,
    /// 第2層のバイアス（アキュムレータと重みのスケール込み、i32）。
    b2: [i32; HIDDEN],
    /// 第3層の重み（i8、32→32）。
    w3: Vec<[i8; HIDDEN]>,
    /// 第3層の重みの転置ペアインターリーブ配置（融合カーネル用）。
    /// レイアウトは w2t と同じ規則。
    w3t: Vec<i8>,
    /// 第3層のバイアス（第1隠れ層と重みのスケール込み、i32）。
    b3: [i32; HIDDEN],
    /// 出力層の重み（i8、32→1）。
    w4: [i8; HIDDEN],
    /// 出力層のバイアス（量子化せず f32 のまま）。
    b4: f32,
    /// 第2層の内積結果を第1隠れ層の量子化単位へ戻す固定小数点
    /// の倍率（2^Q_SHIFT 倍した整数）。
    mult_h1: i64,
    /// 第3層の内積結果を第2隠れ層の量子化単位へ戻す固定小数点
    /// の倍率（2^Q_SHIFT 倍した整数）。
    mult_h2: i64,
    /// 出力層の内積結果を評価値の単位へ戻す倍率。
    out_scale: f32,
}

impl QuantTail {
    /// 推論用ネットワーク（f32）の尾部を量子化して作る。
    fn from_net(net: &InferenceNet) -> QuantTail {
        fn scale_of<'a>(rows: impl Iterator<Item = &'a [f32]>) -> f32 {
            let max_abs = rows
                .flat_map(|r| r.iter())
                .map(|v| v.abs())
                .fold(0.0f32, |a, b| a.max(b));
            if max_abs > 0.0 {
                127.0 / max_abs
            } else {
                1.0
            }
        }
        fn quantize_arr_rows<const N: usize>(rows: &[[f32; N]], scale: f32) -> Vec<[i8; N]> {
            rows.iter()
                .map(|row| {
                    let mut out = [0i8; N];
                    for (i, v) in row.iter().enumerate() {
                        out[i] = (v * scale).round().clamp(-127.0, 127.0) as i8;
                    }
                    out
                })
                .collect()
        }
        fn quantize_bias(values: &[f32; HIDDEN], scale: f32) -> [i32; HIDDEN] {
            let mut out = [0i32; HIDDEN];
            for (i, v) in values.iter().enumerate() {
                out[i] = (v * scale).round().clamp(-2.0e9, 2.0e9) as i32;
            }
            out
        }
        let s_w2 = scale_of(std::iter::once(net.w2.as_slice()));
        let s_w3 = scale_of(net.w3.iter().map(|r| r.as_slice()));
        let s_w4 = scale_of(std::iter::once(net.w4.as_slice()));
        let w4_q: Vec<i8> = net
            .w4
            .iter()
            .map(|v| (v * s_w4).round().clamp(-127.0, 127.0) as i8)
            .collect();
        let mut w4 = [0i8; HIDDEN];
        w4.copy_from_slice(&w4_q);
        let w2_q: Vec<i8> = net
            .w2
            .iter()
            .map(|v| (v * s_w2).round().clamp(-127.0, 127.0) as i8)
            .collect();
        let w3_q = quantize_arr_rows(&net.w3, s_w3);
        // 融合カーネル用に、重みを「入力ペア×出力」の転置ペア
        // インターリーブ配置へ並べ替える。並べ替えのみで値は
        // 変えないため、計算結果はビット単位で従来と一致する。
        let width = net.l1 * 2;
        let mut w2t = vec![0i8; width * HIDDEN];
        for p in 0..width / 2 {
            for j in 0..HIDDEN {
                let dst = (p * HIDDEN + j) * 2;
                w2t[dst] = w2_q[j * width + 2 * p];
                w2t[dst + 1] = w2_q[j * width + 2 * p + 1];
            }
        }
        let mut w3t = vec![0i8; HIDDEN * HIDDEN];
        for p in 0..HIDDEN / 2 {
            for (j, row) in w3_q.iter().enumerate() {
                let dst = (p * HIDDEN + j) * 2;
                w3t[dst] = row[2 * p];
                w3t[dst + 1] = row[2 * p + 1];
            }
        }
        QuantTail {
            w2: w2_q,
            w2t,
            b2: quantize_bias(&net.b2, Q_ACC_SCALE * s_w2),
            w3: w3_q,
            w3t,
            b3: quantize_bias(&net.b3, Q_H1_SCALE * s_w3),
            w4,
            b4: net.b4,
            mult_h1: (Q_H1_SCALE / (Q_ACC_SCALE * s_w2) * (1u64 << Q_SHIFT) as f32).round() as i64,
            mult_h2: (Q_H2_SCALE / (Q_H1_SCALE * s_w3) * (1u64 << Q_SHIFT) as f32).round() as i64,
            out_scale: 1.0 / (Q_H2_SCALE * s_w4),
        }
    }

    /// アキュムレータ（f32）から尾部を整数演算で計算し、
    /// 先手視点の評価値を返す。
    ///
    /// 層間の再量子化は、倍率が正のため ReLU と可換であることを
    /// 使って「内積→固定小数点で戻す→0〜i16上限でクランプ」の
    /// 順で行う。内積のループは分岐のない単純な形に保ち、
    /// コンパイラの自動ベクトル化が効くようにする。
    /// 丸めに f32 の round() を使わないのは、SSE2 基線では
    /// ソフトウェア処理に落ちて遅いためで、符号付き 0.5 加算と
    /// 切り捨て変換（cvtt 相当）で代替する。
    fn forward(&self, acc: &[f32]) -> f32 {
        let width = acc.len();
        // 量子化したアキュムレータはノードごとの一時値なので、
        // ヒープ確保を避けてスタック上の固定バッファを使う
        // （幅が収まらない場合だけ確保する）。バッファは現在の
        // 最大幅（第1層512＝入力1,024）まで収まる大きさにする。
        let mut aq_buf = [0i16; 1024];
        let mut aq_vec: Vec<i16> = Vec::new();
        let aq: &[i16] = if width <= aq_buf.len() {
            for k in 0..width {
                let v = acc[k] * Q_ACC_SCALE;
                let rounded = v + if v >= 0.0 { 0.5 } else { -0.5 };
                aq_buf[k] = rounded.clamp(-32768.0, 32767.0) as i16;
            }
            &aq_buf[..width]
        } else {
            aq_vec.resize(width, 0);
            for k in 0..width {
                let v = acc[k] * Q_ACC_SCALE;
                let rounded = v + if v >= 0.0 { 0.5 } else { -0.5 };
                aq_vec[k] = rounded.clamp(-32768.0, 32767.0) as i16;
            }
            &aq_vec[..]
        };
        self.forward_aq(aq)
    }

    /// 整数アキュムレータ（Q_ACC_SCALE 単位）から計算する。
    ///
    /// 入口の変換は i16 範囲へのクランプだけで済む。丸めは
    /// アキュムレータ側で既に行われている。
    fn forward_q(&self, acc_q: &[i32]) -> f32 {
        let width = acc_q.len();
        let mut aq_buf = [0i16; 1024];
        let mut aq_vec: Vec<i16> = Vec::new();
        let aq: &[i16] = if width <= aq_buf.len() {
            clamp_i32_to_i16(acc_q, &mut aq_buf[..width]);
            &aq_buf[..width]
        } else {
            aq_vec.resize(width, 0);
            clamp_i32_to_i16(acc_q, &mut aq_vec);
            &aq_vec[..]
        };
        self.forward_aq(aq)
    }

    /// 量子化済みのアキュムレータ（i16）から尾部を計算する。
    ///
    /// AVX2 が使えて入力長が偶数なら融合カーネル、それ以外は
    /// 従来経路（forward_aq_scalar）で計算する。どちらの経路も
    /// 整数演算だけで、結果はビット単位で一致する。
    fn forward_aq(&self, aq: &[i16]) -> f32 {
        #[cfg(target_arch = "x86_64")]
        {
            if avx2_available() && aq.len().is_multiple_of(2) {
                return unsafe { self.forward_aq_fused(aq) };
            }
        }
        self.forward_aq_scalar(aq)
    }

    /// 尾部を融合カーネル（AVX2）で計算する。
    ///
    /// 第2層・第3層とも、出力32本をレジスタ内アキュムレータに
    /// 保持したまま入力ペアを走査するため、行ごとの内積呼び
    /// 出しと水平リダクションが不要になる。
    ///
    /// # Safety
    /// 呼び出し側は AVX2 が使えることと、入力長が偶数である
    /// ことを確認すること。
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn forward_aq_fused(&self, aq: &[i16]) -> f32 {
        let mut h1 = [0i16; HIDDEN];
        fused_layer32_avx2(&self.w2t, &self.b2, aq, self.mult_h1, &mut h1);
        let mut h2 = [0i16; HIDDEN];
        fused_layer32_avx2(&self.w3t, &self.b3, &h1, self.mult_h2, &mut h2);
        let sum = dot_i8_i16_avx2(&self.w4, &h2);
        self.b4 + sum as f32 * self.out_scale
    }

    /// 量子化済みのアキュムレータ（i16）から尾部を計算する
    /// （従来経路）。
    fn forward_aq_scalar(&self, aq: &[i16]) -> f32 {
        let width = aq.len();
        let mut h1 = [0i16; HIDDEN];
        if avx2_available() {
            for i in 0..HIDDEN {
                let row = &self.w2[i * width..(i + 1) * width];
                let sum = self.b2[i] + dot_i8_i16_fast(row, aq);
                h1[i] = requant_i16(sum, self.mult_h1);
            }
        } else {
            // AVX2 がない環境向け：4行まとめて処理し、活性化の
            // 読み込みを共有して命令レベルの並列性を引き出す。
            for quad in 0..HIDDEN / 4 {
                let i = quad * 4;
                let row0 = &self.w2[i * width..(i + 1) * width];
                let row1 = &self.w2[(i + 1) * width..(i + 2) * width];
                let row2 = &self.w2[(i + 2) * width..(i + 3) * width];
                let row3 = &self.w2[(i + 3) * width..(i + 4) * width];
                let mut sum0 = self.b2[i];
                let mut sum1 = self.b2[i + 1];
                let mut sum2 = self.b2[i + 2];
                let mut sum3 = self.b2[i + 3];
                for k in 0..width {
                    let a = aq[k] as i32;
                    sum0 += row0[k] as i32 * a;
                    sum1 += row1[k] as i32 * a;
                    sum2 += row2[k] as i32 * a;
                    sum3 += row3[k] as i32 * a;
                }
                for (j, sum) in [sum0, sum1, sum2, sum3].iter().enumerate() {
                    h1[i + j] = requant_i16(*sum, self.mult_h1);
                }
            }
        }
        let mut h2 = [0i16; HIDDEN];
        for i in 0..HIDDEN {
            let sum = self.b3[i] + dot_i8_i16_fast(&self.w3[i], &h1);
            h2[i] = requant_i16(sum, self.mult_h2);
        }
        let sum = dot_i8_i16_fast(&self.w4, &h2);
        self.b4 + sum as f32 * self.out_scale
    }
}

/// 第1層の重み1要素を量子化して i16 へ格納する。
///
/// Q_ACC_SCALE 倍して丸める従来の量子化に、i16 範囲への飽和
/// クランプを加えたもの。範囲内では従来の i32 量子化と完全に
/// 同じ値になり、範囲外の重みでも巻き戻らず飽和する。
fn quantize_w1_to_i16(v: f32) -> i16 {
    (v * Q_ACC_SCALE).round().clamp(-32768.0, 32767.0) as i16
}

/// アキュムレータの1行分へ重み行を加える（sign=-1で引く）。
///
/// 重み行は i16 格納で、加算時に i32 へ符号拡張する。整数の
/// 加減算だけなので、ベクトル化しても結果はビット単位で
/// 一致する。sign が ±1 以外の場合はスカラ経路で処理する
/// （呼び出し側は ±1 しか渡さない）。
fn acc_add_row_q(dst: &mut [i32], row: &[i16], sign: i32) {
    #[cfg(target_arch = "x86_64")]
    {
        if (sign == 1 || sign == -1) && avx2_available() {
            unsafe { acc_add_row_q_avx2(dst, row, sign) };
            return;
        }
    }
    acc_add_row_q_scalar(dst, row, sign);
}

/// アキュムレータの1行分へ重み行を加える（スカラ経路）。
fn acc_add_row_q_scalar(dst: &mut [i32], row: &[i16], sign: i32) {
    for (d, &v) in dst.iter_mut().zip(row.iter()) {
        *d += sign * v as i32;
    }
}

/// アキュムレータの1行分へ重み行を加える（AVX2 経路）。
///
/// i16 行を16要素ずつ読み、pmovsxwd で i32 へ符号拡張して
/// 加減算する。余りは8要素単位＋スカラで処理する。
///
/// # Safety
/// 呼び出し側は AVX2 が使えることを実行時検出で確認し、
/// sign が ±1 であること、row の長さが dst 以上であること。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn acc_add_row_q_avx2(dst: &mut [i32], row: &[i16], sign: i32) {
    use std::arch::x86_64::*;
    let n = dst.len();
    let mut k = 0;
    while k + 16 <= n {
        let v = _mm256_loadu_si256(row.as_ptr().add(k) as *const __m256i);
        let lo = _mm256_cvtepi16_epi32(_mm256_castsi256_si128(v));
        let hi = _mm256_cvtepi16_epi32(_mm256_extracti128_si256(v, 1));
        let d0 = _mm256_loadu_si256(dst.as_ptr().add(k) as *const __m256i);
        let d1 = _mm256_loadu_si256(dst.as_ptr().add(k + 8) as *const __m256i);
        let (r0, r1) = if sign == 1 {
            (_mm256_add_epi32(d0, lo), _mm256_add_epi32(d1, hi))
        } else {
            (_mm256_sub_epi32(d0, lo), _mm256_sub_epi32(d1, hi))
        };
        _mm256_storeu_si256(dst.as_mut_ptr().add(k) as *mut __m256i, r0);
        _mm256_storeu_si256(dst.as_mut_ptr().add(k + 8) as *mut __m256i, r1);
        k += 16;
    }
    if k + 8 <= n {
        let v = _mm_loadu_si128(row.as_ptr().add(k) as *const __m128i);
        let w = _mm256_cvtepi16_epi32(v);
        let d = _mm256_loadu_si256(dst.as_ptr().add(k) as *const __m256i);
        let r = if sign == 1 {
            _mm256_add_epi32(d, w)
        } else {
            _mm256_sub_epi32(d, w)
        };
        _mm256_storeu_si256(dst.as_mut_ptr().add(k) as *mut __m256i, r);
        k += 8;
    }
    while k < n {
        dst[k] += sign * row[k] as i32;
        k += 1;
    }
}

/// 複数の重み行の加減をアキュムレータの半分へ1パスで適用する。
///
/// 要素ごとに全更新行の寄与を合計してから加える。整数加減算
/// のみで、部分和は全項の絶対値和以下に収まるため、行ごとの
/// 逐次適用とビット単位で一致する。符号が ±1 以外の更新を
/// 含む場合はスカラ経路で処理する。
fn acc_apply_rows_q(w1_q: &[i16], l1: usize, dst: &mut [i32], updates: &[(usize, i32)]) {
    #[cfg(target_arch = "x86_64")]
    {
        if avx2_available() && updates.iter().all(|&(_, s)| s == 1 || s == -1) {
            unsafe { acc_apply_rows_q_avx2(w1_q, l1, dst, updates) };
            return;
        }
    }
    for (j, d) in dst.iter_mut().enumerate() {
        let mut delta = 0i32;
        for &(f, sign) in updates {
            delta += sign * w1_q[f * l1 + j] as i32;
        }
        *d += delta;
    }
}

/// 複数の重み行の加減を1パスで適用する（AVX2 経路）。
///
/// i16 行を16要素ずつ符号拡張し、アキュムレータをレジスタに
/// 保持したまま全更新行を加減して書き戻す。余りは8要素単位
/// ＋スカラで処理する。
///
/// # Safety
/// 呼び出し側は AVX2 が使えることを実行時検出で確認し、
/// すべての符号が ±1 であること、dst の長さが l1 であること。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn acc_apply_rows_q_avx2(
    w1_q: &[i16],
    l1: usize,
    dst: &mut [i32],
    updates: &[(usize, i32)],
) {
    use std::arch::x86_64::*;
    let mut k = 0;
    while k + 16 <= l1 {
        let mut d0 = _mm256_loadu_si256(dst.as_ptr().add(k) as *const __m256i);
        let mut d1 = _mm256_loadu_si256(dst.as_ptr().add(k + 8) as *const __m256i);
        for &(f, sign) in updates {
            let v = _mm256_loadu_si256(w1_q.as_ptr().add(f * l1 + k) as *const __m256i);
            let lo = _mm256_cvtepi16_epi32(_mm256_castsi256_si128(v));
            let hi = _mm256_cvtepi16_epi32(_mm256_extracti128_si256(v, 1));
            if sign == 1 {
                d0 = _mm256_add_epi32(d0, lo);
                d1 = _mm256_add_epi32(d1, hi);
            } else {
                d0 = _mm256_sub_epi32(d0, lo);
                d1 = _mm256_sub_epi32(d1, hi);
            }
        }
        _mm256_storeu_si256(dst.as_mut_ptr().add(k) as *mut __m256i, d0);
        _mm256_storeu_si256(dst.as_mut_ptr().add(k + 8) as *mut __m256i, d1);
        k += 16;
    }
    if k + 8 <= l1 {
        let mut d = _mm256_loadu_si256(dst.as_ptr().add(k) as *const __m256i);
        for &(f, sign) in updates {
            let v = _mm_loadu_si128(w1_q.as_ptr().add(f * l1 + k) as *const __m128i);
            let w = _mm256_cvtepi16_epi32(v);
            d = if sign == 1 {
                _mm256_add_epi32(d, w)
            } else {
                _mm256_sub_epi32(d, w)
            };
        }
        _mm256_storeu_si256(dst.as_mut_ptr().add(k) as *mut __m256i, d);
        k += 8;
    }
    while k < l1 {
        let mut delta = 0i32;
        for &(f, sign) in updates {
            delta += sign * w1_q[f * l1 + k] as i32;
        }
        dst[k] += delta;
        k += 1;
    }
}

/// i32 列を i16 の範囲へ飽和クランプして変換する。
///
/// AVX2 が使えれば飽和パック命令で変換する。packs_epi32 の
/// 飽和は clamp(-32768, 32767) と定義が一致するため、結果は
/// スカラ変換とビット単位で一致する。
fn clamp_i32_to_i16(src: &[i32], dst: &mut [i16]) {
    #[cfg(target_arch = "x86_64")]
    {
        if avx2_available() {
            unsafe { clamp_i32_to_i16_avx2(src, dst) };
            return;
        }
    }
    clamp_i32_to_i16_scalar(src, dst);
}

/// i32 列を i16 の範囲へ飽和クランプして変換する（スカラ経路）。
fn clamp_i32_to_i16_scalar(src: &[i32], dst: &mut [i16]) {
    for (d, &v) in dst.iter_mut().zip(src.iter()) {
        *d = v.clamp(-32768, 32767) as i16;
    }
}

/// i32 列を i16 へ飽和変換する（AVX2 版）。
///
/// packs_epi32 は128ビットレーン内で [a の前半, b の前半] の
/// 順に詰めるため、2 本の入力をまたぐ16要素ブロックでは
/// 64ビット単位の並べ替えで元の順序へ戻す。余りはスカラで
/// 処理する。
///
/// # Safety
/// 呼び出し側は AVX2 が使えることを実行時検出で確認し、
/// dst の長さが src 以上であること。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn clamp_i32_to_i16_avx2(src: &[i32], dst: &mut [i16]) {
    use std::arch::x86_64::*;
    let n = src.len();
    let mut k = 0;
    while k + 16 <= n {
        let lo = _mm256_loadu_si256(src.as_ptr().add(k) as *const __m256i);
        let hi = _mm256_loadu_si256(src.as_ptr().add(k + 8) as *const __m256i);
        let packed = _mm256_packs_epi32(lo, hi);
        let ordered = _mm256_permute4x64_epi64::<0b11_01_10_00>(packed);
        _mm256_storeu_si256(dst.as_mut_ptr().add(k) as *mut __m256i, ordered);
        k += 16;
    }
    while k < n {
        dst[k] = src[k].clamp(-32768, 32767) as i16;
        k += 1;
    }
}

/// AVX2 が実行時に使えるかどうかを返す。
fn avx2_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// 内積結果を次の層の量子化単位へ戻し、ReLU でクランプする。
fn requant_i16(sum: i32, mult: i64) -> i16 {
    let q = ((sum as i64 * mult + Q_ROUND) >> Q_SHIFT) as i32;
    q.clamp(0, 32767) as i16
}

/// i8 重みと i16 活性化の内積を i32 で返す（実行時に AVX2 を
/// 検出したら AVX2 版、そうでなければスカラ版）。
///
/// どちらの版も整数演算だけで、加算の順序が違うだけなので
/// 結果はビット単位で一致する（部分和の絶対値は全体の絶対値和
/// 以下に収まり、スカラ版が前提とする i32 への収まりを共有する）。
fn dot_i8_i16_fast(w: &[i8], a: &[i16]) -> i32 {
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            return unsafe { dot_i8_i16_avx2(w, a) };
        }
    }
    let mut sum = 0i32;
    for k in 0..w.len() {
        sum += w[k] as i32 * a[k] as i32;
    }
    sum
}

/// i8 重みと i16 活性化の内積（AVX2 版）。
///
/// 重みを i16 へ符号拡張し、madd で隣接ペアの積和を i32 に
/// 蓄積する。16 要素ごとに処理し、余りはスカラで処理する。
///
/// # Safety
/// 呼び出し側は AVX2 が使えることを実行時検出で確認すること。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn dot_i8_i16_avx2(w: &[i8], a: &[i16]) -> i32 {
    use std::arch::x86_64::*;
    let n = w.len();
    let mut acc = _mm256_setzero_si256();
    let mut k = 0;
    while k + 16 <= n {
        let wv = _mm_loadu_si128(w.as_ptr().add(k) as *const __m128i);
        let w16 = _mm256_cvtepi8_epi16(wv);
        let av = _mm256_loadu_si256(a.as_ptr().add(k) as *const __m256i);
        acc = _mm256_add_epi32(acc, _mm256_madd_epi16(w16, av));
        k += 16;
    }
    let hi = _mm256_extracti128_si256::<1>(acc);
    let lo = _mm256_castsi256_si128(acc);
    let s128 = _mm_add_epi32(lo, hi);
    let h = _mm_hadd_epi32(s128, s128);
    let h = _mm_hadd_epi32(h, h);
    let mut sum = _mm_cvtsi128_si32(h);
    while k < n {
        sum += w[k] as i32 * a[k] as i32;
        k += 1;
    }
    sum
}

/// 転置ペアインターリーブ配置の重みで「32出力の全結合＋
/// 再量子化」を計算する（AVX2）。
///
/// wt のレイアウトは、入力ペア p（入力 2p と 2p+1）×出力 j の
/// 順に重みのペア (W[j][2p], W[j][2p+1]) が並ぶ。入力ペアを
/// 全レーンに複製したベクトルと madd で掛けると、各レーンが
/// 「出力 j の、入力ペア p ぶんの部分和」になるため、出力32本
/// を4本のレジスタ内アキュムレータに保持したまま全入力ペアを
/// 走査できる。加算は整数演算だけで、順序を変えても部分和の
/// 絶対値は従来の行ごと内積が仮定する総和の範囲に収まるため、
/// 結果はビット単位で一致する。
///
/// # Safety
/// 呼び出し側は AVX2 が使えることを実行時検出で確認し、
/// input の長さが偶数であること、wt の長さが
/// (input の長さ / 2) × HIDDEN × 2 であることを保証すること。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn fused_layer32_avx2(
    wt: &[i8],
    bias: &[i32; HIDDEN],
    input: &[i16],
    mult: i64,
    out: &mut [i16; HIDDEN],
) {
    use std::arch::x86_64::*;
    let mut acc0 = _mm256_loadu_si256(bias.as_ptr() as *const __m256i);
    let mut acc1 = _mm256_loadu_si256(bias.as_ptr().add(8) as *const __m256i);
    let mut acc2 = _mm256_loadu_si256(bias.as_ptr().add(16) as *const __m256i);
    let mut acc3 = _mm256_loadu_si256(bias.as_ptr().add(24) as *const __m256i);
    for p in 0..input.len() / 2 {
        let pair_bits = (input[2 * p] as u16 as u32) | ((input[2 * p + 1] as u16 as u32) << 16);
        let pair = _mm256_set1_epi32(pair_bits as i32);
        let base = p * HIDDEN * 2;
        let w0 = _mm256_cvtepi8_epi16(_mm_loadu_si128(wt.as_ptr().add(base) as *const __m128i));
        let w1 =
            _mm256_cvtepi8_epi16(_mm_loadu_si128(wt.as_ptr().add(base + 16) as *const __m128i));
        let w2v =
            _mm256_cvtepi8_epi16(_mm_loadu_si128(wt.as_ptr().add(base + 32) as *const __m128i));
        let w3v =
            _mm256_cvtepi8_epi16(_mm_loadu_si128(wt.as_ptr().add(base + 48) as *const __m128i));
        acc0 = _mm256_add_epi32(acc0, _mm256_madd_epi16(w0, pair));
        acc1 = _mm256_add_epi32(acc1, _mm256_madd_epi16(w1, pair));
        acc2 = _mm256_add_epi32(acc2, _mm256_madd_epi16(w2v, pair));
        acc3 = _mm256_add_epi32(acc3, _mm256_madd_epi16(w3v, pair));
    }
    let mut sums = [0i32; HIDDEN];
    _mm256_storeu_si256(sums.as_mut_ptr() as *mut __m256i, acc0);
    _mm256_storeu_si256(sums.as_mut_ptr().add(8) as *mut __m256i, acc1);
    _mm256_storeu_si256(sums.as_mut_ptr().add(16) as *mut __m256i, acc2);
    _mm256_storeu_si256(sums.as_mut_ptr().add(24) as *mut __m256i, acc3);
    for j in 0..HIDDEN {
        out[j] = requant_i16(sums[j], mult);
    }
}

/// 重みJSONを読むための最小限のJSON値。
///
/// 標準ライブラリにJSONがないため、重みファイルに必要な範囲
/// （オブジェクト・配列・数値・文字列キー）だけを扱う。
enum Json {
    /// 数値。
    Num(f64),
    /// 配列。
    Arr(Vec<Json>),
    /// 文字列キーのオブジェクト。
    Obj(Vec<(String, Json)>),
    /// 文字列（キー以外では使わない）。
    Str(String),
}

impl Json {
    /// JSON文字列を解析する。
    fn parse(text: &str) -> Result<Json, String> {
        let bytes = text.as_bytes();
        let mut pos = 0usize;
        let value = Self::parse_value(bytes, &mut pos)?;
        Ok(value)
    }

    /// 空白を読み飛ばす。
    fn skip_ws(bytes: &[u8], pos: &mut usize) {
        while *pos < bytes.len() && (bytes[*pos] as char).is_whitespace() {
            *pos += 1;
        }
    }

    /// 値を1つ解析する。
    fn parse_value(bytes: &[u8], pos: &mut usize) -> Result<Json, String> {
        Self::skip_ws(bytes, pos);
        if *pos >= bytes.len() {
            return Err("JSONが途中で終わっています".to_string());
        }
        match bytes[*pos] {
            b'{' => {
                *pos += 1;
                let mut entries = Vec::new();
                loop {
                    Self::skip_ws(bytes, pos);
                    if *pos < bytes.len() && bytes[*pos] == b'}' {
                        *pos += 1;
                        return Ok(Json::Obj(entries));
                    }
                    let key = match Self::parse_value(bytes, pos)? {
                        Json::Str(s) => s,
                        _ => return Err("オブジェクトのキーが文字列ではありません".to_string()),
                    };
                    Self::skip_ws(bytes, pos);
                    if *pos >= bytes.len() || bytes[*pos] != b':' {
                        return Err("オブジェクトに ':' がありません".to_string());
                    }
                    *pos += 1;
                    let value = Self::parse_value(bytes, pos)?;
                    entries.push((key, value));
                    Self::skip_ws(bytes, pos);
                    if *pos < bytes.len() && bytes[*pos] == b',' {
                        *pos += 1;
                    }
                }
            }
            b'[' => {
                *pos += 1;
                let mut items = Vec::new();
                loop {
                    Self::skip_ws(bytes, pos);
                    if *pos < bytes.len() && bytes[*pos] == b']' {
                        *pos += 1;
                        return Ok(Json::Arr(items));
                    }
                    items.push(Self::parse_value(bytes, pos)?);
                    Self::skip_ws(bytes, pos);
                    if *pos < bytes.len() && bytes[*pos] == b',' {
                        *pos += 1;
                    }
                }
            }
            b'"' => {
                *pos += 1;
                let start = *pos;
                while *pos < bytes.len() && bytes[*pos] != b'"' {
                    *pos += 1;
                }
                let s = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
                *pos += 1;
                Ok(Json::Str(s))
            }
            _ => {
                let start = *pos;
                while *pos < bytes.len()
                    && matches!(bytes[*pos], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                {
                    *pos += 1;
                }
                let token = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
                token
                    .parse::<f64>()
                    .map(Json::Num)
                    .map_err(|_| format!("数値として読めません: {token}"))
            }
        }
    }

    /// オブジェクトからキーの値を引く。
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// 数値として取り出す。
    fn as_number(&self) -> Result<f64, String> {
        match self {
            Json::Num(v) => Ok(*v),
            _ => Err("数値ではありません".to_string()),
        }
    }

    /// 数値の配列として取り出す。
    fn as_vector(&self) -> Result<Vec<f64>, String> {
        match self {
            Json::Arr(items) => items.iter().map(|v| v.as_number()).collect(),
            _ => Err("配列ではありません".to_string()),
        }
    }

    /// 数値の行列として取り出す。
    fn as_matrix(&self) -> Result<Vec<Vec<f64>>, String> {
        match self {
            Json::Arr(items) => items.iter().map(|v| v.as_vector()).collect(),
            _ => Err("配列ではありません".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::STARTPOS_SFEN;

    // why: 乱数が決定的でなければ学習結果が再現できない。同じ種
    // からは同じ列が、違う種からは違う列が出ることを確認する。
    // あわせて uniform の範囲が指定どおりであることも見る。
    #[test]
    fn rng_is_deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let mut c = Rng::new(43);
        let seq_a: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
        let seq_c: Vec<u64> = (0..8).map(|_| c.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a, seq_c);
        let mut r = Rng::new(7);
        for _ in 0..100 {
            let v = r.uniform(0.5);
            assert!((-0.5..=0.5).contains(&v));
        }
    }

    // why: 重みファイルの読み込みは自前のJSON解釈に依存するため、
    // 数値・配列・オブジェクトの最小ケースが解釈できることと、
    // 壊れた入力がエラーになることを確認する。
    #[test]
    fn json_parse_basics() {
        let v = Json::parse("{\"a\": [1, -2.5], \"b\": 3}").unwrap();
        let Json::Obj(entries) = v else {
            panic!("オブジェクトとして解釈されるはず");
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "a");
        let Json::Arr(items) = &entries[0].1 else {
            panic!("配列として解釈されるはず");
        };
        assert_eq!(items.len(), 2);
        assert!(matches!(items[0], Json::Num(n) if n == 1.0));
        assert!(matches!(items[1], Json::Num(n) if n == -2.5));
        assert!(matches!(entries[1].1, Json::Num(n) if n == 3.0));
        assert!(Json::parse("[1,").is_err());
        assert!(Json::parse("").is_err());
    }

    #[test]
    fn startpos_feature_count() {
        // why: 初期局面は玉を除く駒が38枚あり、持ち駒はないため、
        // 特徴は38×2視点=76個になるはずである。
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features(&board);
        assert_eq!(features.len(), 76);
        assert!(features.iter().all(|&f| (f as usize) < INPUT_DIM));
    }

    #[test]
    fn v2持ち駒は従来上限超の枚数を区別する() {
        // why: 特徴量v2の核は、歩4枚・金銀桂香2枚で頭打ちだった
        // 持ち駒特徴が物理上限まで枚数を区別すること。上限超で
        // 同じ特徴に潰れると拡張の意味がなくなる。飛・角は従来
        // どおり2枚が上限であることも固定する。
        assert_eq!((INPUT_HALF, INPUT_DIM), (4010, 8020));
        assert_eq!((INPUT_HALF_V2, INPUT_DIM_V2), (4055, 8110));
        for (piece, cap_v1, cap_v2) in [
            (1, 4, 18), // 歩
            (5, 2, 4),  // 金
            (4, 2, 4),  // 銀
            (3, 2, 4),  // 桂
            (2, 2, 4),  // 香
            (7, 2, 2),  // 飛
            (6, 2, 2),  // 角
        ] {
            let order = hand_order(piece).unwrap();
            for count in cap_v1..cap_v2 {
                assert_ne!(
                    hand_feature_v2(SENTE, false, order, count),
                    hand_feature_v2(SENTE, false, order, count + 1),
                    "piece={piece} count={count}"
                );
            }
            // v1では上限超が潰れる（既存レベルの挙動不変）。
            if cap_v2 > cap_v1 {
                assert_eq!(
                    hand_feature(SENTE, false, order, cap_v1),
                    hand_feature(SENTE, false, order, cap_v1 + 1)
                );
            }
        }
        // 自分と相手の持ち駒、両視点で重ならないこと。
        let pawn = hand_order(1).unwrap();
        let all = [
            hand_feature_v2(SENTE, false, pawn, 18),
            hand_feature_v2(SENTE, true, pawn, 18),
            hand_feature_v2(-SENTE, false, pawn, 18),
            hand_feature_v2(-SENTE, true, pawn, 18),
            stm_feature(SENTE),
            stm_feature(-SENTE),
        ];
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j]);
            }
        }
        assert!(all.iter().all(|&f| f < INPUT_DIM_V2));
    }

    #[test]
    fn v2手番特徴は手番側の視点にだけ現れる() {
        // why: 手番特徴は「視点側が手番」のときに有効になる設計。
        // 両視点に常時現れたり、手番で切り替わらなければ、手番の
        // 情報は評価に入らない。
        let sente_turn = Board::from_sfen(STARTPOS_SFEN);
        let feats = extract_features_v2(&sente_turn);
        assert_eq!(feats.len(), 77);
        assert!(feats.contains(&(stm_feature(SENTE) as u32)));
        assert!(!feats.contains(&(stm_feature(-SENTE) as u32)));
        let gote_turn =
            Board::from_sfen("lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL w - 1");
        let feats = extract_features_v2(&gote_turn);
        assert!(!feats.contains(&(stm_feature(SENTE) as u32)));
        assert!(feats.contains(&(stm_feature(-SENTE) as u32)));
        assert!(feats.iter().all(|&f| (f as usize) < INPUT_DIM_V2));
        // 版に合わせた抽出入口も同じ列を返す。
        assert_eq!(extract_features_for(&gote_turn, INPUT_DIM_V2), feats);
        assert_eq!(
            extract_features_for(&gote_turn, INPUT_DIM),
            extract_features(&gote_turn)
        );
    }

    #[test]
    fn v2への関数保存拡張は評価を変えない() {
        // why: Lv22重みを学習初期値に使うため、拡張直後のv2
        // ネットは上限超の持ち駒がある局面・両手番でもv1と完全
        // 同じ評価を返さなければならない。ずれると学習の出発点が
        // 壊れ、特徴量追加の効果と初期化のずれが混ざる。
        let net = Network::new_with_l1(11, 256);
        let expanded = net.expand_to_v2();
        assert_eq!(expanded.w1.len(), INPUT_DIM_V2);
        assert!(expanded.is_v2());
        assert!(!net.is_v2());
        assert_eq!(expanded.input_dim(), INPUT_DIM_V2);
        // 手番行はゼロ、上限超バケット行は従来上限行の複製。
        assert!(expanded.w1[stm_feature(SENTE)].iter().all(|&v| v == 0.0));
        assert!(expanded.w1[stm_feature(-SENTE)].iter().all(|&v| v == 0.0));
        let pawn = hand_order(1).unwrap();
        assert_eq!(
            expanded.w1[hand_feature_v2(SENTE, false, pawn, 18)],
            net.w1[hand_feature(SENTE, false, pawn, 4)]
        );
        assert_eq!(
            expanded.w1[hand_feature_v2(-SENTE, true, pawn, 5)],
            net.w1[hand_feature(-SENTE, true, pawn, 4)]
        );
        for sfen in [
            STARTPOS_SFEN,
            "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL w - 1",
            "8k/9/9/3K5/9/9/9/9/9 b 4G6P3g7p 1",
            "8k/9/9/3K5/9/9/9/9/9 w 18P 1",
            "8k/9/9/3K5/9/9/9/9/9 b 2R2B4S4N4L 1",
        ] {
            let board = Board::from_sfen(sfen);
            let v1 = net.forward(&extract_features(&board));
            let v2 = expanded.forward(&extract_features_v2(&board));
            assert_eq!(v1, v2, "sfen={sfen}");
            // 推論経路（整数アキュムレータ＋量子化尾部）でも一致する。
            let mut infer1 = InferenceNet::from_network(&net);
            infer1.enable_quantized_tail();
            let mut infer2 = InferenceNet::from_network(&expanded);
            infer2.enable_quantized_tail();
            assert!(infer2.is_v2());
            assert_eq!(
                infer1.accumulate_q(&board),
                infer2.accumulate_q(&board),
                "sfen={sfen}"
            );
            assert_eq!(
                infer1.forward_acc_q(&infer1.accumulate_q(&board)),
                infer2.forward_acc_q(&infer2.accumulate_q(&board)),
                "sfen={sfen}"
            );
            for perspective in [SENTE, -SENTE] {
                assert_eq!(
                    infer1.refresh_half_q(&board, perspective),
                    infer2.refresh_half_q(&board, perspective),
                    "sfen={sfen} perspective={perspective}"
                );
                assert_eq!(
                    infer1.refresh_half(&board, perspective),
                    infer2.refresh_half(&board, perspective),
                    "sfen={sfen} perspective={perspective}"
                );
            }
        }
        // 既にv2なら複製を返す。
        assert_eq!(expanded.expand_to_v2().w1, expanded.w1);
    }

    #[test]
    fn v2手番行が非ゼロなら手番で評価が変わる() {
        // why: 関数保存拡張では手番行がゼロのため、符号や視点の
        // 取り違えがあっても評価一致テストでは検出できない
        // （EXP-0044のミューテーション監査の教訓）。手番行を
        // 非ゼロ・視点ごとに異なる値にして、手番の切り替えで
        // 評価が変わり、refresh経路にも手番行が入ることを固定する。
        let mut net = Network::new_with_l1(11, 32).expand_to_v2();
        for v in net.w1[stm_feature(SENTE)].iter_mut() {
            *v = 0.05;
        }
        for v in net.w1[stm_feature(-SENTE)].iter_mut() {
            *v = -0.03;
        }
        let sente_turn = Board::from_sfen(STARTPOS_SFEN);
        let gote_turn =
            Board::from_sfen("lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL w - 1");
        let v_sente = net.forward(&extract_features_v2(&sente_turn));
        let v_gote = net.forward(&extract_features_v2(&gote_turn));
        assert_ne!(v_sente, v_gote);
        // 推論の全計算・refreshでも手番行が効く（ゼロ行のネットと
        // アキュムレータが異なる）。
        let zero = Network::new_with_l1(11, 32).expand_to_v2();
        let infer = InferenceNet::from_network(&net);
        let infer_zero = InferenceNet::from_network(&zero);
        assert_ne!(
            infer.accumulate_q(&sente_turn),
            infer_zero.accumulate_q(&sente_turn)
        );
        assert_ne!(
            infer.refresh_half_q(&sente_turn, SENTE),
            infer_zero.refresh_half_q(&sente_turn, SENTE)
        );
        // 手番でない視点のrefreshには手番行が入らない。
        assert_eq!(
            infer.refresh_half_q(&sente_turn, -SENTE),
            infer_zero.refresh_half_q(&sente_turn, -SENTE)
        );
        assert_ne!(
            infer.refresh_half_q(&gote_turn, -SENTE),
            infer_zero.refresh_half_q(&gote_turn, -SENTE)
        );
    }

    #[test]
    fn v2重みの保存と読み戻しと行数検査() {
        // why: 特徴量版はw1行数で判定する設計のため、v2重みを
        // 保存して読み戻してもv2として認識され、評価が一致する
        // ことを保証する。v1として読まれたり、想定外の行数を
        // 黙って受け付けたりすると候補が対局で使えない。
        let net = Network::new_with_l1(5, 32).expand_to_v2();
        let path = std::env::temp_dir().join("shogi_nnue_test_weights_v2.json");
        net.save(path.to_str().unwrap()).unwrap();
        let loaded = Network::load(path.to_str().unwrap()).unwrap();
        assert_eq!(loaded.w1.len(), INPUT_DIM_V2);
        assert!(loaded.is_v2());
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features_v2(&board);
        let diff = (net.forward(&features) - loaded.forward(&features)).abs();
        assert!(diff < 0.01, "diff {diff}");
        // 想定外のw1行数はエラーになる。
        let bad = std::env::temp_dir().join("shogi_nnue_test_weights_bad_rows.json");
        std::fs::write(&bad, "{\"w1\":[[0.0],[0.0]]}").unwrap();
        assert!(Network::load(bad.to_str().unwrap()).is_err());
    }

    #[test]
    fn v2発火カウンタはv2でのみ増える() {
        // why: 判定前に「v2固有特徴が実経路で使われる」証拠を
        // 示すためのカウンタであり、v2重みでは手番・上限超持ち駒
        // の両方が数えられ、v1重みでは一切増えない（禁止ケース
        // =0）ことを固定する。
        let board = Board::from_sfen("8k/9/9/3K5/9/9/9/9/9 b 6P4G 1");
        let v2 = InferenceNet::from_network(&Network::new_with_l1(3, 32).expand_to_v2());
        reset_v2_firing_counters();
        let _ = v2.accumulate_q(&board);
        let c = v2_firing_counters();
        assert!(c.stm > 0, "stm={}", c.stm);
        assert!(c.hand_over_cap > 0, "hand_over_cap={}", c.hand_over_cap);
        assert_eq!(c.forbidden, 0);
        let v1 = InferenceNet::from_network(&Network::new_with_l1(3, 32));
        reset_v2_firing_counters();
        let _ = v1.accumulate_q(&board);
        let _ = v1.refresh_half_q(&board, SENTE);
        let c = v2_firing_counters();
        assert_eq!((c.stm, c.hand_over_cap, c.forbidden), (0, 0, 0));
    }

    #[test]
    fn v2学習で手番行が更新される() {
        // why: train.rsがv2初期値を受けて学習できる前提として、
        // 勾配更新が手番特徴行にも届くことを固定する。届かなければ
        // 手番特徴はゼロのまま学習され、拡張の意味が半分消える。
        let mut net = Network::new_with_l1(9, 32).expand_to_v2();
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features_v2(&board);
        net.train_sample(&features, 1000.0, 0.01);
        assert!(net.w1[stm_feature(SENTE)].iter().any(|&v| v != 0.0));
        // 手番でない視点の手番行はこの局面では更新されない。
        assert!(net.w1[stm_feature(-SENTE)].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn zero_network_outputs_bias() {
        // why: 全重みが0なら出力はバイアスb4そのものになるはずである。
        let mut net = Network::new(0);
        for row in net.w1.iter_mut() {
            *row = vec![0.0; L1];
        }
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w4 = [0.0; HIDDEN];
        net.b4 = 123.0;
        let board = Board::from_sfen(STARTPOS_SFEN);
        assert_eq!(net.forward(&extract_features(&board)), 123.0);
    }

    #[test]
    fn training_reduces_loss() {
        // why: 学習が機能していれば、単純な目標（初期局面=0、
        // 飛車落ち局面=大）への誤差は数エポックで下がるはずである。
        let sente = Board::from_sfen(STARTPOS_SFEN);
        let handicap =
            Board::from_sfen("lnsgkgsnl/7b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1");
        let samples = vec![
            (extract_features(&sente), 0.0),
            (extract_features(&handicap), 900.0),
        ];
        let mut net = Network::new(3);
        let before = net.mean_loss(&samples);
        for _ in 0..30 {
            net.train_epoch(&samples, 0.1);
        }
        let after = net.mean_loss(&samples);
        assert!(after < before, "loss {before} -> {after}");
    }

    #[test]
    fn save_load_roundtrip() {
        // why: 重みの保存形式が読み戻しで壊れないことを保証する
        // （学習と推論を別プロセスで行うため）。
        let net = Network::new(5);
        let path = std::env::temp_dir().join("shogi_nnue_test_weights.json");
        net.save(path.to_str().unwrap()).unwrap();
        let loaded = Network::load(path.to_str().unwrap()).unwrap();
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features(&board);
        let diff = (net.forward(&features) - loaded.forward(&features)).abs();
        assert!(diff < 0.01, "diff {diff}");
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn avx2内積はスカラ内積とビット単位で一致する() {
        // why: AVX2 経路は高速化のための置き換えであり、評価値が
        // 1でも変われば対局結果が変わってしまう。並べ替えを含む
        // 整数演算でも、スカラ版と完全一致することを固定する。
        // 16 の倍数でない長さ（余り処理）も含めて確認する。
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let mut rng = Rng::new(12345);
        for n in [0usize, 1, 7, 15, 16, 17, 31, 32, 33, 128, 255, 256, 257] {
            let w: Vec<i8> = (0..n)
                .map(|_| ((rng.next_u64() % 255) as i32 - 127) as i8)
                .collect();
            let a: Vec<i16> = (0..n)
                .map(|_| ((rng.next_u64() % 60000) as i32 - 30000) as i16)
                .collect();
            let scalar: i32 = w
                .iter()
                .zip(a.iter())
                .map(|(x, y)| *x as i32 * *y as i32)
                .sum();
            let fast = unsafe { dot_i8_i16_avx2(&w, &a) };
            assert_eq!(scalar, fast, "n={n}");
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn 融合カーネルは従来経路とビット単位で一致する() {
        // why: 融合カーネルは高速化のための置き換えであり、重みの
        // 転置配置とレジスタ内蓄積で加算の順序が変わっても、整数
        // 演算である限り評価値は1ビットも変わらないことを固定
        // する。変われば対局結果まで変わり、速度だけの変更では
        // なくなる。入力は i16 の全範囲から作り、クランプ境界や
        // 大きな部分和でも一致するようにする。
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let mut rng = Rng::new(20261207);
        for l1 in [32usize, 64, 128] {
            let net = InferenceNet::from_network(&Network::new_with_l1(99, l1));
            let tail = QuantTail::from_net(&net);
            let width = l1 * 2;
            for _ in 0..200 {
                let aq: Vec<i16> = (0..width)
                    .map(|_| ((rng.next_u64() % 65536) as i32 - 32768) as i16)
                    .collect();
                let expected = tail.forward_aq_scalar(&aq);
                let fused = unsafe { tail.forward_aq_fused(&aq) };
                assert_eq!(expected.to_bits(), fused.to_bits(), "l1={l1}");
            }
        }
    }

    #[test]
    fn 量子化アキュムレータは小数アキュムレータと近似一致する() {
        // why: 整数アキュムレータは「重みを先に丸めてから足す」ため、
        // 小数で足してから丸める従来値と丸め誤差の分だけずれる。
        // そのずれが特徴数の丸め上限（約50特徴×0.5単位）の範囲に
        // 収まることを固定する。大きくずれるなら量子化の設計ミス。
        let net = InferenceNet::from_network(&Network::new(7));
        for sfen in [
            STARTPOS_SFEN,
            "8k/9/9/3K5/9/9/9/9/9 b G2S2LP2p 1",
            "lnsgkgsnl/1r5b1/pppp1pppp/9/2P6/9/PP1PPPPPP/1B5R1/LNSGKGSNL b - 3",
        ] {
            let board = Board::from_sfen(sfen);
            let acc_f = net.accumulate(&board);
            let acc_q = net.accumulate_q(&board);
            assert_eq!(acc_f.len(), acc_q.len());
            for k in 0..acc_f.len() {
                let deq = acc_q[k] as f64 / Q_ACC_SCALE as f64;
                assert!(
                    (deq - acc_f[k] as f64).abs() <= 0.05,
                    "k={k}: f32={} dequantized={deq}",
                    acc_f[k]
                );
            }
        }
    }

    #[test]
    fn 量子化アキュムレータの差分更新は全計算と完全一致する() {
        // why: 整数の加減算は正確なので、差分更新した結果は
        // ゼロから計算し直した結果とビット単位で一致しなければ
        // ならない（小数版は誤差を許容していた箇所）。更新経路の
        // 取り違えをここで検出する。
        let net = InferenceNet::from_network(&Network::new(7));
        let board = Board::from_sfen(STARTPOS_SFEN);
        let mut acc = net.accumulate_q(&board);
        let feats = extract_features(&board);
        let f = feats[0] as usize;
        net.acc_add_q(&mut acc, f, -1);
        net.acc_add_q(&mut acc, f, 1);
        assert_eq!(acc, net.accumulate_q(&board));
    }

    #[test]
    fn forward_qは飽和クランプ込みで従来変換と完全一致する() {
        // why: 尾部の入口変換（i32→i16 の飽和クランプ）は評価の
        // たびに走る。高速な変換経路（AVX2 の飽和パック等）に
        // 置き換えても、i16 の範囲外の値を含む入力で従来の
        // スカラ変換＋従来尾部とビット単位で一致しなければ、
        // 飽和する局面でだけ評価が静かにずれる。幅は現行の
        // 64〜512 すべてを対象にし、範囲外の値を混ぜて固定する。
        for l1 in [64usize, 128, 256, 512] {
            let mut infer = InferenceNet::from_network(&Network::new_with_l1(9, l1));
            infer.enable_quantized_tail();
            let tail = infer.tail.as_ref().unwrap();
            let mut rng = Rng::new(123);
            let width = l1 * 2;
            let acc_q: Vec<i32> = (0..width)
                .map(|i| match i % 7 {
                    0 => 100_000,
                    1 => -100_000,
                    _ => (rng.next_u64() % 40000) as i32 - 20000,
                })
                .collect();
            let clamped: Vec<i16> = acc_q
                .iter()
                .map(|&v| v.clamp(-32768, 32767) as i16)
                .collect();
            assert_eq!(
                tail.forward_q(&acc_q),
                tail.forward_aq_scalar(&clamped),
                "l1={l1}"
            );
        }
    }

    #[test]
    fn acc_apply_qは逐次適用と完全一致する() {
        // why: do_move の視点ごとの複数行更新を1パスへ融合すると、
        // 加算の順序が変わる。整数加減算は順序によらず正確なため
        // 逐次適用とビット単位で一致しなければならず、重複した
        // 特徴や符号の打ち消しを含む更新列で固定する。一致しない
        // 場合、探索中の評価だけが静かにずれる。
        for l1 in [64usize, 128, 256, 512] {
            let net = InferenceNet::from_network(&Network::new_with_l1(13, l1));
            let mut rng = Rng::new(99);
            for trial in 0..24 {
                let half = if trial % 2 == 0 { 0 } else { l1 };
                let base_f = if half == 0 { 0 } else { INPUT_HALF };
                let n = 1 + rng.below(6);
                let updates: Vec<(usize, i32)> = (0..n)
                    .map(|_| {
                        (
                            base_f + rng.below(INPUT_HALF),
                            if rng.below(2) == 0 { 1 } else { -1 },
                        )
                    })
                    .collect();
                let start: Vec<i32> = (0..l1 * 2)
                    .map(|_| (rng.next_u64() % 4000) as i32 - 2000)
                    .collect();
                let mut fused = start.clone();
                net.acc_apply_q(&mut fused, half, &updates);
                let mut seq = start;
                for &(f, sign) in &updates {
                    net.acc_add_q(&mut seq, f, sign);
                }
                assert_eq!(fused, seq, "l1={l1} trial={trial}");
            }
        }
    }

    #[test]
    fn acc_add_row_q_scalarは手計算と一致する() {
        // why: AVX2 機では通常経路が AVX2 側へ流れるため、スカラ
        // フォールバックは直接呼ばないと検証できない。AVX2 の
        // 無い環境ではこちらが本経路になるため、端数を含む長さと
        // 任意の符号で手計算と一致することを固定する。
        for len in [1usize, 7, 8, 9, 63, 64, 100] {
            for sign in [1, -1, 2, -3, 0] {
                let dst0: Vec<i32> = (0..len).map(|j| j as i32 * 3 - 50).collect();
                let row: Vec<i16> = (0..len).map(|j| (100 - j as i32 * 7) as i16).collect();
                let mut got = dst0.clone();
                acc_add_row_q_scalar(&mut got, &row, sign);
                let want: Vec<i32> = dst0
                    .iter()
                    .zip(row.iter())
                    .map(|(&d, &v)| d + sign * v as i32)
                    .collect();
                assert_eq!(got, want, "len={len} sign={sign}");
            }
        }
    }

    #[test]
    fn w1量子化はi16へ飽和クランプ付きで丸める() {
        // why: w1_q を i16 格納に替える際、量子化値が i16 範囲を
        // 超える重みで静かに巻き戻る（wrap）のが最悪の壊れ方。
        // 採用済み重みは最大でも約4,363/32,767 と余裕があるが、
        // 範囲外は飽和クランプになることを固定し、範囲内では
        // 従来の i32 量子化と完全に同じ値になることを保証する。
        assert_eq!(quantize_w1_to_i16(0.0), 0);
        assert_eq!(quantize_w1_to_i16(1.0), 1024);
        assert_eq!(quantize_w1_to_i16(-1.5), -1536);
        assert_eq!(quantize_w1_to_i16(31.999), 32767);
        assert_eq!(quantize_w1_to_i16(100.0), 32767);
        assert_eq!(quantize_w1_to_i16(-100.0), -32768);
        // 範囲内のランダム値では従来式 round(v*1024) と一致する
        let mut rng = Rng::new(5);
        for _ in 0..1000 {
            let v = ((rng.next_u64() % 8000) as f32 - 4000.0) / 1024.0;
            assert_eq!(
                quantize_w1_to_i16(v) as i32,
                (v * Q_ACC_SCALE).round() as i32
            );
        }
    }

    #[test]
    fn clamp_i32_to_i16_scalarは飽和込みで手計算と一致する() {
        // why: AVX2 機では変換の通常経路が飽和パック側へ流れる
        // ため、スカラ経路は直接呼ばないと検証できない。範囲外の
        // 値・境界値でクランプの定義どおりになることを固定する。
        let src = [
            0, 1, -1, 32767, -32768, 32768, -32769, 100_000, -100_000, 12345, -23456,
        ];
        let mut dst = [0i16; 11];
        clamp_i32_to_i16_scalar(&src, &mut dst);
        let want: Vec<i16> = src.iter().map(|&v| v.clamp(-32768, 32767) as i16).collect();
        assert_eq!(dst.as_slice(), want.as_slice());
    }

    #[test]
    fn acc_apply_qはpm1以外の符号でも逐次適用と完全一致する() {
        // why: ±1 以外の符号を含む更新列は acc_apply_rows_q の
        // スカラ経路へ流れる。AVX2 機の通常テストでは踏まれない
        // ため、符号 2・-3・0 を混ぜた更新列で逐次適用との一致
        // を固定し、スカラ経路の本体を検証する。
        let l1 = 128usize;
        let net = InferenceNet::from_network(&Network::new_with_l1(17, l1));
        let mut rng = Rng::new(7);
        for trial in 0..12 {
            let signs = [2, -3, 0, 1, -1];
            let n = 1 + rng.below(5);
            let updates: Vec<(usize, i32)> = (0..n)
                .map(|i| (rng.below(INPUT_HALF), signs[(trial + i) % signs.len()]))
                .collect();
            let start: Vec<i32> = (0..l1 * 2)
                .map(|_| (rng.next_u64() % 4000) as i32 - 2000)
                .collect();
            let mut fused = start.clone();
            net.acc_apply_q(&mut fused, 0, &updates);
            let mut seq = start;
            for &(f, sign) in &updates {
                net.acc_add_q(&mut seq, f, sign);
            }
            assert_eq!(fused, seq, "trial={trial}");
        }
    }

    #[test]
    fn refresh_half_qは全計算の半分と完全一致する() {
        // why: 玉が動いた視点のアキュムレータ再計算（refresh）は
        // 探索の差分更新の一部であり、全計算の該当半分とビット
        // 単位で一致しなければ、玉の手の後だけ評価がずれる。
        // 内部の行加算を高速経路へ替える際の保証として、両視点・
        // 持ち駒のある局面で直接固定する。
        let mut net = InferenceNet::from_network(&Network::new_with_l1(3, 128));
        // 学習済みでないネットはバイアスが全ゼロで、半分の
        // 取り違え（開始オフセットの誤り）が見えなくなるため、
        // 位置ごとに異なる値のパターンを入れて区別できるように
        // する。
        for (j, v) in net.b1_q.iter_mut().enumerate() {
            *v = (j as i32) * 13 - 700;
        }
        for sfen in [
            STARTPOS_SFEN,
            "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28",
            "8k/9/9/3K5/9/9/9/9/9 b G2S2LP2p 1",
        ] {
            let board = Board::from_sfen(sfen);
            let full = net.accumulate_q(&board);
            let l1 = net.l1();
            for (perspective, offset) in [(SENTE, 0), (-SENTE, l1)] {
                let half = net.refresh_half_q(&board, perspective);
                assert_eq!(half, full[offset..offset + l1], "{sfen} {perspective}");
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn acc行更新のavx2経路はスカラ経路と完全一致する() {
        // why: アキュムレータの差分更新は探索の全ノードで走る。
        // AVX2 経路がスカラ経路と1要素でもずれれば、評価が静かに
        // 壊れて対局結果だけが変わる。整数加減算は順序によらず
        // 正確なため、両経路はビット単位で一致しなければならず、
        // 幅64〜512・両半分・両符号で直接比較して固定する。
        if !avx2_available() {
            return;
        }
        for l1 in [64usize, 128, 256, 512] {
            let net = InferenceNet::from_network(&Network::new_with_l1(11, l1));
            let mut rng = Rng::new(77);
            for f in [0usize, 1, INPUT_HALF - 1, INPUT_HALF, INPUT_DIM - 1] {
                for sign in [1, -1] {
                    let base: Vec<i32> = (0..l1 * 2)
                        .map(|_| (rng.next_u64() % 2000) as i32 - 1000)
                        .collect();
                    let mut fast = base.clone();
                    net.acc_add_q(&mut fast, f, sign);
                    let mut slow = base;
                    let row = &net.w1_q[f * l1..(f + 1) * l1];
                    let half = if f < INPUT_HALF { 0 } else { l1 };
                    for (d, &v) in slow[half..half + l1].iter_mut().zip(row.iter()) {
                        *d += sign * v as i32;
                    }
                    assert_eq!(fast, slow, "l1={l1} f={f} sign={sign}");
                }
            }
        }
    }

    #[test]
    fn 整数アキュムレータ経由の尾部は小数経由と完全一致する() {
        // why: 尾部の入口の変換（小数→i16）を、アキュムレータ側で
        // 丸めた値から作る経路に替えても、同じ丸め値からは同じ
        // 評価値が返ることを固定する。量子化尾部の計算そのものが
        // 変わっていないことの保証。
        let mut net = InferenceNet::from_network(&Network::new(7));
        net.enable_quantized_tail();
        let board = Board::from_sfen(STARTPOS_SFEN);
        let acc_f = net.accumulate(&board);
        let acc_q: Vec<i32> = acc_f
            .iter()
            .map(|v| (v * Q_ACC_SCALE).round() as i32)
            .collect();
        assert_eq!(net.forward_acc(&acc_f), net.forward_acc_q(&acc_q));
    }

    #[test]
    fn wide_network_roundtrip_and_inference() {
        // why: 第1層の幅は重みファイルから決まる。幅128の重みを
        // 保存・読み戻しても幅と出力が保たれ、推論（量子化した
        // 尾部を含む）が 2*128 長のアキュムレータで動くことを
        // 保証する。幅64の既存レベルと混ざると強さが静かに
        // 変わるため、幅の往復は機械的に固定する。
        let net = Network::new_with_l1(5, 128);
        assert_eq!(net.l1(), 128);
        let path = std::env::temp_dir().join("shogi_nnue_test_weights128.json");
        net.save(path.to_str().unwrap()).unwrap();
        let loaded = Network::load(path.to_str().unwrap()).unwrap();
        assert_eq!(loaded.l1(), 128);
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features(&board);
        let diff = (net.forward(&features) - loaded.forward(&features)).abs();
        assert!(diff < 0.01, "diff {diff}");
        let mut infer = InferenceNet::from_network(&loaded);
        assert_eq!(infer.l1(), 128);
        let acc = infer.accumulate(&board);
        assert_eq!(acc.len(), 256);
        let plain = infer.forward_acc(&acc);
        infer.enable_quantized_tail();
        let quant = infer.forward_acc(&acc);
        assert!(plain.is_finite() && quant.is_finite());
        // 既定幅の構築は従来どおり 64 のままであることも固定する。
        assert_eq!(Network::new(5).l1(), 64);
    }

    #[test]
    fn train_sample_grad_zero_keeps_output() {
        // why: 出力勾配0の更新は重みを動かさないはずである。差分学習の
        // 土台（勾配を外から与える経路）が通常の学習と混線していない
        // ことの確認。
        let mut net = Network::new(3);
        let board = Board::from_sfen(STARTPOS_SFEN);
        let features = extract_features(&board);
        let before = net.forward(&features);
        net.train_sample_grad(&features, 0.0, 0.1);
        let after = net.forward(&features);
        assert_eq!(before, after);
    }

    #[test]
    fn train_delta_pair_reduces_delta_error() {
        // why: 差分学習は親子局面の評価差を目標差へ寄せる仕組みであり、
        // それが実際に勾配として働くことを確認する（ADR-0011 の対処が
        // この学習に依存するため）。目標差は到達可能な値として現在値の
        // 半分に置き、誤差が縮むことを見る。
        let mut net = Network::new(42);
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let parent = extract_features(&board);
        let m = board.parse_usi_move("7g7f");
        board.make_move(m);
        let child = extract_features(&board);
        let d0 = net.forward(&child) - net.forward(&parent);
        // 目標差は到達可能な値として現在値から30点ずらして置く。
        let target = d0 + 30.0;
        let err0 = (d0 - target).abs();
        for _ in 0..1500 {
            net.train_delta_pair(&parent, &child, target, 100.0, 0.03);
        }
        let d1 = net.forward(&child) - net.forward(&parent);
        let err1 = (d1 - target).abs();
        assert!(
            err1 < err0 * 0.7,
            "delta error {err0} -> {err1} (d {d0} -> {d1}, target {target})"
        );
    }

    #[test]
    fn quantized_tail_zero_network_outputs_bias() {
        // why: 全重みが0のネットでは、量子化した尾部でも出力は
        // バイアスb4そのものになるはずである。量子化の変換が
        // ゼロをゼロに写すことの確認。
        let mut net = Network::new(0);
        for row in net.w1.iter_mut() {
            *row = vec![0.0; L1];
        }
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w4 = [0.0; HIDDEN];
        net.b4 = 123.0;
        let mut infer = InferenceNet::from_network(&net);
        infer.enable_quantized_tail();
        let board = Board::from_sfen(STARTPOS_SFEN);
        let acc = infer.accumulate(&board);
        assert_eq!(infer.forward_acc(&acc), 123.0);
    }

    #[test]
    fn quantized_tail_close_to_f32() {
        // why: 量子化は近似であるため、f32版と完全一致はしないが、
        // 評価値の物差し（歩=約100）に対して誤差が十分小さいことが
        // 尾部量子化の契約である。複数の局面で上限以内を確認する。
        let net = Network::new(42);
        let plain = InferenceNet::from_network(&net);
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let sfens = [
            STARTPOS_SFEN,
            "lnsgkgsnl/7b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1",
            "ln1gkgsnl/1r5b1/pp1pppppp/2p3P2/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL w - 1",
            "4k4/1S4S2/6G2/9/9/9/9/9/4K4 b GS 1",
        ];
        for sfen in sfens {
            let board = Board::from_sfen(sfen);
            let acc = plain.accumulate(&board);
            let diff = (plain.forward_acc(&acc) - quant.forward_acc(&acc)).abs();
            assert!(diff < 25.0, "sfen {sfen}: diff {diff}");
        }
    }

    #[test]
    fn quantized_tail_saturates_without_panic() {
        // why: 探索中のアキュムレータが想定範囲を超える値を含んでも、
        // 量子化の飽和クランプで有限の評価値が返るはずである
        // （ReLUの発散と範囲外の入力への対処）。
        let net = Network::new(42);
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        for (i, v) in acc.iter_mut().enumerate() {
            *v = if i % 2 == 0 { 1.0e6 } else { -1.0e6 };
        }
        let out = quant.forward_acc(&acc);
        assert!(out.is_finite(), "out {out}");
    }

    #[test]
    fn quantized_tail_exact_chain() {
        // why: 量子化のスケール・再量子化・クランプが仕様どおりか、
        // 手計算できる退化した重みで厳密に確認する。w2・w3・w4 の
        // 1要素だけを1.0にすると、尾部は acc のその要素のReLUを
        // 素通しする恒等写像になる（誤差は丸めの範囲内のはず）。
        fn chain_net(input: usize, w4_value: f64) -> Network {
            let mut net = Network::new(0);
            for row in net.w2.iter_mut() {
                *row = vec![0.0; L1 * 2];
            }
            for row in net.w3.iter_mut() {
                *row = [0.0; HIDDEN];
            }
            net.w2[0][input] = 1.0;
            net.w3[0][0] = 1.0;
            net.w4 = [0.0; HIDDEN];
            net.w4[0] = w4_value;
            net.b2 = [0.0; HIDDEN];
            net.b3 = [0.0; HIDDEN];
            net.b4 = 0.0;
            net
        }
        // 先手視点側の要素。
        let mut quant = InferenceNet::from_network(&chain_net(0, 1.0));
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        acc[0] = 0.5;
        let out = quant.forward_acc(&acc);
        assert!((out - 0.5).abs() < 0.02, "out {out}");
        acc[0] = -0.5;
        assert_eq!(quant.forward_acc(&acc), 0.0);
        // 後手視点側（後半）の要素も同じ経路を通る。
        let mut quant = InferenceNet::from_network(&chain_net(L1, 1.0));
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        acc[L1] = 0.25;
        let out = quant.forward_acc(&acc);
        assert!((out - 0.25).abs() < 0.02, "out {out}");
        // 出力層の負の重みは符号を保つ。
        let mut quant = InferenceNet::from_network(&chain_net(0, -1.0));
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        acc[0] = 0.5;
        let out = quant.forward_acc(&acc);
        assert!((out + 0.5).abs() < 0.02, "out {out}");
    }

    #[test]
    fn quantized_tail_b3_bias_path() {
        // why: b3 の量子化スケール（Q_H1_SCALE × 重みスケール）が
        // 壊れると、b3 が効く局面でだけ評価がずれる。既存テストの
        // ネットは b3 が全て0で、この経路の変異を検出できて
        // いなかった。b3[0]=2 を恒等な下流に通し、出力が
        // b4 + 2 になることを確認する（変異テストの検出漏れ対応）。
        let mut net = Network::new(0);
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w3[0][0] = 1.0;
        net.w4 = [0.0; HIDDEN];
        net.w4[0] = 1.0;
        net.b2 = [0.0; HIDDEN];
        net.b3 = [0.0; HIDDEN];
        net.b3[0] = 2.0;
        net.b4 = 10.0;
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let acc = vec![0.0f32; L1 * 2];
        let out = quant.forward_acc(&acc);
        assert!((out - 12.0).abs() < 0.05, "out {out}");
    }

    #[test]
    fn quantized_tail_negative_w2_chain() {
        // why: 第2層の重みの量子化クランプは負側（-127）にも効く。
        // 負の重みと負の入力の積が正しく正へ戻ることを確認する。
        // クランプの下限が壊れると負の重みが全て +127 に化けて
        // 符号が反転する（変異テストの検出漏れ対応）。
        let mut net = Network::new(0);
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w2[0][0] = -1.0;
        net.w3[0][0] = 1.0;
        net.w4 = [0.0; HIDDEN];
        net.w4[0] = 1.0;
        net.b2 = [0.0; HIDDEN];
        net.b3 = [0.0; HIDDEN];
        net.b4 = 0.0;
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        acc[0] = -0.5;
        let out = quant.forward_acc(&acc);
        assert!((out - 0.5).abs() < 0.02, "out {out}");
    }

    #[test]
    fn quantized_tail_bias_path() {
        // why: 重みがゼロでもバイアスb2がReLUを通って出力に効く
        // 経路（バイアスの量子化を含む）を確認する。b2[0]=2なら
        // 恒等な下流を通じて out = b4 + 2 になるはずである。
        let mut net = Network::new(0);
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w3[0][0] = 1.0;
        net.w4 = [0.0; HIDDEN];
        net.w4[0] = 1.0;
        net.b2 = [0.0; HIDDEN];
        net.b2[0] = 2.0;
        net.b3 = [0.0; HIDDEN];
        net.b4 = 10.0;
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let acc = vec![0.0f32; L1 * 2];
        let out = quant.forward_acc(&acc);
        assert!((out - 12.0).abs() < 0.05, "out {out}");
    }

    #[test]
    fn quantized_tail_weight_scale_uses_max() {
        // why: 重みの量子化スケールは「127 ÷ 最大絶対値」で決まる。
        // 最大の重みが3.0なら、acc 0.5 の入力は 0.5×3.0=1.5 として
        // 恒等な下流を通り、出力も1.5になるはずである。
        let mut net = Network::new(0);
        for row in net.w2.iter_mut() {
            *row = vec![0.0; L1 * 2];
        }
        for row in net.w3.iter_mut() {
            *row = [0.0; HIDDEN];
        }
        net.w2[0][0] = 3.0;
        net.w3[0][0] = 1.0;
        net.w4 = [0.0; HIDDEN];
        net.w4[0] = 1.0;
        net.b2 = [0.0; HIDDEN];
        net.b3 = [0.0; HIDDEN];
        net.b4 = 0.0;
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let mut acc = vec![0.0f32; L1 * 2];
        acc[0] = 0.5;
        let out = quant.forward_acc(&acc);
        assert!((out - 1.5).abs() < 0.03, "out {out}");
    }

    #[test]
    fn quantized_tail_tight_tolerance_on_playouts() {
        // why: ランダム対局の多数の局面でf32版との差が小さいことを
        // 厳しめの許容で確認し、量子化の各演算（スケール・丸め・
        // クランプ）の変異を検出できるようにする。
        use crate::testutil::{board_after, random_playout};
        let net = Network::new(42);
        let plain = InferenceNet::from_network(&net);
        let mut quant = InferenceNet::from_network(&net);
        quant.enable_quantized_tail();
        let mut checked = 0;
        for seed in 0..12u64 {
            let moves = random_playout(seed, 120);
            for plies in (10..moves.len()).step_by(7) {
                let board = board_after(&moves[..plies]);
                let acc = plain.accumulate(&board);
                let diff = (plain.forward_acc(&acc) - quant.forward_acc(&acc)).abs();
                assert!(diff < 3.0, "seed {seed} plies {plies}: diff {diff}");
                checked += 1;
            }
        }
        assert!(checked > 100, "checked {checked}");
    }
}
