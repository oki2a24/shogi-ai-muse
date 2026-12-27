//! 探索（Rust版）。Python版 search.py と同じアルゴリズム・同じ定数で
//! 実装する: ネガマックス+αβ、PVS、静止探索、置換表、反復深化、
//! キラー手・履歴による手の並び替え、静止探索のデルタプルーニング、
//! 王手局面での探索延長。千日手は2回目の出現で打ち切り、連続王手
//! の場合は王手側の負けとして扱う（repetition_score 参照）。
//! 入玉宣言可能な局面は手番側の勝ちとして扱う。
//! Rust版独自の拡張として、取る手の並び替えにSEE（静的交換評価）を
//! 使う（第8ラウンドで採用）。

use std::time::{Duration, Instant};

use crate::board::{
    attackers_to, cheapest_attacker_to, demote_to, hand_index, move_drop_type, move_from_sq,
    move_is_drop, move_is_promotion, move_to_sq, pack_move, promote_to, Board, BISHOP, DROP_BASE,
    GOLD, HAND_TYPES, KING, KNIGHT, LANCE, PAWN, ROOK, SENTE, SILVER,
};
use crate::evaluate::{evaluate, piece_value};
use crate::nnue::{hand_feature, hand_order, piece_feature, InferenceNet, Network};

/// 詰みのスコア。これより絶対値が大きい評価値は詰み筋を表す。
pub const MATE_SCORE: i32 = 1_000_000;
const INF: i32 = 10_000_000;

/// 探索の制限時間・ノード数に達したことを伝える内部エラー。
#[derive(Debug)]
struct Timeout;

/// 置換表のエントリ数。ハッシュの下位ビットで引く固定長表にする。
const TT_SIZE: usize = 1 << 21;
const TT_MASK: u64 = (TT_SIZE - 1) as u64;

/// 置換表の1エントリ。16バイトに収める（ラウンド45段階0）。
///
/// 深さは u8 で保持し、254で飽和させる。前提は探索深さ254以下で
/// あること。通常経路はこの前提を満たす（既定深さ30、生成系は
/// 30/64、王手延長でも保存深さはルート深さを超えない）。USIの
/// `go depth` や探索APIで254を超える深さが指定された場合も、
/// 飽和により深さが巻き戻ることはなく、深いノードでは置換表の
/// 打ち切りが効かなくなるだけで探索結果の正しさは保たれる
/// （その深さ域では従来実装とノード数が変わり得る）。
#[derive(Clone, Copy)]
struct TTEntry {
    /// 局面ハッシュ全体。衝突の検出に使う（0は空きを表す）。
    hash: u64,
    /// 探索深さ（254で飽和）。空きは0で、実エントリ（1以上）より浅い。
    depth: u8,
    /// 0=exact、1=lower、2=upper。
    flag: u8,
    best_move: u16,
    value: i32,
}

impl TTEntry {
    /// 空きエントリ。
    const EMPTY: TTEntry = TTEntry {
        hash: 0,
        depth: 0,
        flag: 0,
        best_move: 0,
        value: 0,
    };
}

/// 探索に使う評価関数の種別。
pub enum Evaluator {
    /// 手作り評価（evaluate.rs）。
    Handcrafted,
    /// 学習型評価（NNUE、推論用f32版）。ネットワークは大きいため
    /// Box で保持し、列挙型のサイズ差を抑える。
    Nnue(Box<InferenceNet>),
}

/// 探索の構成（Difficulty の段階ごとに切り替わる設定一式）。
///
/// 段階ごとに異なる調整は、すべてこの構造体の項目として持つ。
/// 新しい種類の差分が必要になったら項目をここへ追加し、BASE には
/// 「その仕組みがない」側の値を入れる。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SearchConfig {
    /// ヌルムーブ剪定を使うか。
    pub use_nmp: bool,
    /// LMR（後期手削減）を使うか。
    pub use_lmr: bool,
    /// 取る手の並び替えにSEEを使うか。偽の場合はMVV-LVAで並べる。
    pub use_see_ordering: bool,
    /// SEEが負の取る手をキラー手・静かな手より後ろに回すか。
    pub demote_losing_captures: bool,
    /// 反復深化で前深さの最善手をルート手順序付けの先頭に置くか。
    pub use_root_prev_best: bool,
    /// 王手にならない駒打ちもLMR（後期手削減）の対象にするか。
    pub use_drop_lmr: bool,
    /// SEEの利得側に成り増分（成る前→成った後の価値差）を入れるか。
    pub use_see_promotion_gain: bool,
    /// SEEの駒価値に、降格後の持ち駒価値を加えるか（EXP-0060）。
    pub use_see_hand_value: bool,
    /// 中断した反復深化で完了済みの手の改善を採用するか。
    pub use_partial_root: bool,
    /// 幅ゼロ探索でα超過が確定した手（再探索中断）も採用するか。
    /// use_partial_root が真のときだけ意味を持つ。
    pub use_partial_root_lower_bound: bool,
    /// 静止探索入口で駒打ちによる詰み1手を検出するか（候補E）。
    pub use_qsearch_mate1_drop: bool,
    /// 詰み1手検出を行う相手玉の安全な逃げ場の上限。
    /// use_qsearch_mate1_drop が真のときだけ意味を持つ。
    pub qsearch_mate1_safe_limit: i32,
    /// 静止探索入口で盤上駒の移動による詰み1手も検出するか
    /// （ラウンド44候補1、EXP-0054）。
    pub use_qsearch_mate1_board: bool,
    /// 盤上駒詰み1手検出を行う相手玉の安全な逃げ場の上限。
    /// use_qsearch_mate1_board が真のときだけ意味を持つ。
    pub qsearch_mate1_board_safe_limit: i32,
    /// 駒打ち詰み1手検出で持ち駒条件（金・銀・桂の持ち駒がある
    /// こと）を外すか（ラウンド46候補1(a) V9、EXP-0056）。
    /// use_qsearch_mate1_drop が真のときだけ意味を持つ。
    pub qsearch_mate1_drop_any_hand: bool,
    /// 盤上駒詰み1手検出で候補とする移動先の、相手玉からの
    /// 距離（チェビシェフ距離）の上限（V9では1、それ以前は2）。
    /// use_qsearch_mate1_board が真のときだけ意味を持つ。
    pub qsearch_mate1_board_radius: i32,
    /// LMP（後期静かな手打ち切り）を使うか（ラウンド50候補）。
    pub use_lmp: bool,
    /// 静止探索専用の置換表を使うか（ラウンド51候補、EXP-0062）。
    pub use_qsearch_tt: bool,
    /// 静止探索でSEE≤-200かつ王手にならない取る手を省略するか
    /// （ラウンド51候補S2、EXP-0062）。
    pub use_qsearch_see_prune: bool,
    /// 履歴表のキーを（手番, 駒種, 移動先）に分離し、上限で飽和
    /// させ、探索開始時に半減するか（ラウンド57候補、EXP-0068）。
    pub use_history_key_split: bool,
    /// TT保存深さと置換比較を王手延長前の名目深さで行うか
    /// （ラウンド57候補、EXP-0068。定義はEXP-0059）。
    pub use_tt_nominal_depth: bool,
}

impl SearchConfig {
    /// 最も弱い段階（初期構成）の設定。
    const BASE: SearchConfig = SearchConfig {
        use_nmp: false,
        use_lmr: false,
        use_see_ordering: false,
        demote_losing_captures: false,
        use_root_prev_best: false,
        use_drop_lmr: false,
        use_see_promotion_gain: false,
        use_see_hand_value: false,
        use_partial_root: false,
        use_partial_root_lower_bound: false,
        use_qsearch_mate1_drop: false,
        qsearch_mate1_safe_limit: 2,
        use_qsearch_mate1_board: false,
        qsearch_mate1_board_safe_limit: 1,
        qsearch_mate1_drop_any_hand: false,
        qsearch_mate1_board_radius: 2,
        use_lmp: false,
        use_qsearch_tt: false,
        use_qsearch_see_prune: false,
        use_history_key_split: false,
        use_tt_nominal_depth: false,
    };
}

/// 段階に紐付く評価器の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LevelEvaluator {
    /// 手作り評価（evaluate.rs）。
    Handcrafted,
    /// 量子化NNUE評価。重みファイル名を持ち、エンジンは
    /// 実行ファイルの隣（またはカレントディレクトリ）から
    /// その名前のファイルを探す。見つからなければ手作り
    /// 評価にフォールバックする。採用された重みは
    /// リポジトリの weights/ に同じ名前で置く（ADR-0014）。
    QuantizedNnue(&'static str),
}

/// 強さの段階の定義。探索の構成と評価器の組が、その段階の
/// 凍結された構成である。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DifficultyLevel {
    pub search: SearchConfig,
    pub evaluator: LevelEvaluator,
}

/// Difficulty の段階定義。添字+1がレベル（Lv1〜）に対応する。
/// 段階の定義はこの表が唯一の置き場所で、USI の選択肢もここから
/// 生成する。
///
/// 段階はこのエンジンが強くなってきた歴史に1つずつ対応する。
/// 方針: 新しい最強構成を採用したら、既存の行は変更せず、末尾に
/// 1行追加して次のレベルにする。探索の構成は BASE からの上書きで
/// 書くため、その段階で何が加わったかが行から読み取れる。全項目を
/// 指定する行でも `..SearchConfig::BASE` を省かない（表記の統一と、
/// 将来項目が増えたときに BASE の値を引き継ぐため）。そのため
/// needless_update の警告は意図的に抑止する。
#[allow(clippy::needless_update)]
pub static DIFFICULTY_LEVELS: &[DifficultyLevel] = &[
    // Lv1: 初期構成（並び替えはMVV-LVA、剪定なし）
    DifficultyLevel {
        search: SearchConfig::BASE,
        evaluator: LevelEvaluator::Handcrafted,
    },
    // Lv2: ヌルムーブ剪定を追加
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::Handcrafted,
    },
    // Lv3: LMR（後期手削減）を追加
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::Handcrafted,
    },
    // Lv4: 取る手の並び替えにSEEを導入
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::Handcrafted,
    },
    // Lv5: SEEが負の取る手の格下げを追加（手作り評価の最強構成）
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::Handcrafted,
    },
    // Lv6: 量子化NNUE評価（Stage 3の重み、EXP-0020で採用）。
    // 探索の構成はLv5と同じ。重みファイルが読み込めない場合は
    // 手作り評価にフォールバックし、Lv5と同じ挙動になる。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv6.json"),
    },
    // Lv7: 量子化NNUE評価（Lv6自身のラベルでファインチューニングした
    // 重み、EXP-0023で採用）。探索の構成はLv6と同じ。重みファイルが
    // 読み込めない場合は手作り評価にフォールバックする。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv7.json"),
    },
    // Lv8: 量子化NNUE評価（第1層の幅128の重み、EXP-0025で採用）。
    // 探索の構成はLv7と同じ。重みファイルが読み込めない場合は
    // 手作り評価にフォールバックする。幅128は推論高速化
    // （AVX2尾部）の後に300ms判定でLv7へ勝ち越して採用された。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv8.json"),
    },
    // Lv9: 量子化NNUE評価（Lv8自身のラベルでファインチューニング
    // した幅128の重み、EXP-0028で採用）。探索の構成はLv8と同じ。
    // 重みファイルが読み込めない場合は手作り評価にフォール
    // バックする。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv9.json"),
    },
    // Lv10: 量子化NNUE評価（Lv9自身の自己対局データで
    // ファインチューニングした幅128の重み、EXP-0029で採用）。
    // 探索の構成はLv9と同じ。重みファイルが読み込めない場合は
    // 手作り評価にフォールバックする。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv10.json"),
    },
    // Lv11: 量子化NNUE評価（第1層の幅を256に拡張し、Lv10教師の
    // ラベルでファインチューニングした重み、EXP-0034で採用）。
    // 探索の構成はLv10と同じ。重みファイルが読み込めない場合は
    // 手作り評価にフォールバックする。初期化はLv10の重みを
    // 関数保存的に幅256へ拡張したもの（新規ユニットは初期状態で
    // 寄与ゼロ）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv11.json"),
    },
    // Lv12: 量子化NNUE評価（幅256のまま、Lv11自身が30kノードで
    // ラベル付けした500万局面コーパスでファインチューニングした
    // 重み、EXP-0041で採用）。探索の構成はLv11と同じ。重み
    // ファイルが読み込めない場合は手作り評価にフォールバックする。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv12.json"),
    },
    // Lv13: 量子化NNUE評価（Lv12重みを初期値に、500万局面コーパスで
    // 教師スコアと実際の勝敗を勝率空間で混ぜたWDL損失（λ=1/3、
    // scale=1400）でファインチューニングした重み、EXP-0042で採用）。
    // 探索の構成はLv12と同じ。重みファイルが読み込めない場合は
    // 手作り評価にフォールバックする。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv13.json"),
    },
    // Lv14: 探索の小改良（ラウンド36、EXP-0045で判定）。反復深化の
    // 前深さ最善手をルート手順序付けの先頭に置く。評価器はLv13と
    // 同じ重み（nnue_weights_lv14.json はLv13重みのコピー）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv14.json"),
    },
    // Lv15: 棄却済み小改善2件の束ね（ラウンド42、EXP-0051で採用）。
    // 王手にならない駒打ちのLMR対象化（EXP-0050、推定+11）と
    // SEE成り増分（EXP-0049、推定+7）を同時に入れる。評価器は
    // Lv14と同じ重み（nnue_weights_lv15.json はLv14重みのコピー）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv15.json"),
    },
    // Lv16（ラウンド43、EXP-0053で採用）: 静止探索入口の
    // 駒打ち詰み1手検出（候補E、推奨設計）。評価器はLv15と同じ
    // 重み（nnue_weights_lv16.json はLv15重みのコピー）。
    // 棄却された場合はこの行ごと差し戻す。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 2,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv16.json"),
    },
    // Lv17（ラウンド44、EXP-0054で採用）: 静止探索入口の
    // 盤上駒詰み1手検出を追加（候補1）。評価器はLv16と同じ重み
    // （nnue_weights_lv17.json はLv16重みのコピー）。
    // 棄却された場合はこの行ごと差し戻す。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 2,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 1,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv17.json"),
    },
    // Lv18（ラウンド46候補1(a) V9、EXP-0056で採用）:
    // 静止探索入口の詰み1手検出を緩和する。打ち手は持ち駒条件を
    // 撤廃し安全な逃げ場3以下、盤上駒は逃げ場2以下・移動先は
    // 相手玉から距離1以内。評価器はLv17と同じ重み
    // （nnue_weights_lv18.json はLv17重みのコピー）。
    // 棄却された場合はこの行ごと差し戻す。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv18.json"),
    },
    // Lv19（ラウンド49、EXP-0060で採用）: 中断反復の完了手
    // 利用（候補B）とSEE持ち駒価値の束ね。評価器はLv18と同じ重み
    // （nnue_weights_lv19.json はLv18重みのコピー）。
    // 棄却された場合はこの行ごと差し戻す。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv19.json"),
    },
    // Lv20（ラウンド50分岐A、EXP-0061で採用）:
    // LMP（後期静かな手打ち切り、閾値8）を追加。評価器はLv19と
    // 同じ重み（nnue_weights_lv20.json はLv19重みのコピー）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            use_lmp: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv20.json"),
    },
    // Lv21（ラウンド51分岐2、EXP-0062で採用）:
    // 静止探索TTとS2（静止探索でSEE≤-200かつ王手にならない
    // 取る手の省略）の束ね。評価器はLv20と同じ重み
    // （nnue_weights_lv21.json はLv20重みのコピー）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            use_lmp: true,
            use_qsearch_tt: true,
            use_qsearch_see_prune: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv21.json"),
    },
    // Lv22（ラウンド55、EXP-0066で採用。現在の最強）:
    // NNUE分布更新。探索構成はLv21と同一で、Lv21自己対局の
    // 新規500万局面でWDL学習（scale 1050）した新しい重み。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            use_lmp: true,
            use_qsearch_tt: true,
            use_qsearch_see_prune: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv22.json"),
    },
    // Lv23（ラウンド57、EXP-0068採用）:
    // 履歴キー分離＋スケール上限＋探索ごとの半減と、TT保存深さ
    // 整合化（EXP-0059定義）の束ね。評価器はLv22と同じ重み
    // （nnue_weights_lv23.json はLv22重みのコピー）。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            use_lmp: true,
            use_qsearch_tt: true,
            use_qsearch_see_prune: true,
            use_history_key_split: true,
            use_tt_nominal_depth: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv23.json"),
    },
    // Lv24（ラウンド58、EXP-0069採用）: 探索構成はLv23と同一で、
    // Lv23自己対局500万局面級をquiet Q1選別（334.8万局面）し
    // λ=1/6・scale 1010で再学習した新しい重み。
    DifficultyLevel {
        search: SearchConfig {
            use_nmp: true,
            use_lmr: true,
            use_see_ordering: true,
            demote_losing_captures: true,
            use_root_prev_best: true,
            use_drop_lmr: true,
            use_see_promotion_gain: true,
            use_see_hand_value: true,
            use_partial_root: true,
            use_partial_root_lower_bound: true,
            use_qsearch_mate1_drop: true,
            qsearch_mate1_safe_limit: 3,
            use_qsearch_mate1_board: true,
            qsearch_mate1_board_safe_limit: 2,
            qsearch_mate1_drop_any_hand: true,
            qsearch_mate1_board_radius: 1,
            use_lmp: true,
            use_qsearch_tt: true,
            use_qsearch_see_prune: true,
            use_history_key_split: true,
            use_tt_nominal_depth: true,
            ..SearchConfig::BASE
        },
        evaluator: LevelEvaluator::QuantizedNnue("nnue_weights_lv24.json"),
    },
];

/// 段階の総数（= 現在の最強のレベル）。
pub fn difficulty_count() -> i32 {
    DIFFICULTY_LEVELS.len() as i32
}

/// レベルに対応する段階定義を返す。
/// 範囲外のレベルは最も近い段階に丸める。
pub fn difficulty_level(level: i32) -> DifficultyLevel {
    let idx = (level.clamp(1, difficulty_count()) - 1) as usize;
    DIFFICULTY_LEVELS[idx]
}

/// レベルに対応する探索の構成を返す。
/// 範囲外のレベルは最も近い段階に丸める。
pub fn difficulty_config(level: i32) -> SearchConfig {
    difficulty_level(level).search
}

/// 反復深化の1深さ分の探索情報（USI の info 行の材料）。
pub struct SearchInfo {
    /// 完了した探索深さ。
    pub depth: i32,
    /// ここまでの探索ノード数。
    pub nodes: u64,
    /// 手番視点の評価値。詰み筋では MATE_SCORE 付近の値になる。
    pub score: i32,
    /// 読み筋（最善手から置換表を辿った手の列）。
    pub pv: Vec<u16>,
}

/// 読み筋の手が局面に対して最低限もっともらしいかを見る。
///
/// 置換表のハッシュ全一致が前提のため、完全な合法性判定は
/// しない（合法手生成は読み筋表示には高くつく）。衝突時に
/// 盤面を壊す手だけを安く弾くための検査である。
fn pv_move_plausible(board: &Board, m: u16) -> bool {
    let to = move_to_sq(m);
    if move_is_drop(m) {
        let idx = hand_index(move_drop_type(m));
        idx >= 0
            && board.squares[to] == 0
            && board.hands[if board.turn == SENTE { 0 } else { 1 }][idx as usize] > 0
    } else {
        let from = move_from_sq(m) as usize;
        let mover = board.squares[from];
        mover != 0 && mover.signum() == board.turn && board.squares[to].signum() != board.turn
    }
}

/// 分離履歴表の要素数（手番2×駒種14×移動先81）。
const HISTORY_SPLIT_SIZE: usize = 2 * 14 * 81;

/// 分離履歴値の上限。追い越し実測最大21,420（1対局蓄積）の
/// 約2.3倍で通常の蓄積を切り捨てず、成り加点100,000・キラー
/// 加点1,000,000を下回るため、履歴が順序付けの設計スケールを
/// 追い越すことは構造的に起きない（EXP-0068）。
const HISTORY_SPLIT_CAP: i32 = 50_000;

// 上限が成り加点100,000を下回ることをコンパイル時に保証する。
const _: () = assert!(HISTORY_SPLIT_CAP < 100_000);

/// 分離履歴表の添字を（手番, 駒種, 移動先）から返す。
///
/// 合法手経路が前提で、turn は SENTE/GOTE、piece_type は
/// 1〜14（符号は手番側の駒ならどちらでもよい）、to は 0〜80。
/// 範囲外は別キーへの静かな衝突になるため、debug ビルドでは
/// assert で落とす。本番の clamp / min は速度のため残す。
fn history_split_index(turn: i8, piece_type: i8, to: usize) -> usize {
    debug_assert!(turn == SENTE || turn == crate::board::GOTE, "turn={turn}");
    debug_assert!(
        (1..=14).contains(&piece_type.abs()),
        "piece_type={piece_type}"
    );
    debug_assert!(to < 81, "to={to}");
    let turn_idx = if turn == SENTE { 0 } else { 1 };
    let piece_idx = (piece_type.abs() - 1).clamp(0, 13) as usize;
    (turn_idx * 14 + piece_idx) * 81 + to.min(80)
}

/// 手を指す駒種を返す。打ち手は打つ駒種、盤上手は移動元の駒種
/// （成り前。成駒は成駒種のまま）。
fn history_piece_type(board: &Board, m: u16) -> i8 {
    if move_is_drop(m) {
        move_drop_type(m)
    } else {
        board.squares[move_from_sq(m) as usize].abs()
    }
}

/// 順序付けに使う履歴加点を表から直接返す。move_picker の
/// クロージャから確保なしで呼ぶため、Searcher を借りず表と
/// 構成だけを受ける。候補構成では分離表、既存段階では従来表。
fn history_bonus_of(
    config: &SearchConfig,
    history: &[i32],
    history_split: &[i32],
    board: &Board,
    m: u16,
) -> i64 {
    if config.use_history_key_split {
        history_split[history_split_index(board.turn, history_piece_type(board, m), move_to_sq(m))]
            as i64
    } else {
        history[m as usize] as i64
    }
}

/// TTへ保存する深さを返す。use_tt_nominal_depth のときは王手
/// 延長前の名目深さ、そうでなければ従来どおり延長後の深さ
/// （EXP-0059凍結定義。探索深さ自体は変えない）。
fn tt_store_depth(config: &SearchConfig, nominal_depth: i32, extended_depth: i32) -> i32 {
    if config.use_tt_nominal_depth {
        nominal_depth
    } else {
        extended_depth
    }
}

/// 探索器。局面を渡して最善手と評価値を得る。
pub struct Searcher {
    tt: Vec<TTEntry>,
    /// 静止探索専用の置換表（通常TTと分離、EXP-0062凍結定義）。
    /// 深さ0・手なし固定で、寿命は通常TTと同じく探索間で消去
    /// しない。フラグ無効の段階では読み書きしない。
    qtt: Vec<TTEntry>,
    killers: Vec<[u16; 2]>,
    history: Vec<i32>,
    /// 分離履歴表（EXP-0068候補）。フラグ無効の段階では読み書き
    /// しない。寿命は従来履歴と同じく探索間で消去せず、候補構成
    /// では探索開始時に半減する。
    history_split: Vec<i32>,
    /// 探索したノード数（直近の search_bestmove の分）。
    pub nodes: u64,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    evaluator: Evaluator,
    /// NNUE用アキュムレータのスタック。探索の深さに対応する。
    acc_stack: Vec<Vec<i32>>,
    /// 使い終わったアキュムレータバッファの再利用プール。
    /// 着手ごとに新規確保すると割り当てが律速になるため、
    /// pop したバッファはここへ戻して使い回す。
    acc_pool: Vec<Vec<i32>>,
    /// 探索の構成（Difficulty の段階で切り替わる）。
    pub config: SearchConfig,
    /// 直近の探索で中断反復の暫定結果があった場合の記録
    /// （診断用。本体は返却手の決定にだけ使う）。
    pub partial_root_diag: Option<PartialRootDiag>,
}

/// 中断した反復深化の暫定結果の記録。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartialRootDiag {
    /// 暫定最善手。
    pub candidate: Option<u16>,
    /// 暫定スコア（下限確定の場合は確定している下限）。
    pub candidate_score: i32,
    /// 前深さ最善手のこの深さでの再評価値（完了していなければNone）。
    pub prev_best_score: Option<i32>,
    /// 下限確定のみ（幅ゼロ超過＋再探索中断）かどうか。
    pub lower_bound_only: bool,
    /// 採用条件を満たして返却手に採用されたかどうか。
    pub adopted: bool,
}

impl Default for Searcher {
    /// 置換表と統計、手の並び替え用の履歴を初期化する。
    fn default() -> Self {
        Searcher {
            tt: vec![TTEntry::EMPTY; TT_SIZE],
            qtt: vec![TTEntry::EMPTY; TT_SIZE],
            killers: Vec::new(),
            history: vec![0; 65536],
            history_split: vec![0; HISTORY_SPLIT_SIZE],
            nodes: 0,
            deadline: None,
            node_limit: None,
            evaluator: Evaluator::Handcrafted,
            acc_stack: Vec::new(),
            acc_pool: Vec::new(),
            config: difficulty_config(difficulty_count()),
            partial_root_diag: None,
        }
    }
}

/// LMPで探索する静かな手の順位の上限（EXP-0061で固定した閾値8。
/// 9番目以降の静かな手を剪定する）。
const LMP_QUIET_THRESHOLD: i32 = 8;

/// LMP（後期静かな手打ち切り）でこの手を剪定してよいかを判定する。
///
/// 適用条件はEXP-0061の主集合どおり: 名目深さ1-2、非王手、非PV
/// （ノード入口の窓 beta - alpha_orig == 1）。quiet_rank はその
/// ノードで探索した静かな手（取る手でなく、成りでなく、着手後に
/// 王手にならない手。駒打ちを含む）の中での通し番号で、閾値を
/// 超えたら剪定する。alpha更新後条件は入れない（ゼロ窓では
/// alpha更新時点で探索が終わるため、入れると剪定がゼロになる）。
fn lmp_should_prune(
    config: &SearchConfig,
    depth: i32,
    in_check: bool,
    beta: i32,
    alpha_orig: i32,
    quiet_rank: i32,
) -> bool {
    config.use_lmp
        && (1..=2).contains(&depth)
        && !in_check
        && beta - alpha_orig == 1
        && quiet_rank > LMP_QUIET_THRESHOLD
}

/// S2（静止探索SEE負手省略）で省略するSEEの上限（EXP-0062で
/// 固定した閾値-200。この値以下の取る手を省略する）。
const QSEARCH_SEE_PRUNE_THRESHOLD: i32 = -200;

/// S2でこの取る手を省略してよいかを判定する。
///
/// 適用条件はEXP-0062分岐2の凍結定義どおり: 静止探索の非王手枝
/// で、取る手のSEE（現行構成のSEE。候補構成では成り増分と
/// 持ち駒価値を含む）が閾値以下で、着手後に相手玉へ王手に
/// ならない手だけを省略する。王手になる手はalpha更新の大半を
/// 占めるため対象から外す（影診断で確認済み）。
fn qsearch_see_prune_should_skip(config: &SearchConfig, see: i32, checking: bool) -> bool {
    config.use_qsearch_see_prune && see <= QSEARCH_SEE_PRUNE_THRESHOLD && !checking
}

/// 構成に応じたSEE定義で取る手 m を評価する。
///
/// 並び替え（MovePicker）とS2の省略判定で同じ定義を使うための
/// 共通入口。候補構成（Lv21）では成り増分と持ち駒価値を含む
/// SEEになり、影診断の定義と一致する。
fn config_see(board: &Board, m: u16, config: &SearchConfig) -> i32 {
    if config.use_see_hand_value {
        see_with_hand_value(board, m)
    } else if config.use_see_promotion_gain {
        see_with_promotion_gain(board, m)
    } else {
        see(board, m)
    }
}

/// 中断反復の暫定最善手を採用してよいかを判定する。
///
/// 前深さ最善手の再評価が完了していて、暫定最善手がそれを厳密に
/// 上回る場合だけ採用する。下限確定のみの暫定手は、設定で許可
/// された場合だけ採用する。
fn partial_root_adopt(
    config: &SearchConfig,
    prev_best: Option<u16>,
    candidate: Option<u16>,
    candidate_score: i32,
    prev_best_score: Option<i32>,
    lower_bound_only: bool,
) -> bool {
    config.use_partial_root
        && prev_best.is_some()
        && prev_best_score.is_some()
        && candidate.is_some()
        && candidate != prev_best
        && candidate_score > prev_best_score.unwrap()
        && (!lower_bound_only || config.use_partial_root_lower_bound)
}

/// ルート探索1反復分の結果。
struct RootOutcome {
    /// 反復全体が完了したかどうか。
    completed: bool,
    /// 最善手（中断時は完了済みの手の中の暫定最善手）。
    best_move: Option<u16>,
    /// 最善手の評価値（下限確定のみの場合は確定している下限）。
    best_score: i32,
    /// 前深さ最善手のこの深さでの再評価値（完了していなければNone）。
    prev_best_score: Option<i32>,
    /// 暫定最善手が下限確定のみ（幅ゼロ超過＋再探索中断）かどうか。
    lower_bound_only: bool,
}

/// 段階的順序付けの候補1件。bound は正確なスコア、または
/// SEE未計算の取る手ではその上限。exact が偽の間は上限で並ぶ。
struct PickerItem {
    bound: i64,
    exact: bool,
    idx: u32,
    m: u16,
    extra: i64,
}

/// 段階的順序付けの選択器（ラウンド47段階0）。
///
/// 上限最大の候補が正確なスコアを持つ時点で、残りの正確な
/// スコアはその上限以下であり、同点でも元の順序でその候補が
/// 先に来るため、従来の全手ソートの先頭と一致することが
/// 保証される。SEE未計算の候補は、その場でSEEを計算する。
struct MovePicker {
    items: Vec<PickerItem>,
}

impl MovePicker {
    /// 次の手を返す。board は選択器を作った局面（子探索から
    /// 戻った状態）であること。SEEの遅延計算に使う。
    fn next(&mut self, board: &Board, config: SearchConfig) -> Option<u16> {
        loop {
            // 上限最大の候補を探す。同点は元の列で先のものを優先
            // する（安定ソートと一致させる）。
            let mut best: Option<usize> = None;
            for (i, item) in self.items.iter().enumerate() {
                let better = match best {
                    None => true,
                    Some(b) => {
                        item.bound > self.items[b].bound
                            || (item.bound == self.items[b].bound && item.idx < self.items[b].idx)
                    }
                };
                if better {
                    best = Some(i);
                }
            }
            let best = best?;
            if self.items[best].exact {
                return Some(self.items.swap_remove(best).m);
            }
            // 上限最大の候補がSEE未計算なら、その場で計算して
            // 正確なスコアに置き換え、最大の取り直しを行う。
            let item = &mut self.items[best];
            let s = config_see(board, item.m, &config) as i64;
            item.bound = if s >= 0 || !config.demote_losing_captures {
                item.extra + 10_000_000 + s * 16
            } else {
                item.extra + s * 16
            };
            item.exact = true;
        }
    }
}

impl Searcher {
    /// 評価関数の種別を差し替える。
    pub fn set_evaluator(&mut self, evaluator: Evaluator) {
        self.evaluator = evaluator;
    }

    /// プールからバッファを取り出し、スタック最上段の複製で満たして返す。
    fn acc_clone_top(&mut self) -> Vec<i32> {
        let mut buf = self.acc_pool.pop().unwrap_or_default();
        buf.clear();
        buf.extend_from_slice(self.acc_stack.last().unwrap());
        buf
    }

    /// アキュムレータの内容をプールのバッファへ複製してスタックへ積む。
    fn acc_push_copy(&mut self, acc: &[i32]) {
        let mut buf = self.acc_pool.pop().unwrap_or_default();
        buf.clear();
        buf.extend_from_slice(acc);
        self.acc_stack.push(buf);
    }

    /// スタック最上段を取り除き、バッファをプールへ戻す。
    fn acc_pop(&mut self) {
        if let Some(buf) = self.acc_stack.pop() {
            self.acc_pool.push(buf);
        }
    }

    /// NNUE の重みファイルを読み込み、評価器として設定する。
    ///
    /// 教師データ生成ツール（gen / relabel）が USI エンジンと
    /// 同じ評価器で対局・ラベル付けするための入口。quantized_tail
    /// が真なら尾部量子化（Difficulty の NNUE 段階と同じ推論）、
    /// 偽なら f32 推論になる。
    pub fn load_nnue(&mut self, path: &str, quantized_tail: bool) -> Result<(), String> {
        let net = Network::load(path)?;
        let mut infer = InferenceNet::from_network(&net);
        if quantized_tail {
            infer.enable_quantized_tail();
        }
        self.set_evaluator(Evaluator::Nnue(Box::new(infer)));
        Ok(())
    }

    /// 強さの段階（USIオプション Difficulty）を適用する。
    ///
    /// 段階と構成の対応は DIFFICULTY_LEVELS が持ち、ここでは
    /// 対応する構成を引いて差し替えるだけにする。
    pub fn apply_difficulty(&mut self, level: i32) {
        self.config = difficulty_config(level);
    }

    /// 局面を先手視点で評価する（設定された評価関数による）。
    ///
    /// NNUEの場合はアキュムレータスタックの最上段から計算する。
    fn eval(&self, board: &Board) -> i32 {
        match &self.evaluator {
            Evaluator::Handcrafted => evaluate(board),
            Evaluator::Nnue(net) => match self.acc_stack.last() {
                Some(acc) => net.forward_acc_q(acc).round() as i32,
                None => net.forward_acc_q(&net.accumulate_q(board)).round() as i32,
            },
        }
    }

    /// アキュムレータを維持しながら着手する。
    ///
    /// NNUE使用時、動いた駒と持ち駒の増減に関わる特徴だけを差分で
    /// 更新する。玉が動いた視点は相対位置が全て変わるため、その
    /// 半分だけ着手後の盤面から計算し直す。手作り評価では盤面のみ。
    fn do_move(&mut self, board: &mut Board, m: u16) {
        if !matches!(self.evaluator, Evaluator::Nnue(_)) {
            board.make_move(m);
            return;
        }
        let mut acc = self.acc_clone_top();
        let Evaluator::Nnue(net) = &self.evaluator else {
            unreachable!()
        };
        let color = board.turn;
        let from = move_from_sq(m);
        let to = move_to_sq(m);
        let is_drop = move_is_drop(m);
        let captured = if is_drop { 0 } else { board.squares[to] };
        let mover = if is_drop {
            move_drop_type(m) * color
        } else {
            board.squares[from as usize]
        };
        let king_move = mover.abs() == KING;
        // 両視点の更新列を先に集め、使う重み行を先読みしてから
        // まとめて適用する（適用中のメモリ待ちを隠すため）。
        let mut updates_buf = [[(0usize, 0i32); 5]; 2];
        let mut updates_len = [0usize; 2];
        for (pi, perspective) in [SENTE, -SENTE].into_iter().enumerate() {
            if king_move && perspective == color {
                continue;
            }
            let king_sq = board.king_square(perspective);
            // この視点の半分への更新を集め、1パスでまとめて適用
            // する（最大で移動元・取った駒・持ち駒増減2件・
            // 移動先の5件）。
            let updates = &mut updates_buf[pi];
            let mut n_updates = 0;
            if !is_drop && !king_move {
                let f = piece_feature(perspective, king_sq, from as usize, mover);
                updates[n_updates] = (f, -1);
                n_updates += 1;
            }
            if captured != 0 {
                let f = piece_feature(perspective, king_sq, to, captured);
                updates[n_updates] = (f, -1);
                n_updates += 1;
                let demoted = demote_to(captured.abs());
                let base = if demoted != 0 {
                    demoted
                } else {
                    captured.abs()
                };
                if let Some(order) = hand_order(base) {
                    let is_enemy = color != perspective;
                    let pre = board.hands[if color == SENTE { 0 } else { 1 }]
                        [hand_index(base) as usize] as usize;
                    if pre >= 1 {
                        let f = hand_feature(perspective, is_enemy, order, pre);
                        updates[n_updates] = (f, -1);
                        n_updates += 1;
                    }
                    let f = hand_feature(perspective, is_enemy, order, pre + 1);
                    updates[n_updates] = (f, 1);
                    n_updates += 1;
                }
            }
            if is_drop {
                let base = mover.abs();
                if let Some(order) = hand_order(base) {
                    let is_enemy = color != perspective;
                    let pre = board.hands[if color == SENTE { 0 } else { 1 }]
                        [hand_index(base) as usize] as usize;
                    let f = hand_feature(perspective, is_enemy, order, pre);
                    updates[n_updates] = (f, -1);
                    n_updates += 1;
                    if pre >= 2 {
                        let f = hand_feature(perspective, is_enemy, order, pre - 1);
                        updates[n_updates] = (f, 1);
                        n_updates += 1;
                    }
                }
            }
            if !king_move {
                let placed = if move_is_promotion(m) {
                    promote_to(mover.abs()) * color
                } else {
                    mover
                };
                let f = piece_feature(perspective, king_sq, to, placed);
                updates[n_updates] = (f, 1);
                n_updates += 1;
            }
            updates_len[pi] = n_updates;
        }
        for (pi, updates) in updates_buf.iter().enumerate() {
            net.prefetch_acc_rows(&updates[..updates_len[pi]]);
        }
        for (pi, perspective) in [SENTE, -SENTE].into_iter().enumerate() {
            let n_updates = updates_len[pi];
            if n_updates == 0 {
                continue;
            }
            let offset = if perspective == SENTE { 0 } else { net.l1() };
            net.acc_apply_q(&mut acc, offset, &updates_buf[pi][..n_updates]);
        }
        board.make_move(m);
        if king_move {
            let half = net.refresh_half_q(board, color);
            let l1 = net.l1();
            let offset = if color == SENTE { 0 } else { l1 };
            acc[offset..offset + l1].copy_from_slice(&half);
        }
        self.acc_stack.push(acc);
    }

    /// アキュムレータを維持しながらヌルムーブする（特徴は不変）。
    fn do_null(&mut self, board: &mut Board) {
        board.make_null_move();
        if let Evaluator::Nnue(_) = self.evaluator {
            let top = self.acc_clone_top();
            self.acc_stack.push(top);
        }
    }

    /// do_move / do_null を取り消す。
    fn undo_move(&mut self, board: &mut Board) {
        board.unmake_move();
        if let Evaluator::Nnue(_) = self.evaluator {
            self.acc_pop();
        }
    }

    /// 局面を先手視点で静的評価する（設定された評価関数による）。
    ///
    /// デバッグ用 eval コマンドと検証ツール向け。探索中の
    /// アキュムレータには依存しない。
    pub fn static_evaluate(&self, board: &Board) -> i32 {
        self.eval(board)
    }

    /// 反復深化で最善手を探し、(手, 手番視点の評価値) を返す。
    ///
    /// 合法手がない場合は (None, -MATE_SCORE) を、入玉宣言可能な
    /// 場合は (None, MATE_SCORE) を返す。
    /// 時間またはノード数の制限に達した場合は、完了した深さの結果を使う。
    /// 制限で打ち切られた場合も、引数の盤面は元の状態のまま返る。
    pub fn search_bestmove(
        &mut self,
        board: &mut Board,
        max_depth: i32,
        time_limit: Option<f64>,
        node_limit: Option<u64>,
    ) -> (Option<u16>, i32) {
        self.search_bestmove_with_info(board, max_depth, time_limit, node_limit, &mut |_| {})
    }

    /// search_bestmove と同じだが、反復深化の各深さが完了するたびに
    /// info コールバックへ探索情報を渡す（USI の info 行用）。
    pub fn search_bestmove_with_info(
        &mut self,
        board: &mut Board,
        max_depth: i32,
        time_limit: Option<f64>,
        node_limit: Option<u64>,
        info: &mut dyn FnMut(&SearchInfo),
    ) -> (Option<u16>, i32) {
        self.nodes = 0;
        self.killers.clear();
        self.decay_history_split();
        self.partial_root_diag = None;
        self.deadline = time_limit.map(|sec| Instant::now() + Duration::from_secs_f64(sec));
        self.node_limit = node_limit;
        // 入玉宣言可能な局面はその時点で勝ちであり、指し手は
        // 存在しない。手なしと詰み値を返し、USI側は bestmove win
        // に変換する。
        board.resolve_check_history();
        if board.can_declare_nyugyoku() {
            return (None, MATE_SCORE);
        }
        let legal = board.legal_moves();
        if legal.is_empty() {
            return (None, -MATE_SCORE);
        }
        let root_acc = match &self.evaluator {
            Evaluator::Nnue(net) => Some(net.accumulate_q(board)),
            Evaluator::Handcrafted => None,
        };
        if let Some(acc) = &root_acc {
            self.acc_push_copy(acc);
        }
        let mut best_move = Some(legal[0]);
        let mut best_score = -INF;
        let mut prev_best = None;
        for depth in 1..=max_depth {
            let outcome = self.search_root(board, depth, prev_best);
            if outcome.completed {
                if outcome.best_move.is_some() {
                    best_move = outcome.best_move;
                    best_score = outcome.best_score;
                    prev_best = outcome.best_move;
                }
                info(&SearchInfo {
                    depth,
                    nodes: self.nodes,
                    score: best_score,
                    pv: self.extract_pv(board, best_move, depth),
                });
            } else {
                // 中断した反復: 完了済みの手の中で前深さ最善手を
                // 厳密に上回る改善が確定していれば、設定に応じて
                // 採用する。infoは発行しない（未完了の深さを完了
                // として報告しないため）。
                let adopt = partial_root_adopt(
                    &self.config,
                    prev_best,
                    outcome.best_move,
                    outcome.best_score,
                    outcome.prev_best_score,
                    outcome.lower_bound_only,
                );
                self.partial_root_diag = Some(PartialRootDiag {
                    candidate: outcome.best_move,
                    candidate_score: outcome.best_score,
                    prev_best_score: outcome.prev_best_score,
                    lower_bound_only: outcome.lower_bound_only,
                    adopted: adopt,
                });
                if adopt {
                    best_move = outcome.best_move;
                    best_score = outcome.best_score;
                }
                break;
            }
            if best_score.abs() > MATE_SCORE - 1000 {
                break;
            }
        }
        if root_acc.is_some() {
            self.acc_pop();
        }
        (best_move, best_score)
    }

    /// 読み筋を取り出す。先頭は探索で決まった最善手で、続きは
    /// 置換表の最善手を辿る（ルート局面自体は置換表に保存
    /// されないため）。
    ///
    /// 盤面のコピー上で辿るため、探索状態には影響しない。
    /// 置換表にない・衝突している・合法でない手に当たったら
    /// そこで止める。同一局面の繰り返しでも止める。
    fn extract_pv(&self, board: &Board, first: Option<u16>, max_len: i32) -> Vec<u16> {
        let mut pv = Vec::new();
        let mut pos = board.clone();
        if let Some(m) = first {
            pv.push(m);
            pos.make_move(m);
        }
        let mut seen = std::collections::HashSet::new();
        while (pv.len() as i32) < max_len && seen.insert(pos.hash) {
            let slot = &self.tt[(pos.hash & TT_MASK) as usize];
            if slot.hash != pos.hash || slot.best_move == 0 {
                break;
            }
            let m = slot.best_move;
            if !pv_move_plausible(&pos, m) {
                break;
            }
            pv.push(m);
            pos.make_move(m);
        }
        pv
    }

    /// 制限に達していたら Timeout を返す。
    fn check_limit(&mut self) -> Result<(), Timeout> {
        self.nodes += 1;
        if let Some(limit) = self.node_limit {
            if self.nodes >= limit {
                return Err(Timeout);
            }
        }
        if let Some(deadline) = self.deadline {
            if self.nodes.is_multiple_of(1024) && Instant::now() >= deadline {
                return Err(Timeout);
            }
        }
        Ok(())
    }

    /// ルート局面の手を探索順に並べる。前深さの最善手を使う設定の
    /// ときは、それを置換表手と同じ最優先枠に入れる。
    fn root_moves(&self, board: &mut Board, prev_best: Option<u16>) -> Vec<u16> {
        let legal = board.legal_moves();
        let priority = if self.config.use_root_prev_best {
            prev_best
        } else {
            None
        };
        self.ordered_moves(board, legal, priority, 0)
    }

    /// ルート局面について深さ depth の探索を行い、最善手と評価値を返す。
    ///
    /// 制限到達で中断した場合は completed=false で、完了済みの手の
    /// 中の暫定最善手を返す。幅ゼロ探索でα超過が確定した手の
    /// 再探索が中断した場合は、その手を暫定最善手とし、スコアは
    /// 確定している下限（α+1）を返す。
    fn search_root(
        &mut self,
        board: &mut Board,
        depth: i32,
        prev_best: Option<u16>,
    ) -> RootOutcome {
        let mut alpha = -INF;
        let mut best_move = None;
        let mut best_score = -INF;
        let mut prev_best_score = None;
        let mut first = true;
        let moves = self.root_moves(board, prev_best);
        for m in moves {
            self.do_move(board, m);
            let (result, exceeded) = if first {
                first = false;
                (
                    self.negamax(board, depth - 1, -INF, -alpha, 1, true)
                        .map(|s| -s),
                    false,
                )
            } else {
                match self.negamax(board, depth - 1, -alpha - 1, -alpha, 1, true) {
                    Ok(s) if -s > alpha => (
                        self.negamax(board, depth - 1, -INF, -alpha, 1, true)
                            .map(|s| -s),
                        true,
                    ),
                    other => (other.map(|s| -s), false),
                }
            };
            self.undo_move(board);
            let score = match result {
                Ok(score) => score,
                Err(Timeout) => {
                    if exceeded {
                        // α超過が確定しているため、この手は完了済みの
                        // 全手より良い。再探索はどれだけ良いかを知る
                        // ためだけに必要であり、下限で採用できる。
                        return RootOutcome {
                            completed: false,
                            best_move: Some(m),
                            best_score: alpha + 1,
                            prev_best_score,
                            lower_bound_only: true,
                        };
                    }
                    return RootOutcome {
                        completed: false,
                        best_move,
                        best_score,
                        prev_best_score,
                        lower_bound_only: false,
                    };
                }
            };
            if Some(m) == prev_best {
                prev_best_score = Some(score);
            }
            if score > best_score {
                best_move = Some(m);
                best_score = score;
            }
            if score > alpha {
                alpha = score;
            }
        }
        RootOutcome {
            completed: true,
            best_move,
            best_score,
            prev_best_score,
            lower_bound_only: false,
        }
    }

    /// αβ剪定付きネガマックス探索。手番視点の評価値を返す。
    ///
    /// allow_null が真で条件を満たせば、ヌルムーブ剪定も行う。
    fn negamax(
        &mut self,
        board: &mut Board,
        depth: i32,
        mut alpha: i32,
        beta: i32,
        ply: i32,
        allow_null: bool,
    ) -> Result<i32, Timeout> {
        self.check_limit()?;
        if ply > 0 {
            // 入玉宣言可能な局面は手番側の勝ち。相手の手番で
            // 宣言される筋もこの判定で拾う。宣言は千日手が成立する
            // 前に手番側が行えるため、千日手判定より優先する。
            if board.can_declare_nyugyoku() {
                return Ok(MATE_SCORE - ply);
            }
            if let Some(score) = repetition_score(board, ply) {
                return Ok(score);
            }
        }
        if depth <= 0 {
            return self.quiescence(board, alpha, beta, ply);
        }
        let mut tt_move = None;
        let slot = &self.tt[(board.hash & TT_MASK) as usize];
        if slot.hash == board.hash {
            let e = *slot;
            if i32::from(e.depth) >= depth {
                let tt_value = tt_probe_value(e.value, ply);
                if e.flag == 0 {
                    return Ok(tt_value);
                }
                if e.flag == 1 && tt_value >= beta {
                    return Ok(tt_value);
                }
                if e.flag == 2 && tt_value <= alpha {
                    return Ok(tt_value);
                }
            }
            tt_move = Some(e.best_move);
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Ok(-MATE_SCORE + ply);
        }
        // 子を探索するノードは千日手の循環区間の要素になり得るため、
        // ここで王手状態を確定させる。従来も in_check_now のために
        // 同じ判定をしていた箇所であり、追加コストはない。
        board.resolve_check_history();
        let in_check_now = board
            .check_history
            .last()
            .copied()
            .flatten()
            .unwrap_or(false);
        let nominal_depth = depth;
        let mut depth = depth;
        if in_check_now {
            depth += 1;
        }
        // ヌルムーブ剪定: 手番を渡してもβ以上なら、この局面は十分良い
        // とみなして枝を切る。王手回避が絡む局面と詰み間際は対象外。
        if allow_null
            && self.config.use_nmp
            && !in_check_now
            && ply > 0
            && depth >= 3
            && beta.abs() < MATE_SCORE - 1000
            && board.turn as i32 * self.eval(board) >= beta
        {
            let reduction = 2 + depth / 4;
            self.do_null(board);
            let result = self.negamax(
                board,
                depth - 1 - reduction,
                -beta,
                -beta + 1,
                ply + 1,
                false,
            );
            self.undo_move(board);
            if -result? >= beta {
                return Ok(beta);
            }
        }
        let alpha_orig = alpha;
        let mut best_score = -INF;
        let mut best_move = None;
        let mut first = true;
        let mut move_count = 0;
        let mut quiet_rank = 0;
        // LMP対象ノードでだけ着手後の王手判定と順位付けを行う。
        // 対象外ノード（既存レベル含む）に余分なコストを持ち込まない。
        let lmp_node = lmp_should_prune(
            &self.config,
            depth,
            in_check_now,
            beta,
            alpha_orig,
            LMP_QUIET_THRESHOLD + 1,
        );
        let mut picker = self.move_picker(board, moves, tt_move, ply);
        while let Some(m) = picker.next(board, self.config) {
            move_count += 1;
            // LMR（後期手削減）: 並び替えで後ろの方にある静かな手は、
            // まず浅く探索し、αを超えるようなら通常の深さで探索し直す。
            // 取る手・成る手・王手回避局面は削減しない。打つ手は原則
            // 削減しないが、use_drop_lmr のときは王手にならない駒打ち
            // だけを対象に加える（王手になる打ちは着手後に判定する）。
            let reduce_candidate = self.config.use_lmr
                && !first
                && depth >= 3
                && move_count > 3
                && !in_check_now
                && !is_capture(board, m)
                && !move_is_promotion(m)
                && (!move_is_drop(m) || self.config.use_drop_lmr);
            let capture = is_capture(board, m);
            self.do_move(board, m);
            // LMP（ラウンド50候補、EXP-0061）: 王手判定は診断と
            // 同じく着手後に行う。静かな手の順位が閾値を超えたら
            // 着手を取り消して探索せず次の手へ進む。
            if lmp_node && !capture && !move_is_promotion(m) && !board.in_check(board.turn) {
                quiet_rank += 1;
                if quiet_rank > LMP_QUIET_THRESHOLD {
                    self.undo_move(board);
                    continue;
                }
            }
            let reduce = reduce_candidate && !(move_is_drop(m) && board.in_check(board.turn));
            let result = if first {
                first = false;
                self.negamax(board, depth - 1, -beta, -alpha, ply + 1, true)
                    .map(|s| -s)
            } else if reduce {
                match self.negamax(board, depth - 2, -alpha - 1, -alpha, ply + 1, true) {
                    Ok(s) if -s > alpha => {
                        match self.negamax(board, depth - 1, -alpha - 1, -alpha, ply + 1, true) {
                            Ok(s2) => {
                                let s2 = -s2;
                                if alpha < s2 && s2 < beta {
                                    self.negamax(board, depth - 1, -beta, -alpha, ply + 1, true)
                                        .map(|s3| -s3)
                                } else {
                                    Ok(s2)
                                }
                            }
                            Err(e) => Err(e),
                        }
                    }
                    other => other.map(|s| -s),
                }
            } else {
                match self.negamax(board, depth - 1, -alpha - 1, -alpha, ply + 1, true) {
                    Ok(s) => {
                        let s = -s;
                        if alpha < s && s < beta {
                            self.negamax(board, depth - 1, -beta, -alpha, ply + 1, true)
                                .map(|s2| -s2)
                        } else {
                            Ok(s)
                        }
                    }
                    Err(e) => Err(e),
                }
            };
            self.undo_move(board);
            let score = result?;
            if score > best_score {
                best_score = score;
                best_move = Some(m);
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                if !is_capture(board, m) {
                    self.record_killer(ply, m);
                    self.record_history(board, m, depth);
                }
                break;
            }
        }
        let flag = if best_score <= alpha_orig {
            2
        } else if best_score >= beta {
            1
        } else {
            0
        };
        let store_depth = tt_store_depth(&self.config, nominal_depth, depth);
        let slot = &mut self.tt[(board.hash & TT_MASK) as usize];
        if slot.hash != board.hash || store_depth >= i32::from(slot.depth) {
            *slot = TTEntry {
                hash: board.hash,
                // 深さ254以下が前提。超えた場合は飽和させ、巻き戻しを防ぐ。
                depth: store_depth.min(254) as u8,
                flag,
                best_move: best_move.unwrap_or(0),
                value: tt_store_value(best_score, ply),
            };
        }
        Ok(best_score)
    }

    /// 駒の取り合いに限定した静止探索。手番視点の評価値を返す。
    ///
    /// 静止探索TT（EXP-0062凍結定義）が有効な構成では、ノード
    /// 計数の直後・入玉宣言・王手判定・stand_pat・詰み1手検出の
    /// すべてより前で専用表をprobeし、ハッシュ全一致でflag条件
    /// （exactは常時、lowerは値≥beta、upperは値≤alpha）を満たせば
    /// 保存値をそのまま返す。保存は内部探索が正常終了したとき
    /// だけ、入口の窓に対してflagを決めて常時置換で行い、制限
    /// 到達（Timeout）では保存しない。フラグ無効の構成では
    /// probeもstoreも行わず、従来とビット一致である。
    fn quiescence(
        &mut self,
        board: &mut Board,
        alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Result<i32, Timeout> {
        self.check_limit()?;
        if self.config.use_qsearch_tt {
            let entry = self.qtt[(board.hash & TT_MASK) as usize];
            if entry.hash != 0 && entry.hash == board.hash {
                let value = tt_probe_value(entry.value, ply);
                if entry.flag == 0
                    || (entry.flag == 1 && value >= beta)
                    || (entry.flag == 2 && value <= alpha)
                {
                    return Ok(value);
                }
            }
        }
        let hash = board.hash;
        let result = self.quiescence_inner(board, alpha, beta, ply);
        if self.config.use_qsearch_tt {
            if let Ok(value) = result {
                let flag = if value <= alpha {
                    2
                } else if value >= beta {
                    1
                } else {
                    0
                };
                self.qtt[(hash & TT_MASK) as usize] = TTEntry {
                    hash,
                    depth: 0,
                    flag,
                    best_move: 0,
                    value: tt_store_value(value, ply),
                };
            }
        }
        result
    }

    /// 静止探索の本体。ノード計数と静止探索TTのprobe/storeは
    /// 呼び出し側（quiescence）が行う。
    fn quiescence_inner(
        &mut self,
        board: &mut Board,
        mut alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Result<i32, Timeout> {
        // 静止探索の途中でも入玉宣言は成立する（宣言に王手回避は
        // 含まれないため、王手局面では can_declare が偽になる）。
        if board.can_declare_nyugyoku() {
            return Ok(MATE_SCORE - ply);
        }
        let color = board.turn;
        if board.in_check(color) {
            let moves = board.legal_moves();
            if moves.is_empty() {
                return Ok(-MATE_SCORE + ply);
            }
            let mut best = -INF;
            let mut picker = self.move_picker(board, moves, None, ply);
            while let Some(m) = picker.next(board, self.config) {
                self.do_move(board, m);
                let result = self.quiescence(board, -beta, -alpha, ply + 1);
                self.undo_move(board);
                let score = -result?;
                if score > best {
                    best = score;
                }
                if score > alpha {
                    alpha = score;
                }
                if alpha >= beta {
                    break;
                }
            }
            return Ok(best);
        }
        let stand_pat = color as i32 * self.eval(board);
        if stand_pat >= beta {
            return Ok(beta);
        }
        // 候補E: 駒取りの読みでは拾えない駒打ちの詰み1手を、
        // 入口で検出する。見つかれば次の手番で相手が詰む距離の
        // 詰み値を返す（EXP-0053）。
        if self.config.use_qsearch_mate1_drop
            && qsearch_mate1_drop(
                board,
                self.config.qsearch_mate1_safe_limit,
                self.config.qsearch_mate1_drop_any_hand,
            )
            .is_some()
        {
            return Ok(MATE_SCORE - (ply + 1));
        }
        // ラウンド44候補1: 盤上駒の移動による詰み1手も入口で検出
        // する（EXP-0054）。
        if self.config.use_qsearch_mate1_board
            && qsearch_mate1_board(
                board,
                self.config.qsearch_mate1_board_safe_limit,
                self.config.qsearch_mate1_board_radius,
            )
            .is_some()
        {
            return Ok(MATE_SCORE - (ply + 1));
        }
        if stand_pat > alpha {
            alpha = stand_pat;
        }
        let mut best = stand_pat;
        // 駒取り専用生成を使う。列は全疑似合法手から駒取りを抽出した
        // ものと順序まで一致するため、探索木は変わらない（ラウンド40
        // 段階0、ビット一致の高速化）。
        let mut captures = Vec::new();
        board.pseudo_legal_captures(color, &mut captures);
        let mut picker = self.move_picker(board, captures, None, ply);
        while let Some(m) = picker.next(board, self.config) {
            if !move_is_promotion(m) {
                let victim = board.squares[move_to_sq(m)];
                if stand_pat + piece_value(victim.abs()) + 200 <= alpha {
                    continue;
                }
            }
            // S2（EXP-0062分岐2）: SEEは着手前の局面で計算し、
            // 合法性と王手判定は現行どおり着手後に行う。フラグ
            // 無効の構成ではSEE計算自体を行わない。
            let see = if self.config.use_qsearch_see_prune {
                config_see(board, m, &self.config)
            } else {
                0
            };
            self.do_move(board, m);
            if board.is_attacked(board.king_square(color), -color) {
                self.undo_move(board);
                continue;
            }
            // 王手判定は省略候補のときだけ行い、既存レベルと
            // 対象外の手に追加コストを持ち込まない。
            let checking = self.config.use_qsearch_see_prune
                && see <= QSEARCH_SEE_PRUNE_THRESHOLD
                && board.in_check(-color);
            if qsearch_see_prune_should_skip(&self.config, see, checking) {
                self.undo_move(board);
                continue;
            }
            let result = self.quiescence(board, -beta, -alpha, ply + 1);
            self.undo_move(board);
            let score = -result?;
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }
        Ok(best)
    }

    /// 順序付けに使う履歴加点を返す。候補構成では分離表、
    /// 既存段階では従来表をそのまま使う。本体は move_picker が
    /// history_bonus_of を直接呼ぶため、これはテスト用。
    #[cfg(test)]
    fn history_bonus(&self, board: &Board, m: u16) -> i64 {
        history_bonus_of(&self.config, &self.history, &self.history_split, board, m)
    }

    /// βカットした静かな手を履歴へ記録する。候補構成では分離表へ
    /// 上限で飽和させて加算し、既存段階では従来どおり無上限に
    /// 加算する。malusは入れない（EXP-0046棄却済み）。
    fn record_history(&mut self, board: &Board, m: u16, depth: i32) {
        if self.config.use_history_key_split {
            let idx = history_split_index(board.turn, history_piece_type(board, m), move_to_sq(m));
            self.history_split[idx] =
                (self.history_split[idx] + depth * depth).min(HISTORY_SPLIT_CAP);
        } else {
            self.history[m as usize] += depth * depth;
        }
    }

    /// 探索開始時に分離履歴を半減する。対局中蓄積の利点を残し
    /// つつ古い汚染を指数的に薄めるため、全消去はしない
    /// （EXP-0068設計選択）。フラグ無効時は何もしない。
    fn decay_history_split(&mut self) {
        if self.config.use_history_key_split {
            for v in &mut self.history_split {
                *v /= 2;
            }
        }
    }

    /// βカットを起こした静かな手を、その深さのキラー手として記録する。
    fn record_killer(&mut self, ply: i32, m: u16) {
        let ply = ply as usize;
        if self.killers.len() <= ply {
            self.killers.resize(ply + 1, [u16::MAX, u16::MAX]);
        }
        let killers = &mut self.killers[ply];
        if killers[0] == m {
            return;
        }
        killers[1] = killers[0];
        killers[0] = m;
    }

    /// 段階的順序付けの選択器を作る。SEEを使う取る手は、まず
    /// 上限（取る駒の価値＋成り増分）だけで並べ、実際に取り出す
    /// 候補になった時点で初めてSEEを計算する。カットで探索を
    /// 打ち切るノードでは、残りの取る手のSEE計算を省ける。
    /// 返す順序は ordered_moves（全手スコア計算＋安定ソート）と
    /// 同点手の順序まで完全一致する（ラウンド47段階0）。
    fn move_picker(
        &self,
        board: &Board,
        moves: Vec<u16>,
        tt_move: Option<u16>,
        ply: i32,
    ) -> MovePicker {
        let killers: [u16; 2] = if ply >= 0 && (ply as usize) < self.killers.len() {
            self.killers[ply as usize]
        } else {
            [u16::MAX, u16::MAX]
        };
        // 履歴加点はクロージャ内で直接計算する。手数分の Vec を
        // 確保すると全ノード・全レベルで速度が後退するため
        // （Round 57レビュー指摘1）。
        let config = self.config;
        let history = &self.history;
        let history_split = &self.history_split;
        let items: Vec<PickerItem> = moves
            .into_iter()
            .enumerate()
            .map(|(idx, m)| {
                // 取る手の加点以外（TT手・キラー手・成り・履歴）は
                // 安く正確に計算できるため先に確定させる。
                let mut extra: i64 = 0;
                if tt_move == Some(m) {
                    extra += 100_000_000;
                }
                if m == killers[0] {
                    extra += 1_000_000;
                } else if m == killers[1] {
                    extra += 1_000_000 - 1000;
                }
                if move_is_promotion(m) {
                    extra += 100_000;
                }
                extra += history_bonus_of(&config, history, history_split, board, m);
                let capture = !move_is_drop(m) && board.squares[move_to_sq(m)] != 0;
                if capture && config.use_see_ordering {
                    // SEEの上限は「取る駒の価値＋成り増分」。交換の
                    // 畳み込み結果が初手の利得を超えることはない。
                    let victim = board.squares[move_to_sq(m)];
                    let value = |piece_type: i8| {
                        if config.use_see_hand_value {
                            see_hand_value(piece_type)
                        } else {
                            see_value(piece_type)
                        }
                    };
                    let mut ub = value(victim.abs()) as i64;
                    if (config.use_see_promotion_gain || config.use_see_hand_value)
                        && move_is_promotion(m)
                    {
                        let attacker = board.squares[move_from_sq(m) as usize];
                        ub += (value(promote_to(attacker.abs())) - value(attacker.abs())) as i64;
                    }
                    PickerItem {
                        bound: extra + 10_000_000 + ub * 16,
                        exact: false,
                        idx: idx as u32,
                        m,
                        extra,
                    }
                } else if capture {
                    // SEE導入前の並び替え（MVV-LVA）は正確に安い。
                    let victim = board.squares[move_to_sq(m)];
                    let attacker = board.squares[move_from_sq(m) as usize];
                    let score = extra + 10_000_000 + piece_value(victim.abs()) as i64 * 16
                        - piece_value(attacker.abs()) as i64;
                    PickerItem {
                        bound: score,
                        exact: true,
                        idx: idx as u32,
                        m,
                        extra,
                    }
                } else {
                    PickerItem {
                        bound: extra,
                        exact: true,
                        idx: idx as u32,
                        m,
                        extra,
                    }
                }
            })
            .collect();
        // 並べ替えはしない。取り出し時に上限最大の候補を走査で
        // 探す（カットで打ち切るノードではソート自体が無駄になる）。
        MovePicker { items }
    }

    /// 置換表の手、取る手、キラー手、履歴の順に並べた全手を返す。
    /// ルート探索のように全手が要る場合に使う。探索内部では
    /// move_picker で遅延評価する。
    fn ordered_moves(
        &self,
        board: &Board,
        moves: Vec<u16>,
        tt_move: Option<u16>,
        ply: i32,
    ) -> Vec<u16> {
        let mut picker = self.move_picker(board, moves, tt_move, ply);
        let mut ordered = Vec::with_capacity(picker.items.len());
        while let Some(m) = picker.next(board, self.config) {
            ordered.push(m);
        }
        ordered
    }
}

/// 盤上の駒を取る手かどうかを返す。
/// マス番号から (筋方向, 段方向) の座標を返す。
fn sq_xy(sq: usize) -> (i32, i32) {
    ((sq % 9) as i32, (sq / 9) as i32)
}

/// 2マス間のチェビシェフ距離（縦横斜めの最大差）を返す。
fn sq_cheb(a: usize, b: usize) -> i32 {
    let (ax, ay) = sq_xy(a);
    let (bx, by) = sq_xy(b);
    (ax - bx).abs().max((ay - by).abs())
}

/// 持ち駒として打てる駒種の1マス移動（先手視点。後手は段方向を
/// 反転する）。将棋の駒の動きの定義そのものである。
fn drop_step_moves(piece_type: i8) -> &'static [(i32, i32)] {
    match piece_type {
        KNIGHT => &[(-1, -2), (1, -2)],
        SILVER => &[(0, -1), (-1, -1), (1, -1), (-1, 1), (1, 1)],
        GOLD => &[(0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0), (0, 1)],
        _ => &[],
    }
}

/// 滑り駒（香・角・飛と成り）かどうかを返す。
fn is_slider(piece_type: i8) -> bool {
    matches!(piece_type, LANCE | BISHOP | ROOK | 13 | 14)
}

/// 移動先で強制成りになるかどうかを返す。
fn forced_promotion(piece_type: i8, color: i8, to: usize) -> bool {
    let y = (to / 9) as i32;
    if color == SENTE {
        ((piece_type == PAWN || piece_type == LANCE) && y == 0) || (piece_type == KNIGHT && y <= 1)
    } else {
        ((piece_type == PAWN || piece_type == LANCE) && y == 8) || (piece_type == KNIGHT && y >= 7)
    }
}

/// 相手玉の安全な逃げ場（周囲の、守り側の駒がなく攻め側の
/// 利きもないマス）が limit 以下かを返す（早期打ち切り）。
fn king_safe_at_most(board: &Board, color: i8, king: usize, limit: i32) -> bool {
    let (kx, ky) = sq_xy(king);
    let mut safe = 0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let x = kx + dx;
            let y = ky + dy;
            if !(0..9).contains(&x) || !(0..9).contains(&y) {
                continue;
            }
            let sq = (y * 9 + x) as usize;
            if board.squares[sq].signum() != -color && !board.is_attacked(sq, color) {
                safe += 1;
                if safe > limit {
                    return false;
                }
            }
        }
    }
    true
}

/// 守り側の逃げ手1手を指して、玉が安全になるかを見る。
/// 歩打ちで攻め側を詰ませる逃げ手は打ち歩詰めで反則のため除く。
fn escape_is_legal(board: &mut Board, m: u16, defender: i8, attacker: i8) -> bool {
    board.make_move(m);
    let safe = !board.is_attacked(board.king_square(defender), attacker);
    let pawn_drop_mate = safe
        && move_is_drop(m)
        && move_drop_type(m) == PAWN
        && board.in_check(attacker)
        && board.legal_moves().is_empty();
    board.unmake_move();
    safe && !pawn_drop_mate
}

/// 王手を受けた守り側に逃げ手があるかを、逃げ手だけを生成して
/// 調べる（玉の移動、王手駒を取る手、合駒）。
/// board は候補の王手手を指した直後の局面。
fn defender_has_escape(board: &mut Board, attacker: i8) -> bool {
    let defender = -attacker;
    let king = board.king_square(defender);
    let (kx, ky) = sq_xy(king);
    // 玉の移動（王手駒を取る手を含む）。
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let x = kx + dx;
            let y = ky + dy;
            if !(0..9).contains(&x) || !(0..9).contains(&y) {
                continue;
            }
            let to = (y * 9 + x) as usize;
            if board.squares[to].signum() == defender {
                continue;
            }
            let m = pack_move(king as u16, to as u16, false);
            if escape_is_legal(board, m, defender, attacker) {
                return true;
            }
        }
    }
    let checkers = attackers_to(&board.squares, king, attacker);
    // 両王手では玉の移動しかない。王手駒が1枚の場合だけ
    // 取る手と合駒を調べる。
    if checkers.len() != 1 {
        return false;
    }
    let (checker_sq, checker_type) = checkers[0];
    // 王手駒を玉以外の駒で取る手。
    for (from, piece_type) in attackers_to(&board.squares, checker_sq, defender) {
        if piece_type == KING {
            continue;
        }
        let m = pack_move(
            from as u16,
            checker_sq as u16,
            forced_promotion(piece_type, defender, checker_sq),
        );
        if escape_is_legal(board, m, defender, attacker) {
            return true;
        }
    }
    // 合駒: 滑り駒の王手で、王手駒と玉の間に空きマスがある場合。
    if is_slider(checker_type) {
        let (cx, cy) = sq_xy(checker_sq);
        let dx = (kx - cx).signum();
        let dy = (ky - cy).signum();
        let mut x = cx + dx;
        let mut y = cy + dy;
        while (x, y) != (kx, ky) && (0..9).contains(&x) && (0..9).contains(&y) {
            let block_sq = (y * 9 + x) as usize;
            for (from, piece_type) in attackers_to(&board.squares, block_sq, defender) {
                if piece_type == KING {
                    continue;
                }
                let m = pack_move(
                    from as u16,
                    block_sq as u16,
                    forced_promotion(piece_type, defender, block_sq),
                );
                if escape_is_legal(board, m, defender, attacker) {
                    return true;
                }
            }
            let hand = board.hands[if defender == SENTE { 0 } else { 1 }];
            for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
                if hand[i] == 0 {
                    continue;
                }
                // 二歩と行き場のない打ちは除く。
                if piece_type == PAWN
                    && (0..9).any(|yy| board.squares[yy * 9 + x as usize] == defender * PAWN)
                {
                    continue;
                }
                if (piece_type == PAWN || piece_type == LANCE)
                    && ((defender == SENTE && y == 0) || (defender != SENTE && y == 8))
                {
                    continue;
                }
                if piece_type == KNIGHT
                    && ((defender == SENTE && y <= 1) || (defender != SENTE && y >= 7))
                {
                    continue;
                }
                let m = pack_move(DROP_BASE + i as u16, block_sq as u16, false);
                if escape_is_legal(board, m, defender, attacker) {
                    return true;
                }
            }
            x += dx;
            y += dy;
        }
    }
    false
}

/// 静止探索入口の駒打ち詰み1手検出（候補E、EXP-0053。緩和は
/// ラウンド46候補1(a) V9、EXP-0056）。
/// 入口条件（any_hand が偽なら金・銀・桂の持ち駒があり、相手玉の
/// 安全な逃げ場が safe_limit 以下）を満たす場合だけ、相手玉から
/// 距離2以内のマスへ打つ手を候補として調べ、詰み手があれば返す。
/// 歩打ちは詰みになれば打ち歩詰めで反則のため候補にしない。
fn qsearch_mate1_drop(board: &mut Board, safe_limit: i32, any_hand: bool) -> Option<u16> {
    let color = board.turn;
    let hand = board.hands[if color == SENTE { 0 } else { 1 }];
    // HAND_TYPES の並びは [飛, 角, 金, 銀, 桂, 香, 歩]。
    if !any_hand && hand[2] == 0 && hand[3] == 0 && hand[4] == 0 {
        return None;
    }
    let king = board.king_square(-color);
    if !king_safe_at_most(board, color, king, safe_limit) {
        return None;
    }
    let (kx, ky) = sq_xy(king);
    // 候補は固定長バッファに保持し、動的確保を避ける。
    let mut candidates = [0u16; 96];
    let mut count = 0usize;
    for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
        if hand[i] == 0 || piece_type == PAWN {
            continue;
        }
        // 打った駒が相手玉を利かせるマスだけを列挙する。
        let mut dests = [0usize; 32];
        let mut dest_count = 0usize;
        match piece_type {
            BISHOP | ROOK => {
                let dirs: &[(i32, i32)] = if piece_type == BISHOP {
                    &[(-1, -1), (1, -1), (-1, 1), (1, 1)]
                } else {
                    &[(0, -1), (0, 1), (-1, 0), (1, 0)]
                };
                for &(dx, dy) in dirs {
                    let (mut x, mut y) = (kx, ky);
                    loop {
                        x += dx;
                        y += dy;
                        if !(0..9).contains(&x) || !(0..9).contains(&y) {
                            break;
                        }
                        let sq = (y * 9 + x) as usize;
                        if board.squares[sq] != 0 {
                            break;
                        }
                        dests[dest_count] = sq;
                        dest_count += 1;
                    }
                }
            }
            LANCE => {
                // 香は前方へ利くため、玉の後方の同じ筋だけが候補になる。
                let mut y = ky;
                loop {
                    y += color as i32;
                    if !(0..9).contains(&y) {
                        break;
                    }
                    let sq = (y * 9 + kx) as usize;
                    if board.squares[sq] != 0 {
                        break;
                    }
                    dests[dest_count] = sq;
                    dest_count += 1;
                }
            }
            _ => {
                for &(dx, dy) in drop_step_moves(piece_type) {
                    let x = kx - dx;
                    let y = ky - dy * color as i32;
                    if (0..9).contains(&x) && (0..9).contains(&y) {
                        dests[dest_count] = (y * 9 + x) as usize;
                        dest_count += 1;
                    }
                }
            }
        }
        for &to in &dests[..dest_count] {
            if board.squares[to] != 0 || sq_cheb(to, king) > 2 {
                continue;
            }
            // 行き場のない打ちは除く（桂の最終2段、香の最終段）。
            let y = (to / 9) as i32;
            if piece_type == KNIGHT && ((color == SENTE && y <= 1) || (color != SENTE && y >= 7)) {
                continue;
            }
            if piece_type == LANCE && ((color == SENTE && y == 0) || (color != SENTE && y == 8)) {
                continue;
            }
            let m = pack_move(DROP_BASE + i as u16, to as u16, false);
            if !candidates[..count].contains(&m) && count < candidates.len() {
                candidates[count] = m;
                count += 1;
            }
        }
    }
    for &m in &candidates[..count] {
        board.make_move(m);
        let is_mate = !board.is_attacked(board.king_square(color), -color)
            && board.in_check(-color)
            && !defender_has_escape(board, color);
        board.unmake_move();
        if is_mate {
            return Some(m);
        }
    }
    None
}

/// 盤上駒の手が成れるかどうかを返す（移動元か移動先が敵陣3段以内で、
/// 成れる駒種であること）。
fn can_promote(piece_type: i8, color: i8, from: usize, to: usize) -> bool {
    promote_to(piece_type) != 0
        && ((color == SENTE && (from / 9 <= 2 || to / 9 <= 2))
            || (color != SENTE && (from / 9 >= 6 || to / 9 >= 6)))
}

/// 静止探索入口の盤上駒詰み1手検出（ラウンド44候補1、EXP-0054。
/// 緩和はラウンド46候補1(a) V9、EXP-0056）。
/// 相手玉の安全な逃げ場が safe_limit 以下の場合だけ、移動先が
/// 相手玉から距離 radius 以内の盤上駒の手を候補として調べ、詰み手が
/// あれば返す。候補は移動先マスへの利きから逆引きする（駒の移動は
/// そのマスへの利きと一致するため）。開き王手も、移動先が距離
/// radius 以内であれば指した後の王手判定で拾える。
fn qsearch_mate1_board(board: &mut Board, safe_limit: i32, radius: i32) -> Option<u16> {
    let color = board.turn;
    let king = board.king_square(-color);
    if !king_safe_at_most(board, color, king, safe_limit) {
        return None;
    }
    let (kx, ky) = sq_xy(king);
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let (x, y) = (kx + dx, ky + dy);
            if !(0..9).contains(&x) || !(0..9).contains(&y) {
                continue;
            }
            let to = (y * 9 + x) as usize;
            if to == king || board.squares[to].signum() == color {
                continue;
            }
            for (from, piece_type) in attackers_to(&board.squares, to, color) {
                // 成りの選択肢: 強制成りなら成る手だけ、成れる場合は
                // 成る手と成らない手の両方、それ以外は成らない手だけ。
                let promotable = can_promote(piece_type, color, from, to);
                let promotions: &[bool] = if forced_promotion(piece_type, color, to) {
                    &[true]
                } else if promotable {
                    &[true, false]
                } else {
                    &[false]
                };
                for &promote in promotions {
                    let m = pack_move(from as u16, to as u16, promote);
                    board.make_move(m);
                    let is_mate = !board.is_attacked(board.king_square(color), -color)
                        && board.in_check(-color)
                        && !defender_has_escape(board, color);
                    board.unmake_move();
                    if is_mate {
                        return Some(m);
                    }
                }
            }
        }
    }
    None
}

/// 置換表へ保存する値に変換する。
///
/// 詰みの値は「あと何手で詰むか」を含むため、保存・参照の深さが
/// 違うと距離がずれる。保存時に現在の深さを加えて局面固有の値に
/// 正規化し、参照時に戻す。
fn tt_store_value(value: i32, ply: i32) -> i32 {
    if value > MATE_SCORE - 1000 {
        value + ply
    } else if value < -MATE_SCORE + 1000 {
        value - ply
    } else {
        value
    }
}

/// 置換表から取り出した値を、現在の深さの値に戻す。
fn tt_probe_value(value: i32, ply: i32) -> i32 {
    if value > MATE_SCORE - 1000 {
        value - ply
    } else if value < -MATE_SCORE + 1000 {
        value + ply
    } else {
        value
    }
}

/// 現在局面が履歴中の同一局面の繰り返し（千日手）なら、その値を
/// 手番視点で返す。繰り返しでなければ None。
///
/// 実戦ルールでは同一局面4回で千日手となるが、探索では2回目の
/// 出現で打ち切る（従来どおりの簡略化）。循環区間（直近の同一
/// 局面から現在まで）で片方の手がすべて王手なら連続王手の
/// 千日手であり、王手をかけ続けた側の反則負けとして詰み値を
/// 返す。それ以外は引き分け0点。両者とも全手王手の場合は
/// ルール上未定義（手順として存在しないと見られている）のため
/// 引き分けとして扱う。
fn repetition_score(board: &mut Board, ply: i32) -> Option<i32> {
    let prev = board.history[..board.history.len() - 1]
        .iter()
        .rposition(|&h| h == board.hash)?;
    // 現在局面の王手状態は区間の最後の手の判定に必要。繰り返しが
    // ある場合にだけ確定させる（通常ノードでは判定しない）。
    board.resolve_check_history();
    let history = &board.history;
    // 循環区間の各手について、着手側と王手だったかを集計する。
    // 区間開始局面の手番は現在局面と同じ（ハッシュに手番を含む）
    // ため、着手側は現在手番から交互に決まる。王手だったかは
    // 着手後の局面で手番側（相手）が王手されているかで分かる。
    let mut all_check = [true, true];
    let mut moved = [false, false];
    for i in prev..history.len() - 1 {
        let mover_is_turn_side = (i - prev) % 2 == 0;
        let idx = if mover_is_turn_side == (board.turn == SENTE) {
            0
        } else {
            1
        };
        moved[idx] = true;
        // 未確定（None）の局面は王手でないものとして扱う。その区間は
        // 連続王手と判定されず、従来どおり引き分けに落ちる。
        if board.check_history.get(i + 1).copied().flatten() != Some(true) {
            all_check[idx] = false;
        }
    }
    let sente_perpetual = moved[0] && all_check[0];
    let gote_perpetual = moved[1] && all_check[1];
    match (sente_perpetual, gote_perpetual) {
        (true, false) => Some(if board.turn == SENTE {
            -MATE_SCORE + ply
        } else {
            MATE_SCORE - ply
        }),
        (false, true) => Some(if board.turn == SENTE {
            MATE_SCORE - ply
        } else {
            -MATE_SCORE + ply
        }),
        _ => Some(0),
    }
}

fn is_capture(board: &Board, m: u16) -> bool {
    !move_is_drop(m) && board.squares[move_to_sq(m)] != 0
}

/// SEE（静的交換評価）で使う駒の価値。玉は取られ得ないため、
/// どの駒よりも大きい値にして「最後に取り返す駒」として扱う。
fn see_value(piece_type: i8) -> i32 {
    if piece_type == KING {
        100_000
    } else {
        piece_value(piece_type)
    }
}

/// 静的交換評価（SEE）: 取る手 m について、対象マスでの駒交換を
/// 両者が最も安い駒から取り合う前提で最後まで計算し、手番側から
/// 見た純損益を返す。打ち手と取らない手については 0 を返す。
///
/// 駒を取る側は成れる場合は成ったものとして評価し、取り返す側の
/// 成りは考慮しない近似とする。各側には交換を途中でやめる選択肢が
/// あるため、得られた利得列を後方へ畳み込んで評価する。
fn see(board: &Board, m: u16) -> i32 {
    see_impl(board, m, false, false)
}

/// 成り増分を利得側に入れたSEE。
///
/// 現行SEEは成った駒の価値を「取り返されたときに失う費用」として
/// 計上する一方、成り増分（成る前→成った後の価値差）を利得側に
/// 入れていない。歩で歩を取り成って取り返される交換は本来0だが
/// 現行は-420になる。初手が成る取る手の場合に、利得列の先頭へ
/// 成り増分を加えてこの不整合を直す。取り返す側の成りは現行どおり
/// 考慮しない。
fn see_with_promotion_gain(board: &Board, m: u16) -> i32 {
    see_impl(board, m, true, false)
}

/// SEE持ち駒価値（EXP-0059凍結定義）: 駒種の盤上基本価値へ、
/// 降格後の持ち駒価値を加えたSEE専用価値を返す。玉は現行どおり
/// 十分大きい値とし、新しい定数は導入しない。
fn see_hand_value(piece_type: i8) -> i32 {
    if piece_type == KING {
        return 100_000;
    }
    let demoted = demote_to(piece_type);
    let hand_type = if demoted != 0 { demoted } else { piece_type };
    let hand_value = match hand_type {
        PAWN => 110,
        LANCE => 330,
        KNIGHT => 350,
        SILVER => 470,
        GOLD => 520,
        BISHOP => 880,
        ROOK => 950,
        _ => 0,
    };
    piece_value(piece_type) + hand_value
}

/// 成り増分に加え、交換の全ての駒をSEE専用価値（盤上基本価値＋
/// 降格後の持ち駒価値）で数えるSEE。取る駒が持ち駒になる分まで
/// 利得へ入れるため、盤上価値だけでは損に見える交換が得に
/// 反転し得る。
fn see_with_hand_value(board: &Board, m: u16) -> i32 {
    see_impl(board, m, true, true)
}

fn see_impl(board: &Board, m: u16, promotion_gain: bool, hand_value: bool) -> i32 {
    let value = |piece_type: i8| {
        if hand_value {
            see_hand_value(piece_type)
        } else {
            see_value(piece_type)
        }
    };
    if move_is_drop(m) {
        return 0;
    }
    let to = move_to_sq(m);
    let victim = board.squares[to];
    if victim == 0 {
        return 0;
    }
    let mut squares = board.squares;
    let from = move_from_sq(m) as usize;
    let attacker = squares[from];
    let attacker_after = if move_is_promotion(m) {
        attacker.signum() * promote_to(attacker.abs())
    } else {
        attacker
    };
    squares[from] = 0;
    squares[to] = attacker_after;
    let promotion_increment = if promotion_gain && move_is_promotion(m) {
        value(attacker_after.abs()) - value(attacker.abs())
    } else {
        0
    };
    // 利得列は固定長配列で持つ（割り当て回避、Round 56段階0）。
    // 交換の各段は攻撃駒の居たマスを1つ空にするため、段数は
    // 対象マス以外の80マス以下、利得列は初手分を合わせて81件
    // 以下に収まる。
    let mut gain = [0i32; 81];
    gain[0] = value(victim.abs()) + promotion_increment;
    let mut gain_len = 1usize;
    let mut on_square = value(attacker_after.abs());
    let mut side = -board.turn;
    // 最安の攻撃駒だけが要るため、一覧の割り当てと整列を省く
    // 専用入口を使う。同価値では最小マス番号を選ぶ規則は
    // attackers_to 経由の従来選択と同一。
    while let Some((sq_from, ty)) = cheapest_attacker_to(&squares, to, side, value) {
        gain[gain_len] = on_square - gain[gain_len - 1];
        gain_len += 1;
        on_square = value(ty);
        squares[sq_from] = 0;
        squares[to] = side * ty;
        side = -side;
    }
    let mut d = gain_len - 1;
    while d > 0 {
        gain[d - 1] = -(-gain[d - 1]).max(gain[d]);
        d -= 1;
    }
    gain[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{move_to_usi, STARTPOS_SFEN};
    use crate::testutil::{board_after, check_playout, random_playout, usi_history};

    // why: 既定（Difficulty 未指定）が現在の最強構成であることが、
    // これまでの対局検証すべての前提になっているため。
    #[test]
    fn difficulty_default_is_strongest() {
        let s = Searcher::default();
        assert_eq!(s.config, difficulty_config(difficulty_count()));
        assert!(s.config.use_nmp);
        assert!(s.config.use_lmr);
        assert!(s.config.use_see_ordering);
        assert!(s.config.demote_losing_captures);
    }

    // why: 各段階が「NMP追加→LMR追加→SEE追加→負SEE格下げ追加」という
    // 強化の歴史と1つずつ対応することを固定し、段階の取り違えを防ぐ。
    #[test]
    fn difficulty_levels_match_history() {
        let lv1 = difficulty_config(1);
        assert!(
            !lv1.use_nmp && !lv1.use_lmr && !lv1.use_see_ordering && !lv1.demote_losing_captures
        );
        let lv2 = difficulty_config(2);
        assert!(
            lv2.use_nmp && !lv2.use_lmr && !lv2.use_see_ordering && !lv2.demote_losing_captures
        );
        let lv3 = difficulty_config(3);
        assert!(lv3.use_nmp && lv3.use_lmr && !lv3.use_see_ordering && !lv3.demote_losing_captures);
        let lv4 = difficulty_config(4);
        assert!(lv4.use_nmp && lv4.use_lmr && lv4.use_see_ordering && !lv4.demote_losing_captures);
        let lv5 = difficulty_config(5);
        assert!(lv5.use_nmp && lv5.use_lmr && lv5.use_see_ordering && lv5.demote_losing_captures);
    }

    // why: 段階表に行を追加しても、範囲外のレベル指定が端の段階へ
    // 丸められる保証が崩れないようにするため。
    #[test]
    fn difficulty_level_is_clamped() {
        assert_eq!(difficulty_config(0), difficulty_config(1));
        assert_eq!(difficulty_config(99), difficulty_config(difficulty_count()));
    }

    // why: Lv6は評価器だけがLv5と違い、探索の構成は同一である
    // （EXP-0020の採用構成）。段階表の側でこの同値が崩れると、
    // Lv6の再現性が失われるため固定する。
    #[test]
    fn difficulty_lv6_search_config_equals_lv5() {
        assert_eq!(difficulty_config(6), difficulty_config(5));
        assert_eq!(
            difficulty_level(6).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv6.json")
        );
        assert_eq!(difficulty_level(5).evaluator, LevelEvaluator::Handcrafted);
    }

    // why: Lv7は評価器だけがLv6と違い、探索の構成は同一である
    // （EXP-0023の採用構成）。Lv6の固定（上のテスト）と対で、
    // 段階表の同値が崩れて過去の強さの再現性が失われないようにする。
    #[test]
    fn difficulty_lv7_search_config_equals_lv6() {
        assert_eq!(difficulty_config(7), difficulty_config(6));
        assert_eq!(
            difficulty_level(7).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv7.json")
        );
    }

    // why: Lv8は評価器だけがLv7と違い、探索の構成は同一である
    // （EXP-0025の採用構成）。段階数の固定も含め、Lv7の固定と
    // 対で段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv8_search_config_equals_lv7() {
        assert_eq!(difficulty_config(8), difficulty_config(7));
        assert_eq!(
            difficulty_level(8).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv8.json")
        );
    }

    // why: Lv9は評価器だけがLv8と違い、探索の構成は同一である
    // （EXP-0028の採用構成）。段階数の固定も含め、Lv8の固定と
    // 対で段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv9_search_config_equals_lv8() {
        assert_eq!(difficulty_config(9), difficulty_config(8));
        assert_eq!(
            difficulty_level(9).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv9.json")
        );
    }

    // why: Lv10は評価器だけがLv9と違い、探索の構成は同一である
    // （EXP-0029の採用構成）。段階数の固定も含め、Lv9の固定と
    // 対で段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv10_search_config_equals_lv9() {
        assert_eq!(difficulty_config(10), difficulty_config(9));
        assert_eq!(
            difficulty_level(10).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv10.json")
        );
    }

    // why: Lv11は評価器だけがLv10と違い、探索の構成は同一である
    // （EXP-0034の採用構成）。段階数の固定も含め、Lv10の固定と
    // 対で段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv11_search_config_equals_lv10() {
        assert_eq!(difficulty_config(11), difficulty_config(10));
        assert_eq!(
            difficulty_level(11).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv11.json")
        );
    }

    // why: Lv12は評価器だけがLv11と違い、探索の構成は同一である
    // （EXP-0041の採用構成）。段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv12_search_config_equals_lv11() {
        assert_eq!(difficulty_config(12), difficulty_config(11));
        assert_eq!(
            difficulty_level(12).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv12.json")
        );
    }

    // why: Lv13は評価器だけがLv12と違い、探索の構成は同一である
    // （EXP-0042の採用構成）。段階表の同値が崩れないようにする。
    #[test]
    fn difficulty_lv13_search_config_equals_lv12() {
        assert_eq!(difficulty_config(13), difficulty_config(12));
        assert_eq!(
            difficulty_level(13).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv13.json")
        );
    }

    // why: NNUE段階の重みファイル名がレベルと1対1で対応しないと、
    // 別の段階の重みで指してしまい、凍結したはずの過去の強さが
    // 静かに変わる（ADR-0014）。命名規則を機械的に固定する。
    #[test]
    fn nnue_weights_filename_matches_level() {
        for (i, level) in DIFFICULTY_LEVELS.iter().enumerate() {
            if let LevelEvaluator::QuantizedNnue(name) = level.evaluator {
                assert_eq!(name, format!("nnue_weights_lv{}.json", i + 1));
            }
        }
    }

    // why: Lv20（ラウンド50分岐A、EXP-0061）はLMPだけが
    // Lv19と違い、既存レベルでは無効でなければならない。段階表の
    // 差分が静かに広がると判定の帰属が壊れるため固定する。
    #[test]
    fn difficulty_lv20_enables_lmp_only() {
        assert!(difficulty_config(20).use_lmp);
        for level in 1..=19 {
            assert!(!difficulty_config(level).use_lmp, "Lv{level}");
        }
        let mut expected = difficulty_config(19);
        expected.use_lmp = true;
        assert_eq!(difficulty_config(20), expected);
        assert_eq!(
            difficulty_level(20).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv20.json")
        );
    }

    // why: LMPの適用条件（EXP-0061で判定開始前に固定）は名目深さ
    // 1-2・非王手・非PV（入口窓 beta-alpha_orig==1）・静かな手の
    // 順位が閾値8超である。境界の取り違えは診断した候補と別物に
    // なるため、各条件の境界を固定する。
    #[test]
    fn lmp_prune_conditions_match_declaration() {
        let on = difficulty_config(20);
        let off = difficulty_config(19);
        // 順位8は探索し、9から剪定する。深さ1・2とも同じ閾値。
        assert!(!lmp_should_prune(&on, 1, false, 100, 99, 8));
        assert!(lmp_should_prune(&on, 1, false, 100, 99, 9));
        assert!(lmp_should_prune(&on, 2, false, 100, 99, 9));
        // 深さ0・3、王手局面、PVノード（窓幅2以上）は対象外。
        assert!(!lmp_should_prune(&on, 0, false, 100, 99, 9));
        assert!(!lmp_should_prune(&on, 3, false, 100, 99, 9));
        assert!(!lmp_should_prune(&on, 1, true, 100, 99, 9));
        assert!(!lmp_should_prune(&on, 1, false, 101, 99, 9));
        // フラグ無効の構成では剪定しない。
        assert!(!lmp_should_prune(&off, 1, false, 100, 99, 9));
    }

    // why: LMPは後期の静かな手を実際に探索から外す仕組みであり、
    // 同じ深さ・同じ評価器ではノード数が大きく減らなければ
    // 配線が壊れている。診断（固定深さ4で削減66.72%）と同じ
    // 方向の効果を、初期局面の固定深さ探索で固定する（手作り評価・
    // 深さ4では2707→1542ノード、約43%削減）。
    #[test]
    fn lmp_reduces_nodes_at_fixed_depth() {
        let nodes = |level: i32| {
            let mut board = Board::from_sfen(STARTPOS_SFEN);
            let mut searcher = Searcher {
                config: difficulty_config(level),
                ..Searcher::default()
            };
            searcher.search_bestmove(&mut board, 4, None, None);
            searcher.nodes
        };
        let without = nodes(19);
        let with = nodes(20);
        assert!(with * 3 < without * 2, "with={with} without={without}");
        // 静かな手の数え方（取る手・成り・王手になる手を順位に
        // 数えない）がずれると削減量が変わるため、ノード数を
        // 正確に固定する（ミューテーション検出漏れ対策）。
        assert_eq!((without, with), (2707, 1542));
    }

    // why: Lv21候補（ラウンド51分岐2、EXP-0062）は静止探索TTと
    // S2（SEE≤-200の非王手取る手の省略）の2部品だけがLv20と
    // 違い、既存レベルでは両方無効でなければならない。段階表の
    // 差分が静かに広がると束ね判定の帰属が壊れるため固定する。
    #[test]
    fn difficulty_lv21_candidate_enables_qsearch_tt_and_see_prune_only() {
        assert_eq!(difficulty_count(), 24);
        assert!(difficulty_config(21).use_qsearch_tt);
        assert!(difficulty_config(21).use_qsearch_see_prune);
        for level in 1..=20 {
            assert!(!difficulty_config(level).use_qsearch_tt, "Lv{level}");
            assert!(!difficulty_config(level).use_qsearch_see_prune, "Lv{level}");
        }
        let mut expected = difficulty_config(20);
        expected.use_qsearch_tt = true;
        expected.use_qsearch_see_prune = true;
        assert_eq!(difficulty_config(21), expected);
        assert_eq!(
            difficulty_level(21).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv21.json")
        );
    }

    // why: Lv22（ラウンド55、EXP-0066）はNNUE分布更新で、
    // 探索構成はLv21と同一で重みだけが新しい。段階表の差分が
    // 静かに広がると判定の帰属（重みのみの差）が壊れるため固定する。
    #[test]
    fn difficulty_lv22_same_search_as_lv21_new_weights() {
        assert_eq!(difficulty_count(), 24);
        assert_eq!(difficulty_config(22), difficulty_config(21));
        assert_eq!(
            difficulty_level(22).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv22.json")
        );
    }

    // why: 静止探索TTのprobeはEXP-0062の凍結定義どおり、入口で
    // ハッシュ全一致しflag条件（exactは常時、lowerは値≥beta、
    // upperは値≤alpha）を満たすとき保存値をそのまま返さなければ
    // ならない。配線漏れ（probeが実経路で発火しない）や条件の
    // 取り違えは、速度実測で通過した構成と別物になるため、
    // quiescence実経路で保存値が返ることを固定する。
    #[test]
    fn qsearch_tt_probe_returns_stored_value_by_flag() {
        let sfen = "k8/4g4/4p4/9/4R4/9/9/9/4K4 b - 1";
        let probe = |flag: u8, value: i32, alpha: i32, beta: i32, ply: i32| {
            let mut board = Board::from_sfen(sfen);
            let mut searcher = Searcher {
                config: difficulty_config(21),
                ..Searcher::default()
            };
            searcher.qtt[(board.hash & TT_MASK) as usize] = TTEntry {
                hash: board.hash,
                depth: 0,
                flag,
                best_move: 0,
                value,
            };
            searcher.quiescence(&mut board, alpha, beta, ply).unwrap()
        };
        // exactは窓によらず保存値を返す（再計算なら346になる局面）。
        assert_eq!(probe(0, 12345, -INF, INF, 0), 12345);
        // lowerは値≥betaのときだけ、upperは値≤alphaのときだけ返す。
        assert_eq!(probe(1, 500, 0, 400, 0), 500);
        assert_eq!(probe(1, 500, 0, 501, 0), 346);
        assert_eq!(probe(2, -500, -400, INF, 0), -500);
        assert_eq!(probe(2, -500, -501, INF, 0), 346);
        // 詰み値は通常TTと同じply正規化で戻す（保存値MATE-2を
        // ply5で引くとMATE-7）。
        assert_eq!(probe(0, MATE_SCORE - 2, -INF, INF, 5), MATE_SCORE - 7);
        // 空きスロット（hash=0）やハッシュ不一致のエントリは
        // 保存値を返さず再計算する（2026-12-24ミューテーション
        // 監査で hash 照合の &&→|| が検出漏れだったため固定）。
        let mut board = Board::from_sfen(sfen);
        for stored_hash in [0, board.hash ^ 1] {
            let mut searcher = Searcher {
                config: difficulty_config(21),
                ..Searcher::default()
            };
            searcher.qtt[(board.hash & TT_MASK) as usize] = TTEntry {
                hash: stored_hash,
                depth: 0,
                flag: 0,
                best_move: 0,
                value: 12345,
            };
            assert_eq!(searcher.quiescence(&mut board, -INF, INF, 0).unwrap(), 346);
        }
    }

    // why: 静止探索TTは正常終了時にだけ入口の窓に対してflagを
    // 決めて保存し、再訪では入口処理を省いて即returnするのが
    // 速度利益の本体である。保存漏れ・Timeout時の部分結果保存は
    // 凍結定義違反のため、保存と再訪ノード数、制限到達時に
    // 保存しないことを固定する。
    #[test]
    fn qsearch_tt_stores_on_completion_and_revisit_is_one_node() {
        let sfen = "k8/4g4/4p4/9/4R4/9/9/9/4K4 b - 1";
        let mut board = Board::from_sfen(sfen);
        let hash = board.hash;
        let mut searcher = Searcher {
            config: difficulty_config(21),
            ..Searcher::default()
        };
        // S2も有効な候補構成では、損な取る手が省略され入口のみ。
        let value = searcher.quiescence(&mut board, -INF, INF, 0).unwrap();
        assert_eq!(value, 346);
        let entry = searcher.qtt[(hash & TT_MASK) as usize];
        assert_eq!(entry.hash, hash);
        assert_eq!(entry.depth, 0);
        assert_eq!(entry.best_move, 0);
        assert_eq!(entry.flag, 0);
        assert_eq!(entry.value, 346);
        // 再訪はノード計数1回だけで保存値を返す。
        let nodes_before = searcher.nodes;
        let again = searcher.quiescence(&mut board, -INF, INF, 0).unwrap();
        assert_eq!(again, 346);
        assert_eq!(searcher.nodes - nodes_before, 1);
        // 制限到達（Timeout）では保存しない。
        let mut limited = Searcher {
            config: difficulty_config(21),
            ..Searcher::default()
        };
        limited.node_limit = Some(1);
        assert!(limited.quiescence(&mut board, -INF, INF, 0).is_err());
        assert_eq!(limited.qtt[(hash & TT_MASK) as usize].hash, 0);
    }

    // why: S2の省略条件はEXP-0062の凍結定義どおりSEE≤-200
    // （境界を含む）かつ着手後に王手にならない取る手だけである。
    // 境界や王手除外を取り違えると影診断でゲート通過した候補と
    // 別物になるため、判定関数の境界を固定する。
    #[test]
    fn qsearch_see_prune_conditions_match_declaration() {
        let on = difficulty_config(21);
        let off = difficulty_config(20);
        assert!(qsearch_see_prune_should_skip(&on, -200, false));
        assert!(qsearch_see_prune_should_skip(&on, -201, false));
        assert!(!qsearch_see_prune_should_skip(&on, -199, false));
        assert!(!qsearch_see_prune_should_skip(&on, 0, false));
        // 王手になる手はSEEが大きく負でも省略しない。
        assert!(!qsearch_see_prune_should_skip(&on, -1000, true));
        // フラグ無効の構成では省略しない。
        assert!(!qsearch_see_prune_should_skip(&off, -1000, false));
    }

    // why: S2は静止探索の実経路で対象手を実際に探索から外さ
    // なければならない（配線漏れの横展開防止）。金に守られた歩を
    // 飛車で取る手（SEE≤-200・非王手）だけがある局面では、
    // 有効時に子探索が消えて入口ノードのみになり、王手になる
    // 同種の取る手は省略されず探索が残ることを固定する。
    #[test]
    fn qsearch_see_prune_skips_losing_non_checking_capture() {
        let run = |sfen: &str, prune: bool| {
            let mut board = Board::from_sfen(sfen);
            let mut config = difficulty_config(20);
            config.use_qsearch_see_prune = prune;
            let mut searcher = Searcher {
                config,
                ..Searcher::default()
            };
            let value = searcher.quiescence(&mut board, -INF, INF, 0).unwrap();
            (value, searcher.nodes)
        };
        // 非王手の損な取る手: 無効時は子探索込み5ノード、有効時は
        // 省略されて入口のみ1ノード。値はどちらもstand_pat。
        let quiet = "k8/4g4/4p4/9/4R4/9/9/9/4K4 b - 1";
        assert_eq!(run(quiet, false), (346, 5));
        assert_eq!(run(quiet, true), (346, 1));
        // 王手になる損な取る手は省略対象外で、探索がそのまま残る。
        let checking = "4k4/5g3/4p4/9/4R4/9/9/9/4K4 b - 1";
        assert_eq!(run(checking, false), (327, 5));
        assert_eq!(run(checking, true), (327, 5));
    }

    // why: 候補フラグ無効側（Lv20）は現行HEADとビット一致で
    // なければならない（Lv1〜Lv20の凍結確認、EXP-0062）。変更前に
    // 採取した固定深さの最善手・評価値・ノード数を固定し、
    // 静止探索まわりの配線変更が既存レベルへ漏れていないことを
    // 示す。
    #[test]
    fn lv20_fixed_depth_result_unchanged_by_candidate_wiring() {
        let cases = [
            (STARTPOS_SFEN, "7g7f", 14, 7507),
            (
                "lnsgkgsnl/1r5b1/ppppppppp/9/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL b - 1",
                "7i6h",
                32,
                16918,
            ),
        ];
        for (sfen, expected_move, expected_score, expected_nodes) in cases {
            let mut board = Board::from_sfen(sfen);
            let mut searcher = Searcher {
                config: difficulty_config(20),
                ..Searcher::default()
            };
            let (m, score) = searcher.search_bestmove(&mut board, 5, None, None);
            assert_eq!(m.map(move_to_usi).as_deref(), Some(expected_move));
            assert_eq!(score, expected_score);
            assert_eq!(searcher.nodes, expected_nodes);
        }
    }

    // why: apply_difficulty は USI の Difficulty 指定を探索器へ
    // 届ける唯一の経路であり、ここが無言で壊れると全段階が
    // 既定値に固定されてしまう。範囲外は丸められることも見る。
    #[test]
    fn apply_difficulty_changes_config() {
        let mut s = Searcher::default();
        s.apply_difficulty(1);
        assert_eq!(s.config, difficulty_config(1));
        assert!(!s.config.use_nmp);
        s.apply_difficulty(99);
        assert_eq!(s.config, difficulty_config(difficulty_count()));
    }

    // why: 置換表の正規化は境界値ちょうど（MATE_SCORE-1000）では
    // 深さを加減しない。境界を含むか否かで詰み距離の扱いが
    // 変わるため、既存の往復テストに加えて境界そのものを固定する。
    #[test]
    fn tt_value_boundary_is_exclusive() {
        assert_eq!(tt_store_value(MATE_SCORE - 1000, 5), MATE_SCORE - 1000);
        assert_eq!(tt_probe_value(MATE_SCORE - 1000, 5), MATE_SCORE - 1000);
        assert_eq!(tt_store_value(-MATE_SCORE + 1000, 5), -MATE_SCORE + 1000);
        assert_eq!(tt_probe_value(-MATE_SCORE + 1000, 5), -MATE_SCORE + 1000);
        // 境界の1つ内側は正規化の対象になる
        assert_eq!(tt_store_value(MATE_SCORE - 999, 5), MATE_SCORE - 994);
        assert_eq!(tt_store_value(-MATE_SCORE + 999, 5), -MATE_SCORE + 994);
    }

    // why: キラー手は新しい手を先頭へ、前の手を2番手へずらして
    // 記録し、同じ手の再記録では入れ替えない。この順序が
    // 並び替えの前提になっている。
    #[test]
    fn record_killer_shifts_previous() {
        let mut s = Searcher::default();
        s.record_killer(0, 111);
        s.record_killer(0, 222);
        assert_eq!(s.killers[0], [222, 111]);
        s.record_killer(0, 222);
        assert_eq!(s.killers[0], [222, 111]);
        s.record_killer(3, 333);
        assert_eq!(s.killers[3], [333, u16::MAX]);
    }

    // why: 履歴キーは（手番, 駒種, 移動先）で分離し、同一の組では
    // 割れず、手番・駒種・移動先のいずれかが違えば分かれることが
    // EXP-0068候補の定義そのものである。衝突率20.32%（対局中蓄積）
    // の是正はこの分離でしか測れない。
    #[test]
    fn history_split_index_separates_turn_piece_and_to() {
        let base = history_split_index(SENTE, PAWN, 40);
        assert_eq!(base, history_split_index(SENTE, PAWN, 40));
        assert_ne!(base, history_split_index(crate::board::GOTE, PAWN, 40));
        assert_ne!(base, history_split_index(SENTE, GOLD, 40));
        assert_ne!(base, history_split_index(SENTE, PAWN, 41));
        assert!(base < HISTORY_SPLIT_SIZE);
    }

    // why: 履歴値は上限50,000で飽和し、成り加点10万・キラー加点
    // 100万を決して追い越さないことがスケール是正の保証である。
    // 深い探索の更新を繰り返しても上限を超えないことを固定する。
    #[test]
    fn history_split_value_saturates_at_cap() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        let m = board.parse_usi_move("7g7f");
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        for _ in 0..1000 {
            s.record_history(&board, m, 10);
        }
        assert_eq!(s.history_bonus(&board, m), HISTORY_SPLIT_CAP as i64);
    }

    // why: 探索開始時の半減で古い蓄積が指数的に薄まることが、
    // 全消去せずに単調増加を止める設計の前提である。半減が
    // 実際に効くことと、フラグ無効時は従来履歴が不変であることを
    // 固定する。
    #[test]
    fn history_split_decays_by_half_at_search_start() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        let m = board.parse_usi_move("7g7f");
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        s.record_history(&board, m, 10);
        assert_eq!(s.history_bonus(&board, m), 100);
        s.decay_history_split();
        assert_eq!(s.history_bonus(&board, m), 50);
        // フラグ無効時は従来表を使い、減衰の対象にならない
        let mut s2 = Searcher::default();
        s2.config.use_history_key_split = false;
        s2.record_history(&board, m, 10);
        s2.decay_history_split();
        assert_eq!(s2.history_bonus(&board, m), 100);
    }

    // why: 打ち手の履歴キーは打つ駒種で決まり、同じ駒種・移動先の
    // 盤上手と同じキーになることが宣言の定義である。駒種が違えば
    // 分かれることも合わせて固定する。
    #[test]
    fn history_split_drop_uses_dropped_piece_type() {
        let board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b GP 1");
        let drop_gold = board.parse_usi_move("G*5e");
        let drop_pawn = board.parse_usi_move("P*5e");
        assert_eq!(history_piece_type(&board, drop_gold), GOLD);
        assert_eq!(history_piece_type(&board, drop_pawn), PAWN);
        assert_ne!(
            history_split_index(
                board.turn,
                history_piece_type(&board, drop_gold),
                move_to_sq(drop_gold)
            ),
            history_split_index(
                board.turn,
                history_piece_type(&board, drop_pawn),
                move_to_sq(drop_pawn)
            )
        );
    }

    // why: TT保存深さは王手延長前の名目深さとし、探索深さ自体は
    // 変えないことがEXP-0059の凍結定義である。フラグ有効時は
    // 名目深さ、無効時は従来どおり延長後の深さを返すことを固定する。
    #[test]
    fn tt_store_depth_uses_nominal_when_enabled() {
        let mut config = SearchConfig::BASE;
        config.use_tt_nominal_depth = true;
        assert_eq!(tt_store_depth(&config, 3, 4), 3);
        config.use_tt_nominal_depth = false;
        assert_eq!(tt_store_depth(&config, 3, 4), 4);
    }

    // why: Lv23候補行はLv22構成に束ね2部品だけを足したもので、
    // 既存レベルの構成を変えないことが判定の帰属の前提である。
    #[test]
    fn lv23_candidate_adds_only_bundle_flags() {
        let lv22 = difficulty_config(22);
        let lv23 = difficulty_config(23);
        assert!(!lv22.use_history_key_split && !lv22.use_tt_nominal_depth);
        assert!(lv23.use_history_key_split && lv23.use_tt_nominal_depth);
        let mut expected = lv22;
        expected.use_history_key_split = true;
        expected.use_tt_nominal_depth = true;
        assert_eq!(lv23, expected);
        assert_eq!(
            difficulty_level(23).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv23.json")
        );
    }

    // why: Lv24（ラウンド58、EXP-0069）はNNUE再学習で、探索構成は
    // Lv23と同一で重みだけが新しい。段階表の差分が静かに広がると
    // 判定の帰属（重みのみの差）が壊れるため固定する。
    #[test]
    fn difficulty_lv24_same_search_as_lv23_new_weights() {
        assert_eq!(difficulty_count(), 24);
        assert_eq!(difficulty_config(24), difficulty_config(23));
        assert_eq!(
            difficulty_level(24).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv24.json")
        );
    }

    // why: move_picker は履歴加点を確保なしで直接計算する形に
    // 変えた（Round 57レビュー指摘1）。分離表・従来表のどちらでも
    // 加点の大きい手が先に取り出される順序が不変であることを、
    // 確保削除の前後で同じ結果になる形で固定する。
    #[test]
    fn move_picker_orders_by_history_bonus_without_allocation() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let legal = board.legal_moves();
        let first = board.parse_usi_move("7g7f");
        let second = board.parse_usi_move("2g2f");
        for split in [true, false] {
            let mut s = Searcher::default();
            s.config.use_history_key_split = split;
            if split {
                let idx = |m: u16| {
                    history_split_index(board.turn, history_piece_type(&board, m), move_to_sq(m))
                };
                s.history_split[idx(first)] = 40_000;
                s.history_split[idx(second)] = 30_000;
            } else {
                s.history[first as usize] = 40_000;
                s.history[second as usize] = 30_000;
            }
            let mut picker = s.move_picker(&board, legal.clone(), None, 0);
            assert_eq!(picker.next(&board, s.config), Some(first), "split={split}");
            assert_eq!(picker.next(&board, s.config), Some(second), "split={split}");
        }
    }

    // why: 上限ちょうど・上限直下・奇数半減の境界は、飽和と
    // 切り捨ての向きを決める。境界がずれると順序付けスケールへの
    // 侵入や蓄積の寿命が静かに変わるため固定する。
    #[test]
    fn history_split_cap_and_decay_boundaries() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        let m = board.parse_usi_move("7g7f");
        let idx = history_split_index(board.turn, history_piece_type(&board, m), move_to_sq(m));
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        // 上限直下から小さく加算して上限ちょうどに届く
        s.history_split[idx] = HISTORY_SPLIT_CAP - 1;
        s.record_history(&board, m, 1);
        assert_eq!(s.history_bonus(&board, m), HISTORY_SPLIT_CAP as i64);
        // 上限到達後は加算しても増えない
        s.record_history(&board, m, 1);
        assert_eq!(s.history_bonus(&board, m), HISTORY_SPLIT_CAP as i64);
        // 奇数値の半減は切り捨て（101 -> 50）
        s.history_split[idx] = 101;
        s.decay_history_split();
        assert_eq!(s.history_bonus(&board, m), 50);
    }

    // why: 後手番・成駒でも記録と参照が同じキーに一致し、盤上手と
    // 打ち手が同じ駒種・移動先で同一キーになることが宣言の定義
    // である。手番や駒種の取り違えは衝突是正を静かに壊す。
    #[test]
    fn history_split_gote_promoted_and_drop_share_keys() {
        // 後手番: 記録した手の加点が参照でき、先手キーとは分かれる
        let board =
            Board::from_sfen("lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL w - 1");
        let m = board.parse_usi_move("3c3d");
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        s.record_history(&board, m, 10);
        assert_eq!(s.history_bonus(&board, m), 100);
        assert_eq!(
            s.history_split[history_split_index(SENTE, PAWN, move_to_sq(m))],
            0
        );
        // 成駒（と金）は成駒種のキーで記録・参照される
        let board = Board::from_sfen("4k4/9/9/9/4+P4/9/9/9/4K4 b - 1");
        let m = board.parse_usi_move("5e5d");
        assert_eq!(history_piece_type(&board, m), crate::board::PPAWN);
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        s.record_history(&board, m, 10);
        assert_eq!(s.history_bonus(&board, m), 100);
        assert_eq!(
            s.history_split[history_split_index(SENTE, PAWN, move_to_sq(m))],
            0
        );
        // 同じ駒種・移動先の盤上手と打ち手は同一キー
        let board = Board::from_sfen("4k4/9/9/9/9/9/4P4/9/4K4 b P 1");
        let board_move = board.parse_usi_move("5g5f");
        let drop = board.parse_usi_move("P*5f");
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        s.record_history(&board, board_move, 10);
        assert_eq!(s.history_bonus(&board, drop), 100);
    }

    // why: 半減は探索開始時に1回だけ効くことが、蓄積の寿命の
    // 前提である。呼び出し削除や二重化（反復深化の深さごとの
    // 半減）を拾うため、探索が即終了する宣言可能局面でも
    // ちょうど1回分だけ薄まることを固定する。
    #[test]
    fn history_split_decays_once_per_search_call() {
        let mut board = Board::from_sfen("1R2K2R1/1B5B1/GGGGGGGGG/9/9/9/9/9/4k4 b - 1");
        let mut s = Searcher::default();
        s.config.use_history_key_split = true;
        s.history_split[0] = 101;
        let (m, score) = s.search_bestmove(&mut board, 3, None, None);
        assert_eq!(m, None);
        assert_eq!(score, MATE_SCORE);
        assert_eq!(s.history_split[0], 50);
    }

    // why: TT名目深さは保存・置換・probeの組み合わせで割引
    // ヒットを消すことが目的であり、ヘルパー単体では実経路の
    // 配線（nominal_depth捕捉・保存・置換比較）を保証できない。
    // 王手局面で保存深さが名目深さになること、同深さの既存
    // エントリは置換され深いエントリは置換されないこと、
    // 名目深さ+1の要求で割引ヒットしないことを固定する。
    #[test]
    fn tt_nominal_depth_store_replace_and_probe() {
        // 先手玉5iが後手飛車5aに王手されている局面
        let sfen = "4r4/9/9/9/9/9/9/9/4K3k b - 1";
        let make = |nominal: bool| {
            let mut config = difficulty_config(22);
            config.use_tt_nominal_depth = nominal;
            Searcher {
                config,
                ..Searcher::default()
            }
        };
        // 保存深さ: 名目深さ有効時は2（延長後の3ではない）、
        // 無効時は従来どおり3
        for (nominal, expected) in [(true, 2u8), (false, 3u8)] {
            let mut board = Board::from_sfen(sfen);
            let mut s = make(nominal);
            s.negamax(&mut board, 2, -INF, INF, 1, true).unwrap();
            let slot = s.tt[(board.hash & TT_MASK) as usize];
            assert_eq!(slot.hash, board.hash, "nominal={nominal}");
            assert_eq!(slot.depth, expected, "nominal={nominal}");
        }
        // 置換境界: 同じ深さ（名目2）の既存エントリは置換され、
        // 深い（3）エントリは置換されない。flag=1・値がbeta未満
        // なのでprobeでは即returnしない
        for (slot_depth, replaced) in [(2u8, true), (3u8, false)] {
            let mut board = Board::from_sfen(sfen);
            let mut s = make(true);
            s.tt[(board.hash & TT_MASK) as usize] = TTEntry {
                hash: board.hash,
                depth: slot_depth,
                flag: 1,
                best_move: 0,
                value: -500_000,
            };
            s.negamax(&mut board, 2, -INF, INF, 1, true).unwrap();
            let slot = s.tt[(board.hash & TT_MASK) as usize];
            assert_eq!(slot.value != -500_000, replaced, "slot_depth={slot_depth}");
        }
        // probe: 名目深さ2で保存した結果は、名目深さ3の要求では
        // 割引ヒットせず実際に探索する（ノードが1つで終わらない）
        let mut board = Board::from_sfen(sfen);
        let mut s = make(true);
        s.negamax(&mut board, 2, -INF, INF, 1, true).unwrap();
        s.nodes = 0;
        s.negamax(&mut board, 3, -INF, INF, 1, true).unwrap();
        assert!(s.nodes > 1, "nodes={}", s.nodes);
    }

    // why: 入玉宣言筋では割引ヒットが読みを打ち切っていたことが
    // 実装時に確認できた（評価-8,036→-999,995、ノード205→583）。
    // TT名目深さ有効時に宣言筋を詰み水準まで読むことを回帰として
    // 固定し、配線が外れたら検出できるようにする。
    #[test]
    fn tt_nominal_depth_reads_nyugyoku_line() {
        let mut board = Board::from_sfen("4K4/9/9/9/4R4/9/ggggggg2/1b5b1/1r2k2r1 b - 1");
        let mut config = difficulty_config(22);
        config.use_tt_nominal_depth = true;
        let mut s = Searcher {
            config,
            ..Searcher::default()
        };
        let (m, score) = s.search_bestmove(&mut board, 3, None, None);
        assert_eq!(m, Some(board.parse_usi_move("5e5g")));
        assert_eq!(score, -999_995);
    }

    // why: 並び替えは Difficulty の段階で意味が変わる。最強構成
    // （Lv5）では損な取る手が静かな手より後ろへ下がり、Lv1 では
    // MVV-LVA の加点で取る手が前に出ることを、同じ局面で固定する。
    #[test]
    fn ordered_moves_follow_difficulty_config() {
        let mut board = Board::from_sfen("k7r/9/9/4r3p/4P4/9/9/8R/4KG3 b - 1");
        let moves: Vec<u16> = board
            .legal_moves()
            .into_iter()
            .filter(|m| {
                let u = move_to_usi(*m);
                u == "5e5d" || u == "1h1d" || u == "4i4h"
            })
            .collect();
        assert_eq!(moves.len(), 3);
        let pos = |ordered: &[u16], usi: &str| {
            ordered.iter().position(|m| move_to_usi(*m) == usi).unwrap()
        };
        // Lv5（既定）: 得な取る手が先頭、損な取る手は静かな手より後ろ
        let s = Searcher::default();
        let ordered = s.ordered_moves(&board, moves.clone(), None, 0);
        assert_eq!(move_to_usi(ordered[0]), "5e5d");
        assert!(pos(&ordered, "1h1d") > pos(&ordered, "4i4h"));
        // Lv1: 損な取る手でも MVV-LVA の加点で静かな手より前に出る
        let mut s1 = Searcher::default();
        s1.apply_difficulty(1);
        let ordered = s1.ordered_moves(&board, moves, None, 0);
        assert_eq!(move_to_usi(ordered[0]), "5e5d");
        assert!(pos(&ordered, "1h1d") < pos(&ordered, "4i4h"));
    }

    // why: 反復深化では前深さの最善手が次深さでも最善であることが
    // 多く、ルートで最初に全窓探索するとPVSの剪定が効く。フラグ有効時
    // のみ前深さ最善手をルート先頭に置き、無効時（既存段階）は
    // 従来の順序を変えないことを固定する。
    #[test]
    fn root_moves_put_prev_best_first_only_when_enabled() {
        let mut board = Board::from_sfen("k7r/9/9/4r3p/4P4/9/9/8R/4KG3 b - 1");
        let quiet = board
            .legal_moves()
            .into_iter()
            .find(|m| move_to_usi(*m) == "4i4h")
            .unwrap();
        let mut s = Searcher::default();
        s.config.use_root_prev_best = true;
        let ordered = s.root_moves(&mut board, Some(quiet));
        assert_eq!(ordered[0], quiet);
        s.config.use_root_prev_best = false;
        let ordered = s.root_moves(&mut board, Some(quiet));
        assert_ne!(ordered[0], quiet);
    }

    // why: キラー手・成り・履歴の加点は、取る手の加点がない手同士の
    // 順序を決める。キラー1番手 > キラー2番手 > 成り > 履歴 >
    // 無加点、という優先順位を固定する。
    #[test]
    fn ordered_moves_secondary_bonuses() {
        let mut board = Board::from_sfen("k7r/9/6P2/4r3p/4P4/9/9/8R/4KG3 b - 1");
        let pick = |board: &mut Board, usi: &str| {
            board
                .legal_moves()
                .into_iter()
                .find(|m| move_to_usi(*m) == usi)
                .unwrap()
        };
        let killer1 = pick(&mut board, "4i4h");
        let killer2 = pick(&mut board, "1h1g");
        let promo = pick(&mut board, "3c3b+");
        let hist = pick(&mut board, "5i6i");
        let plain = pick(&mut board, "1h2h");
        let mut s = Searcher {
            config: difficulty_config(22),
            ..Searcher::default()
        };
        s.record_killer(0, killer2);
        s.record_killer(0, killer1);
        s.history[hist as usize] = 5000;
        let ordered = s.ordered_moves(&board, vec![plain, hist, promo, killer2, killer1], None, 0);
        assert_eq!(ordered, vec![killer1, killer2, promo, hist, plain]);
    }

    // why: 3段の取り合いでは、利得列を後方へ畳み込む計算が要る。
    // 飛車で歩を取り、歩で取り返され、角でさらに取り返す交換が
    // -680 になることを固定し、畳み込みの符号ミスを検出する。
    #[test]
    fn see_three_stage_exchange() {
        let board = Board::from_sfen("k6B1/9/4p4/4p4/9/9/9/4R4/4K4 b - 1");
        assert_eq!(see(&board, board.parse_usi_move("5h5d")), -680);
    }

    // why: SEEは打ち手と取らない手では定義上0であり、並び替え側が
    // この前提で分岐しているため固定する。
    #[test]
    fn see_zero_for_drop_and_quiet() {
        let board = Board::from_sfen("4k4/9/9/4p4/4G4/9/9/9/4K4 b G 1");
        assert_eq!(see(&board, board.parse_usi_move("5e5f")), 0);
        assert_eq!(see(&board, board.parse_usi_move("G*5d")), 0);
    }

    // why: 1手詰みを見つけられることは、探索と手生成が連携して
    // 正しく動く最小の証拠になる。
    #[test]
    fn mate_in_1() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "G*5b");
        assert!(score > MATE_SCORE - 100);
    }

    // why: USI の info 行は GUI 表示と対局計測の記録の材料であり、
    // 深さごとに増えていくこと、最後の情報が返り値と一致すること、
    // 読み筋の先頭が最善手であることを固定する。
    #[test]
    fn search_info_reports_each_depth() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        let mut infos: Vec<(i32, u64, i32, Vec<u16>)> = Vec::new();
        let (m, score) =
            searcher.search_bestmove_with_info(&mut board, 4, None, None, &mut |info| {
                infos.push((info.depth, info.nodes, info.score, info.pv.clone()))
            });
        assert_eq!(infos.len(), 4);
        assert_eq!(infos[0].0, 1);
        assert_eq!(infos[3].0, 4);
        assert!(infos.windows(2).all(|w| w[0].1 < w[1].1));
        assert_eq!(infos[3].2, score);
        assert_eq!(infos[3].3.first(), m.as_ref());
    }

    // why: 読み筋は置換表を辿って複数手続くはずで、各手はその局面で
    // 合法でなければならない。辿る条件を壊す変異（即座に止まる、
    // 衝突したスロットの手を拾う等）はここで検出する。
    // ミューテーションテスト（2026-12-05）で extract_pv の
    // 検出漏れが10個中8個あったため追加した。
    #[test]
    fn pv_follows_tt_with_legal_moves() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        let mut last_pv: Vec<u16> = Vec::new();
        searcher.search_bestmove_with_info(&mut board, 4, None, None, &mut |info| {
            last_pv = info.pv.clone();
        });
        assert!(last_pv.len() >= 2, "pv too short: {last_pv:?}");
        assert!(last_pv.len() <= 4, "pv longer than depth: {last_pv:?}");
        let mut pos = Board::from_sfen(STARTPOS_SFEN);
        for m in &last_pv {
            assert!(
                pos.legal_moves().contains(m),
                "pv move {m} not legal in {}",
                pos.to_sfen()
            );
            pos.make_move(*m);
        }
    }

    // why: 合法手がない局面は手番側の負けとして -MATE_SCORE を
    // 返さなければならない。符号を落とす変異はここで検出する。
    #[test]
    fn no_legal_moves_is_mate_score() {
        let mut board = Board::from_sfen("4k4/4G4/4G4/9/9/9/9/9/4K4 w - 1");
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(m, None);
        assert_eq!(score, -MATE_SCORE);
    }

    // why: 十分な時間制限を与えたら探索は深さまで到達しなければ
    // ならない。締切計算の符号を壊す変異（締切が過去になる）は
    // 即座に打ち切られるため、ここで検出する。
    #[test]
    fn generous_time_limit_reaches_depth() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        let mut depths = 0;
        searcher.search_bestmove_with_info(&mut board, 4, Some(5.0), None, &mut |_| {
            depths += 1;
        });
        assert_eq!(depths, 4);
    }

    // why: ノード制限は上限として働くもので、到達前に探索を
    // 止めてはならない。不等号を反転する変異はここで検出する。
    #[test]
    fn node_limit_does_not_stop_early() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        searcher.search_bestmove(&mut board, 10, None, Some(200_000));
        assert!(searcher.nodes > 10_000, "nodes={}", searcher.nodes);
        assert!(searcher.nodes < 300_000, "nodes={}", searcher.nodes);
    }

    // why: 教師生成ツールが USI エンジンと同じ NNUE 評価器を
    // 使えるよう、重み読み込みで評価器が NNUE に切り替わる
    // ことを固定する。
    #[test]
    fn load_nnue_switches_evaluator() {
        let net = Network::new(7);
        let path = std::env::temp_dir().join("shogi_test_load_nnue.json");
        net.save(path.to_str().unwrap()).unwrap();
        let board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1");
        let mut searcher = Searcher::default();
        let pst = searcher.static_evaluate(&board);
        searcher.load_nnue(path.to_str().unwrap(), true).unwrap();
        assert!(matches!(searcher.evaluator, Evaluator::Nnue(_)));
        assert_ne!(pst, searcher.static_evaluate(&board));
        let _ = std::fs::remove_file(path);
    }

    // why: 読み筋抽出の安い検査は、置換表の衝突時に盤面を壊す手
    // （相手の駒を動かす、空きマスから動かす、持っていない駒を
    // 打つ）を弾かなければならない。完全な合法性判定の代わりで
    // あるため、弾くべき形を固定する。
    #[test]
    fn pv_move_plausible_rejects_broken_moves() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        assert!(pv_move_plausible(&board, board.parse_usi_move("7g7f")));
        // 相手（後手）の歩を動かす手。
        assert!(!pv_move_plausible(&board, board.parse_usi_move("3c3d")));
        // 空きマスから動かす手。
        assert!(!pv_move_plausible(&board, board.parse_usi_move("5e5d")));
        // 持っていない歩を打つ手。
        assert!(!pv_move_plausible(&board, board.parse_usi_move("P*5e")));
        // 歩を持っていれば打てる。
        let board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b P 1");
        assert!(pv_move_plausible(&board, board.parse_usi_move("P*5e")));
    }

    // why: 3手詰みは静止探索だけでは届かず、本探索の深さと
    // 王手延長が効いていることを示す。
    #[test]
    fn mate_in_3() {
        let mut board = Board::from_sfen("4k4/1S4S2/6G2/9/9/9/9/9/4K4 b GS 1");
        let mut searcher = Searcher::default();
        let (m, _score) = searcher.search_bestmove(&mut board, 5, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "G*6c");
    }

    // why: 置換表の詰みスコア正規化は、保存と参照で深さを打ち消し
    // 合い、通常の評価値はそのまま通ることを確認する。境界の
    // 内外で扱いが変わることも合わせて見る。
    #[test]
    fn tt_value_normalization_roundtrip() {
        for ply in [0, 1, 5, 30] {
            assert_eq!(tt_probe_value(tt_store_value(12345, ply), ply), 12345);
            assert_eq!(tt_probe_value(tt_store_value(-12345, ply), ply), -12345);
            let mate = MATE_SCORE - 10;
            assert_eq!(tt_probe_value(tt_store_value(mate, ply), ply), mate);
            let mated = -MATE_SCORE + 10;
            assert_eq!(tt_probe_value(tt_store_value(mated, ply), ply), mated);
        }
        // 境界の外（詰みでない値）は深さで変化しない
        assert_eq!(tt_store_value(MATE_SCORE - 1001, 7), MATE_SCORE - 1001);
        assert_eq!(tt_probe_value(-MATE_SCORE + 1001, 7), -MATE_SCORE + 1001);
        // 詰みの値は保存で深さの分だけ離れ、参照で戻る
        assert_eq!(tt_store_value(MATE_SCORE - 10, 3), MATE_SCORE - 7);
        assert_eq!(tt_probe_value(MATE_SCORE - 7, 3), MATE_SCORE - 10);
    }

    // why: SEEの基本形として、守られていない飛車を歩で取る手が
    // 飛車の価値そのままの得になることを固定する。
    #[test]
    fn see_wins_undefended_rook() {
        let board = Board::from_sfen("4k4/9/9/4r4/4P4/9/9/9/4K4 b - 1");
        assert_eq!(see(&board, board.parse_usi_move("5e5d")), 880);
    }

    // why: 守られた駒を取る手では、取り返しで失う駒の分だけ
    // SEEが目減りすることを固定する。
    #[test]
    fn see_discounts_defended_rook() {
        let board = Board::from_sfen("4k4/9/4g4/4r4/4P4/9/9/9/4K4 b - 1");
        assert_eq!(see(&board, board.parse_usi_move("5e5d")), 780);
    }

    // why: 損な取る手（歩を取って飛車で取り返される）が負の値に
    // なることを固定する。順序付けと剪定の判断はこの符号に依存する。
    #[test]
    fn see_losing_capture_is_negative() {
        let board = Board::from_sfen("k3r4/9/9/4p4/9/9/9/4R4/4K4 b - 1");
        assert_eq!(see(&board, board.parse_usi_move("5h5d")), -780);
    }

    // why: 中断反復で完了した改善手が捨てられるのが候補Bの対象で
    // あり、フラグ有効時のみ採用され、前深さ最善手の再評価が
    // 終わる前の中断や同点では採用しないことを固定する。
    #[test]
    fn partial_root_adopt_conditions() {
        let mut config = difficulty_config(14);
        config.use_partial_root = true;
        // 厳密に上回れば採用する。
        assert!(partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            150,
            Some(100),
            false
        ));
        // 同点では採用しない。
        assert!(!partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            100,
            Some(100),
            false
        ));
        // 前深さ最善手の再評価が未完了なら採用しない。
        assert!(!partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            150,
            None,
            false
        ));
        // 暫定手が前深さ最善手と同じなら採用しない。
        assert!(!partial_root_adopt(
            &config,
            Some(10),
            Some(10),
            150,
            Some(100),
            false
        ));
        // 下限確定のみは許可設定がなければ採用しない。
        assert!(!partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            101,
            Some(100),
            true
        ));
        config.use_partial_root_lower_bound = true;
        assert!(partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            101,
            Some(100),
            true
        ));
        // フラグ自体が無効なら採用しない。
        config.use_partial_root = false;
        assert!(!partial_root_adopt(
            &config,
            Some(10),
            Some(20),
            150,
            Some(100),
            false
        ));
    }

    // why: 候補フラグ（駒打ちLMR・SEE成り増分・中断反復採用）は
    // 既存段階ではすべて無効でなければならない。既存Lv1〜14の
    // 探索を変えると、過去の判定と比較できなくなるため。
    #[test]
    fn candidate_flags_off_in_existing_levels() {
        // Lv15候補は束ね2フラグだけがLv14との差分である。
        let mut expected = difficulty_config(14);
        expected.use_drop_lmr = true;
        expected.use_see_promotion_gain = true;
        assert_eq!(difficulty_config(15), expected);
        assert_eq!(
            difficulty_level(15).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv15.json")
        );
        for lv in 1..=14 {
            let c = difficulty_config(lv);
            assert!(!c.use_drop_lmr, "Lv{lv}");
            assert!(!c.use_see_promotion_gain, "Lv{lv}");
            assert!(!c.use_partial_root, "Lv{lv}");
            assert!(!c.use_partial_root_lower_bound, "Lv{lv}");
        }
    }

    // why: Lv16候補はLv15との差分が静止探索入口の詰み1手検出だけ
    // でなければならない。差分が増えると判定結果の帰属が曖昧になる。
    #[test]
    fn difficulty_lv16_candidate_differs_only_by_qsearch_mate1() {
        let mut expected = difficulty_config(15);
        expected.use_qsearch_mate1_drop = true;
        expected.qsearch_mate1_safe_limit = 2;
        assert_eq!(difficulty_config(16), expected);
        assert_eq!(
            difficulty_level(16).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv16.json")
        );
        for lv in 1..=15 {
            assert!(!difficulty_config(lv).use_qsearch_mate1_drop, "Lv{lv}");
        }
    }

    // why: 検出器は既知の1手詰み（金打ち）を見つけなければ、
    // 捕捉率の測定自体が意味を持たないため。
    #[test]
    fn qsearch_mate1_finds_gold_drop_mate() {
        // 安全な逃げ場は4a・6aの2つで入口条件を満たし、G*5bが詰み。
        let mut board = Board::from_sfen("4k4/9/3GSG3/9/9/9/9/9/4K4 b G 1");
        assert_eq!(
            qsearch_mate1_drop(&mut board, 2, false).map(move_to_usi),
            Some("G*5b".to_string())
        );
        // 代替設計（安全な逃げ場1以下）では入口条件で外れる。
        assert_eq!(qsearch_mate1_drop(&mut board, 1, false), None);
    }

    // why: 打ち歩詰めは反則であり、歩打ちでしか詰まない局面で
    // 詰みを報告すると偽の詰み報告になるため、報告しないことを固定する。
    #[test]
    fn qsearch_mate1_never_reports_pawn_drop_mate() {
        let mut board = Board::from_sfen("4k4/9/2N1G1N2/9/9/9/9/9/4K4 b P 1");
        assert_eq!(qsearch_mate1_drop(&mut board, 2, false), None);
        assert_eq!(qsearch_mate1_drop(&mut board, 1, false), None);
    }

    // why: 初期局面のような詰みのない局面で誤報告しないことが、
    // 偽報告ゼロの前提になるため。
    #[test]
    fn qsearch_mate1_none_at_startpos() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        assert_eq!(qsearch_mate1_drop(&mut board, 2, false), None);
    }

    // why: 入口絞り込み（金・銀・桂の持ち駒あり、安全な逃げ場が
    // 上限以下）が外れた局面では検出を行わないことが、追加コスト
    // 5%以下という診断結果の前提であるため固定する。
    #[test]
    fn qsearch_mate1_gate_blocks_detection() {
        // 金打ち詰み（G*5b）はあるが、安全な逃げ場が多く入口条件で外れる。
        let mut board = Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        assert_eq!(qsearch_mate1_drop(&mut board, 2, false), None);
        // 金・銀・桂の持ち駒がない場合も検出を行わない。
        let mut board = Board::from_sfen("4k4/9/3GSG3/9/9/9/9/9/4K4 b R 1");
        assert_eq!(qsearch_mate1_drop(&mut board, 2, false), None);
    }

    // why: 検出器の報告が素朴な全合法手判定の詰み手一覧に含まれ
    // ないものは偽の詰み報告であり、探索の正しさを壊す。ランダム
    // 対局の局面で照合し、誤報告ゼロを固定する（取りこぼしは許す）。
    #[test]
    fn qsearch_mate1_never_false_reports_on_random_playouts() {
        for seed in 1..=6u64 {
            let moves = random_playout(seed, 200);
            for ply in (0..=moves.len()).step_by(2) {
                let mut board = board_after(&moves[..ply]);
                if board.in_check(board.turn) {
                    continue;
                }
                for limit in [1, 2] {
                    if let Some(m) = qsearch_mate1_drop(&mut board, limit, false) {
                        board.make_move(m);
                        let is_mate = board.in_check(board.turn) && board.legal_moves().is_empty();
                        board.unmake_move();
                        assert!(
                            is_mate,
                            "誤報告 seed={seed} ply={ply} limit={limit} move={} sfen={}",
                            move_to_usi(m),
                            board.to_sfen()
                        );
                    }
                }
            }
        }
    }

    // why: 静止探索入口で詰み1手を見つけたら、相手が次の手番で
    // 詰む距離の詰み値を返さなければならない。距離の符号や演算が
    // 崩れると詰み筋の優劣比較が狂うため、値を正確に固定する。
    #[test]
    fn qsearch_mate1_returns_mate_score_at_ply_plus_one() {
        let mut s = Searcher::default();
        s.apply_difficulty(16);
        let mut board = Board::from_sfen("4k4/9/3GSG3/9/9/9/9/9/4K4 b G 1");
        assert_eq!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap(),
            MATE_SCORE - 1
        );
        assert_eq!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 3)
                .unwrap(),
            MATE_SCORE - 4
        );
        // 検出無効の段階では詰み値にならない。
        s.apply_difficulty(15);
        assert!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap()
                < MATE_SCORE - 1000
        );
    }

    // why: 候補を相手玉から距離2以内に限ることが追加コストの前提
    // であり、距離判定そのものを固定する。
    #[test]
    fn sq_cheb_measures_king_distance() {
        // 5a（添字4）から5c（添字22）は距離2、5d（添字31）は距離3。
        assert_eq!(sq_cheb(22, 4), 2);
        assert_eq!(sq_cheb(31, 4), 3);
        assert_eq!(sq_cheb(4, 4), 0);
    }

    // why: 打ち手候補の生成は駒の動きの定義に依存する。定義が
    // 崩れると詰み手を取りこぼすため、駒種ごとに固定する。
    #[test]
    fn drop_step_moves_match_piece_rules() {
        use crate::board::{GOLD, KNIGHT, SILVER};
        assert_eq!(drop_step_moves(KNIGHT), &[(-1, -2), (1, -2)]);
        assert_eq!(
            drop_step_moves(SILVER),
            &[(0, -1), (-1, -1), (1, -1), (-1, 1), (1, 1)]
        );
        assert_eq!(
            drop_step_moves(GOLD),
            &[(0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0), (0, 1)]
        );
        assert!(drop_step_moves(crate::board::PAWN).is_empty());
    }

    // why: 合駒の判定は滑り駒かどうかで分岐する。分類が崩れると
    // 逃げ手を見落として偽の詰み報告になるため固定する。
    #[test]
    fn is_slider_classification() {
        use crate::board::{BISHOP, DRAGON, GOLD, HORSE, KING, KNIGHT, LANCE, PAWN, ROOK, SILVER};
        for t in [LANCE, BISHOP, ROOK, HORSE, DRAGON] {
            assert!(is_slider(t), "{t}");
        }
        for t in [PAWN, KNIGHT, SILVER, GOLD, KING] {
            assert!(!is_slider(t), "{t}");
        }
    }

    // why: 逃げ手の生成で強制成りを誤ると、非合法な逃げ手を
    // 数えたり合法な逃げ手を落としたりして詰み判定が狂うため固定する。
    #[test]
    fn forced_promotion_boundaries() {
        use crate::board::{GOTE, KNIGHT, LANCE, PAWN, SENTE, SILVER};
        // 先手: 歩・香は1段目（添字0〜8）、桂は1〜2段目で強制成り。
        assert!(forced_promotion(PAWN, SENTE, 4));
        assert!(!forced_promotion(PAWN, SENTE, 13));
        assert!(forced_promotion(LANCE, SENTE, 0));
        assert!(!forced_promotion(LANCE, SENTE, 9));
        assert!(forced_promotion(KNIGHT, SENTE, 13));
        assert!(!forced_promotion(KNIGHT, SENTE, 22));
        // 後手は逆側。
        assert!(forced_promotion(PAWN, GOTE, 76));
        assert!(!forced_promotion(PAWN, GOTE, 67));
        assert!(forced_promotion(KNIGHT, GOTE, 67));
        assert!(!forced_promotion(KNIGHT, GOTE, 58));
        // 銀は強制成りにならない。
        assert!(!forced_promotion(SILVER, SENTE, 4));
        assert!(!forced_promotion(SILVER, GOTE, 76));
    }

    // why: 入口絞り込みの安全な逃げ場の数え方が崩れると、検出の
    // 追加コストと捕捉率の前提が崩れるため、境界を固定する。
    #[test]
    fn king_safe_at_most_counts_safe_squares() {
        use crate::board::SENTE;
        // 金・銀・金に囲まれた玉: 安全な逃げ場は4a・6aの2つ。
        let board = Board::from_sfen("4k4/9/3GSG3/9/9/9/9/9/4K4 b G 1");
        let king = board.king_square(-SENTE);
        assert!(king_safe_at_most(&board, SENTE, king, 2));
        assert!(!king_safe_at_most(&board, SENTE, king, 1));
        assert!(king_safe_at_most(&board, SENTE, king, 3));
        // 初期局面の後手玉は安全な逃げ場が多い。
        let board = Board::from_sfen(STARTPOS_SFEN);
        let king = board.king_square(-SENTE);
        assert!(!king_safe_at_most(&board, SENTE, king, 2));
    }

    // why: 候補生成や逃げ手判定の取りこぼしは捕捉率を下げ、逃げ手の
    // 見落としは偽の詰み報告になる。持ち駒を与えたランダム局面で、
    // 入口条件を満たし距離2以内の打ち手詰みがある場合は検出器が
    // 必ず見つけ、報告は常に本物の詰みであることを素朴判定と
    // 突き合わせて固定する。
    #[test]
    fn qsearch_mate1_matches_naive_with_hands_on_random_playouts() {
        use crate::board::{move_drop_type, move_is_drop, move_to_sq, PAWN, SENTE};
        let mut mate_positions = 0u64;
        for seed in 1..=10u64 {
            let moves = random_playout(seed, 200);
            for ply in 0..=moves.len() {
                let mut board = board_after(&moves[..ply]);
                if board.in_check(board.turn) {
                    continue;
                }
                // 攻め側に一通りの持ち駒を与えて入口条件を満たしやすくする。
                let idx = if board.turn == SENTE { 0 } else { 1 };
                board.hands[idx] = [1, 1, 1, 1, 1, 1, 1];
                let color = board.turn;
                let king = board.king_square(-color);
                // 素朴な正解: 合法手のうち相手に合法手がなくなる手。
                let mut naive_drops = Vec::new();
                for m in board.legal_moves() {
                    board.make_move(m);
                    let is_mate = board.in_check(board.turn) && board.legal_moves().is_empty();
                    board.unmake_move();
                    if is_mate
                        && move_is_drop(m)
                        && move_drop_type(m) != PAWN
                        && sq_cheb(move_to_sq(m), king) <= 2
                    {
                        naive_drops.push(m);
                    }
                }
                let gate = king_safe_at_most(&board, color, king, 2);
                let got = qsearch_mate1_drop(&mut board, 2, false);
                if let Some(m) = got {
                    assert!(
                        naive_drops.contains(&m),
                        "誤報告 seed={seed} ply={ply} move={} sfen={}",
                        move_to_usi(m),
                        board.to_sfen()
                    );
                }
                if gate && !naive_drops.is_empty() {
                    mate_positions += 1;
                    assert!(
                        got.is_some(),
                        "取りこぼし seed={seed} ply={ply} sfen={}",
                        board.to_sfen()
                    );
                }
            }
        }
        assert!(mate_positions > 0, "前提: 詰み局面が標本に含まれる");
    }

    // why: Lv17候補はLv16との差分が盤上駒の詰み1手検出の追加だけ
    // でなければならない。差分が増えると判定結果の帰属が曖昧になる。
    #[test]
    fn difficulty_lv17_candidate_differs_only_by_qsearch_mate1_board() {
        let mut expected = difficulty_config(16);
        expected.use_qsearch_mate1_board = true;
        expected.qsearch_mate1_board_safe_limit = 1;
        assert_eq!(difficulty_config(17), expected);
        assert_eq!(
            difficulty_level(17).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv17.json")
        );
        for lv in 1..=16 {
            assert!(!difficulty_config(lv).use_qsearch_mate1_board, "Lv{lv}");
        }
    }

    // why: 盤上駒検出器は既知の1手詰み（飛車の移動）を見つけなけれ
    // ば、残存見落としの捕捉率測定自体が意味を持たないため。
    #[test]
    fn qsearch_mate1_board_finds_rook_move_mate() {
        // 後手玉9aの安全な逃げ場は0（8a・8bは金7b、9bは角7dの
        // 利き）。飛8d-9dが詰みになる。
        let mut board = Board::from_sfen("k8/9/2G6/1RB6/9/9/9/9/4K4 b - 1");
        let m = qsearch_mate1_board(&mut board, 1, 2).expect("詰み手が見つかる");
        board.make_move(m);
        assert!(board.in_check(board.turn) && board.legal_moves().is_empty());
        board.unmake_move();
    }

    // why: 初期局面のような詰みのない局面で誤報告しないことが、
    // 偽報告ゼロの前提になるため。
    #[test]
    fn qsearch_mate1_board_none_at_startpos() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        assert_eq!(qsearch_mate1_board(&mut board, 1, 2), None);
        assert_eq!(qsearch_mate1_board(&mut board, 2, 2), None);
    }

    // why: 成れるかどうかの境界（移動元・移動先のどちらかが敵陣に
    // 入れば成れる）が崩れると、成りでしか詰まない手を取りこぼすか
    // 非合法な成り手を候補にして詰み判定が狂うため、境界表で固定する。
    #[test]
    fn can_promote_boundaries() {
        use crate::board::{GOLD, GOTE, PAWN, SENTE, SILVER};
        // 先手: 敵陣は1〜3段目（添字の段0〜2）。
        assert!(can_promote(SILVER, SENTE, 22, 13)); // 5c→5b 両方敵陣
        assert!(can_promote(SILVER, SENTE, 31, 22)); // 5d→5c 移動先だけ敵陣
        assert!(can_promote(SILVER, SENTE, 22, 31)); // 5c→5d 移動元だけ敵陣
        assert!(!can_promote(SILVER, SENTE, 40, 31)); // 5e→5d どちらも敵陣外
        assert!(!can_promote(GOLD, SENTE, 22, 13)); // 金は成れない
                                                    // 後手: 敵陣は7〜9段目（添字の段6〜8）。
        assert!(can_promote(SILVER, GOTE, 58, 67)); // 5g→5h 両方敵陣
        assert!(can_promote(SILVER, GOTE, 49, 58)); // 5f→5g 移動先だけ敵陣
        assert!(can_promote(SILVER, GOTE, 58, 49)); // 5g→5f 移動元だけ敵陣
        assert!(!can_promote(SILVER, GOTE, 40, 49)); // 5e→5f どちらも敵陣外
        assert!(can_promote(PAWN, GOTE, 58, 67));
        assert!(!can_promote(GOLD, GOTE, 58, 67));
    }

    // why: 成る手でしか詰まない局面（銀5c→5b成り）でも検出できな
    // ければ、成り候補の生成漏れで捕捉率が落ちるため固定する。
    #[test]
    fn qsearch_mate1_board_finds_promotion_mate() {
        use crate::board::move_is_promotion;
        let mut board = Board::from_sfen("4k4/9/4SG3/9/9/9/9/9/4K4 b - 1");
        let m = qsearch_mate1_board(&mut board, 2, 2).expect("詰み手が見つかる");
        assert!(move_is_promotion(m), "{}", move_to_usi(m));
        // 後手の鏡像局面でも同様に検出できること。
        let mut board = Board::from_sfen("4k4/9/9/9/9/9/4sg3/9/4K4 w - 1");
        let m = qsearch_mate1_board(&mut board, 2, 2).expect("詰み手が見つかる");
        assert!(move_is_promotion(m), "{}", move_to_usi(m));
    }

    // why: 静止探索入口で盤上駒の詰み1手を見つけたら、相手が次の
    // 手番で詰む距離の詰み値を返さなければならない。距離の符号や
    // 演算が崩れると詰み筋の優劣比較が狂うため値を正確に固定する。
    #[test]
    fn qsearch_mate1_board_returns_mate_score_at_ply_plus_one() {
        let mut s = Searcher::default();
        s.apply_difficulty(17);
        let mut board = Board::from_sfen("k8/9/2G6/1RB6/9/9/9/9/4K4 b - 1");
        assert_eq!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap(),
            MATE_SCORE - 1
        );
        assert_eq!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 3)
                .unwrap(),
            MATE_SCORE - 4
        );
        // 検出無効の段階（Lv16）では詰み値にならない。
        s.apply_difficulty(16);
        assert!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap()
                < MATE_SCORE - 1000
        );
    }

    // why: 盤上駒検出の報告が素朴な全合法手判定の詰み手一覧に含ま
    // れないものは偽の詰み報告であり、探索の正しさを壊す。入口条件
    // （安全な逃げ場1以下）を満たし、移動先が相手玉から距離2以内の
    // 盤上駒の詰み手がある場合は必ず見つけ、報告は常に本物の詰み
    // であることをランダム対局の局面で照合する。
    #[test]
    fn qsearch_mate1_board_matches_naive_on_random_playouts() {
        use crate::board::{move_is_drop, move_to_sq};
        let mut mate_positions = 0u64;
        for seed in 1..=10u64 {
            let moves = random_playout(seed, 200);
            for ply in 0..=moves.len() {
                let mut board = board_after(&moves[..ply]);
                if board.in_check(board.turn) {
                    continue;
                }
                let color = board.turn;
                let king = board.king_square(-color);
                let mut naive_board = Vec::new();
                for m in board.legal_moves() {
                    board.make_move(m);
                    let is_mate = board.in_check(board.turn) && board.legal_moves().is_empty();
                    board.unmake_move();
                    if is_mate && !move_is_drop(m) && sq_cheb(move_to_sq(m), king) <= 2 {
                        naive_board.push(m);
                    }
                }
                let gate = king_safe_at_most(&board, color, king, 1);
                let got = qsearch_mate1_board(&mut board, 1, 2);
                if let Some(m) = got {
                    assert!(
                        naive_board.contains(&m),
                        "誤報告 seed={seed} ply={ply} move={} sfen={}",
                        move_to_usi(m),
                        board.to_sfen()
                    );
                }
                if gate && !naive_board.is_empty() {
                    mate_positions += 1;
                    assert!(
                        got.is_some(),
                        "取りこぼし seed={seed} ply={ply} sfen={}",
                        board.to_sfen()
                    );
                }
            }
        }
        assert!(mate_positions > 0, "前提: 詰み局面が標本に含まれる");
    }

    // why: Lv18候補はLv17との差分が詰み1手検出の緩和（V9）だけ
    // でなければならない。差分が増えると判定結果の帰属が曖昧になる。
    #[test]
    fn difficulty_lv18_candidate_differs_only_by_qsearch_mate1_v9() {
        let mut expected = difficulty_config(17);
        expected.qsearch_mate1_safe_limit = 3;
        expected.qsearch_mate1_drop_any_hand = true;
        expected.qsearch_mate1_board_safe_limit = 2;
        expected.qsearch_mate1_board_radius = 1;
        assert_eq!(difficulty_config(18), expected);
        assert_eq!(
            difficulty_level(18).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv18.json")
        );
        // 既存段階の入口条件は従来どおり（持ち駒条件あり・距離2）。
        for lv in 1..=17 {
            let c = difficulty_config(lv);
            assert!(!c.qsearch_mate1_drop_any_hand, "Lv{lv}");
            assert_eq!(c.qsearch_mate1_board_radius, 2, "Lv{lv}");
        }
    }

    // why: 置換表のスロットが別局面の深いエントリで埋まっていても、
    // 現在局面の結果で置き換えなければならない。置き換え条件の
    // ハッシュ比較が反転すると、別局面のエントリが残り続ける。
    #[test]
    fn tt_store_replaces_different_hash_entry() {
        let mut searcher = Searcher::default();
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let idx = (board.hash & TT_MASK) as usize;
        searcher.tt[idx] = TTEntry {
            hash: board.hash ^ 1,
            depth: 10,
            flag: 0,
            best_move: 0,
            value: 0,
        };
        searcher.negamax(&mut board, 2, -INF, INF, 1, true).unwrap();
        assert_eq!(searcher.tt[idx].hash, board.hash);
    }

    // why: V9の打ち手検出は持ち駒条件（金・銀・桂）を撤廃する。
    // 飛車だけの持ち駒で詰む局面を拾えなければ、診断で測った
    // 捕捉率87.5%の前提が崩れるため固定する。
    #[test]
    fn qsearch_mate1_v9_drop_without_gold_silver_knight_hand() {
        // 後手玉9a、金7bと銀8cで逃げ場なし。R*9bが詰み。
        let mut board = Board::from_sfen("k8/2G6/1S7/9/9/9/9/9/4K4 b R 1");
        assert_eq!(
            qsearch_mate1_drop(&mut board, 3, true).map(move_to_usi),
            Some("R*9b".to_string())
        );
        // 持ち駒条件あり（Lv17以前）では入口で外れる。
        assert_eq!(qsearch_mate1_drop(&mut board, 3, false), None);
    }

    // why: V9の打ち手検出は安全な逃げ場3以下まで広げる。逃げ場が
    // ちょうど3つの詰み局面を拾い、上限2では外れる境界を固定する。
    #[test]
    fn qsearch_mate1_v9_drop_safe_limit_three() {
        // 安全な逃げ場は4a・6a・4bの3つで、G*5bが詰み。
        let mut board = Board::from_sfen("4k4/9/3G5/9/9/9/9/9/4K4 b G 1");
        assert_eq!(
            qsearch_mate1_drop(&mut board, 3, true).map(move_to_usi),
            Some("G*5b".to_string())
        );
        assert_eq!(qsearch_mate1_drop(&mut board, 2, true), None);
    }

    // why: V9の盤上駒検出は安全な逃げ場2以下・移動先は相手玉から
    // 距離1以内に限る。逃げ場2つで距離1の成り詰みを拾い、距離1に
    // 詰みがなく距離2にだけ詰みがある局面では報告しない境界を固定
    // する（距離を広げると追加コストが診断見積もりを超えるため）。
    #[test]
    fn qsearch_mate1_v9_board_safe_limit_two_radius_one() {
        // 安全な逃げ場は4a・6aの2つ。5bへの移動（距離1）が詰み。
        let mut board = Board::from_sfen("4k4/9/4SG3/9/9/9/9/9/4K4 b - 1");
        let m = qsearch_mate1_board(&mut board, 2, 1).expect("詰み手が見つかる");
        board.make_move(m);
        assert!(board.in_check(board.turn) && board.legal_moves().is_empty());
        board.unmake_move();
        assert_eq!(qsearch_mate1_board(&mut board, 1, 1), None);
        // 距離2の桂7e→8cだけが詰みの局面では、距離1では報告せず
        // 距離2では見つける。
        let mut board = Board::from_sfen("k8/1N7/S8/4B4/2N6/9/9/9/4K4 b - 1");
        assert_eq!(qsearch_mate1_board(&mut board, 2, 1), None);
        let m = qsearch_mate1_board(&mut board, 2, 2).expect("詰み手が見つかる");
        assert_eq!(move_to_usi(m), "7e8c");
    }

    // why: V9の入口条件（打ち手は持ち駒条件なし・逃げ場3以下、
    // 盤上駒は逃げ場2以下・距離1以内）で、素朴判定の詰み手がある
    // 場合は必ず見つけ、報告は常に本物の詰みであることをランダム
    // 対局の局面で照合する。緩和で候補生成が増える分、誤報告と
    // 取りこぼしの両方を固定する必要があるため。
    #[test]
    fn qsearch_mate1_v9_matches_naive_on_random_playouts() {
        use crate::board::{move_drop_type, move_is_drop, move_to_sq, PAWN, SENTE};
        let mut drop_mate_positions = 0u64;
        let mut board_mate_positions = 0u64;
        for seed in 1..=10u64 {
            let moves = random_playout(seed, 200);
            for ply in 0..=moves.len() {
                let mut board = board_after(&moves[..ply]);
                if board.in_check(board.turn) {
                    continue;
                }
                let idx = if board.turn == SENTE { 0 } else { 1 };
                board.hands[idx] = [1, 1, 1, 1, 1, 1, 1];
                let color = board.turn;
                let king = board.king_square(-color);
                let mut naive_drops = Vec::new();
                let mut naive_board = Vec::new();
                for m in board.legal_moves() {
                    board.make_move(m);
                    let is_mate = board.in_check(board.turn) && board.legal_moves().is_empty();
                    board.unmake_move();
                    if !is_mate {
                        continue;
                    }
                    if move_is_drop(m)
                        && move_drop_type(m) != PAWN
                        && sq_cheb(move_to_sq(m), king) <= 2
                    {
                        naive_drops.push(m);
                    }
                    if !move_is_drop(m) && sq_cheb(move_to_sq(m), king) <= 1 {
                        naive_board.push(m);
                    }
                }
                let got_drop = qsearch_mate1_drop(&mut board, 3, true);
                if let Some(m) = got_drop {
                    assert!(
                        naive_drops.contains(&m),
                        "誤報告 seed={seed} ply={ply} move={} sfen={}",
                        move_to_usi(m),
                        board.to_sfen()
                    );
                }
                if king_safe_at_most(&board, color, king, 3) && !naive_drops.is_empty() {
                    drop_mate_positions += 1;
                    assert!(
                        got_drop.is_some(),
                        "打ち手の取りこぼし seed={seed} ply={ply} sfen={}",
                        board.to_sfen()
                    );
                }
                let got_board = qsearch_mate1_board(&mut board, 2, 1);
                if let Some(m) = got_board {
                    assert!(
                        naive_board.contains(&m),
                        "誤報告 seed={seed} ply={ply} move={} sfen={}",
                        move_to_usi(m),
                        board.to_sfen()
                    );
                }
                if king_safe_at_most(&board, color, king, 2) && !naive_board.is_empty() {
                    board_mate_positions += 1;
                    assert!(
                        got_board.is_some(),
                        "盤上駒の取りこぼし seed={seed} ply={ply} sfen={}",
                        board.to_sfen()
                    );
                }
            }
        }
        assert!(
            drop_mate_positions > 0,
            "前提: 打ち手詰み局面が標本に含まれる"
        );
        assert!(
            board_mate_positions > 0,
            "前提: 盤上駒詰み局面が標本に含まれる"
        );
    }

    // why: 静止探索入口でV9の緩和で初めて拾える詰み1手を見つけたら
    // 詰み値を返し、Lv17では詰み値にならないことを固定する。構成の
    // 配線（上限・持ち駒条件・距離）が崩れると判定対象が変わるため。
    #[test]
    fn qsearch_mate1_v9_returns_mate_score_at_lv18_only() {
        let mut s = Searcher::default();
        // 逃げ場3つの金打ち詰み（Lv17の上限2では外れる）。
        let mut board = Board::from_sfen("4k4/9/3G5/9/9/9/9/9/4K4 b G 1");
        s.apply_difficulty(18);
        assert_eq!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap(),
            MATE_SCORE - 1
        );
        s.apply_difficulty(17);
        assert!(
            s.quiescence(&mut board, -10_000_000, 10_000_000, 0)
                .unwrap()
                < MATE_SCORE - 1000
        );
    }

    // why: 王手にならない駒打ちへのLMRは、持ち駒の多い局面で同一深さの
    // ノード数を大きく減らすはずである。削減条件の論理演算が崩れると
    // ノード数が変わるため、無効時・有効時の両方を正確に固定する
    // （ラウンド42ミューテーションで残った削減条件の変異への対応）。
    #[test]
    fn drop_lmr_reduces_nodes_at_same_depth() {
        let sfen = "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28";
        let nodes_for = |use_drop_lmr: bool| {
            let mut s = Searcher::default();
            s.apply_difficulty(14);
            s.config.use_drop_lmr = use_drop_lmr;
            let mut board = Board::from_sfen(sfen);
            let _ = s.search_bestmove(&mut board, 5, None, None);
            s.nodes
        };
        assert_eq!(nodes_for(false), 278_322);
        assert_eq!(nodes_for(true), 114_445);
    }

    // why: 歩で歩を取り成って歩で取り返される交換の損得は0である。
    // 成り増分（100→520の+420）を利得側に入れない現行SEEは-420と
    // 過小評価し、負SEE降格でこの手を後ろに回してしまう。成り増分を
    // 反映する構成では0になることを固定する。
    #[test]
    fn see_promotion_gain_recaptured_pawn_is_even() {
        let board = Board::from_sfen("k3p4/4p4/4P4/9/9/9/9/9/4K4 b - 1");
        let m = board.parse_usi_move("5c5b+");
        assert_eq!(see(&board, m), -420);
        assert_eq!(see_with_promotion_gain(&board, m), 0);
    }

    // why: 守られていない歩を歩で取り成る手は、歩の価値100に加えて
    // 成り増分+420の得になる。取り返しがない場合も増分が利得側に
    // 入ることを固定する。
    #[test]
    fn see_promotion_gain_undefended() {
        let board = Board::from_sfen("k8/4p4/4P4/9/9/9/9/9/4K4 b - 1");
        let m = board.parse_usi_move("5c5b+");
        assert_eq!(see(&board, m), 100);
        assert_eq!(see_with_promotion_gain(&board, m), 520);
    }

    // why: SEE持ち駒価値は、盤上基本価値へ降格後の持ち駒価値を
    // 加える凍結定義である。成駒と大駒で降格先を取り違えると、
    // 交換の符号と攻撃駒の選択が変わるため全駒種を固定する。
    #[test]
    fn see_hand_value_uses_demoted_hand_piece() {
        assert_eq!(see_hand_value(PAWN), 210);
        assert_eq!(see_hand_value(LANCE), 630);
        assert_eq!(see_hand_value(KNIGHT), 670);
        assert_eq!(see_hand_value(SILVER), 910);
        assert_eq!(see_hand_value(GOLD), 1010);
        assert_eq!(see_hand_value(BISHOP), 1700);
        assert_eq!(see_hand_value(ROOK), 1830);
        assert_eq!(see_hand_value(crate::board::PPAWN), 630);
        assert_eq!(see_hand_value(crate::board::HORSE), 1930);
        assert_eq!(see_hand_value(crate::board::DRAGON), 2100);
        assert_eq!(see_hand_value(KING), 100_000);
    }

    // why: と金で金を取る交換は、盤上価値だけでは歩の取り返しで
    // わずかに損に見えるが、取った金が持ち駒になる分まで数えると
    // 得になる。符号反転が候補の狙いそのものであるため固定する。
    #[test]
    fn see_hand_value_flips_promoted_pawn_takes_gold() {
        let board = Board::from_sfen("4k4/9/4p4/4g4/4+P4/9/9/9/4K4 b - 1");
        let m = board.parse_usi_move("5e5d");
        assert_eq!(see_with_promotion_gain(&board, m), -30);
        assert_eq!(see_with_hand_value(&board, m), 380);
    }

    // why: 守られていない歩を歩で取り成る手では、取る歩の
    // SEE専用価値210に成り増分420が加わり630になる。初手の
    // 利得と成り増分を同じ尺度で数えることを固定する。
    #[test]
    fn see_hand_value_promotion_gain_uses_same_scale() {
        let board = Board::from_sfen("k8/4p4/4P4/9/9/9/9/9/4K4 b - 1");
        let m = board.parse_usi_move("5c5b+");
        assert_eq!(see_with_hand_value(&board, m), 630);
    }

    // why: 段階的順序付けの上限は正確なSEE以上の値でなければ
    // ならず、持ち駒価値だけ有効（成り増分フラグ無効）の構成でも
    // 成り増分を同じ尺度で加える。上限が小さいと正確なスコアを
    // 計算する前に候補を落とし、従来順序と食い違う。
    #[test]
    fn move_picker_bound_includes_hand_value_promotion_gain() {
        let mut board = Board::from_sfen("k8/4p4/4P4/9/9/9/9/9/4K4 b - 1");
        let config = SearchConfig {
            use_see_ordering: true,
            use_see_hand_value: true,
            ..SearchConfig::BASE
        };
        let searcher = Searcher {
            config,
            ..Searcher::default()
        };
        let legal = board.legal_moves();
        let picker = searcher.move_picker(&board, legal, None, 0);
        let bound_of = |usi: &str| {
            let m = board.parse_usi_move(usi);
            let item = picker.items.iter().find(|item| item.m == m).unwrap();
            item.bound - item.extra
        };
        // 成る捕獲: 歩210＋成り増分（と金630−歩210）= 630。
        assert_eq!(bound_of("5c5b+"), 10_000_000 + 630 * 16);
        // 成らない捕獲: 歩210のみ。成り増分を加えてはならない。
        assert_eq!(bound_of("5c5b"), 10_000_000 + 210 * 16);
    }

    // why: Lv19はLv18との差分が候補Bの両フラグとSEE持ち駒
    // 価値だけなければならない。差分が増えると束ね判定の帰属が
    // さらに曖昧になり、既存段階の挙動も変わってしまう。
    #[test]
    fn difficulty_lv19_differs_only_by_bundle() {
        let mut expected = difficulty_config(18);
        expected.use_partial_root = true;
        expected.use_partial_root_lower_bound = true;
        expected.use_see_hand_value = true;
        assert_eq!(difficulty_config(19), expected);
        assert_eq!(
            difficulty_level(19).evaluator,
            LevelEvaluator::QuantizedNnue("nnue_weights_lv19.json")
        );
        for lv in 1..=18 {
            assert!(!difficulty_config(lv).use_see_hand_value, "Lv{lv}");
        }
    }

    // why: 背後の飛車が取り返しに参加するX線の交換では、損に
    // 見える取りが最終的に歩1枚の得になることを固定する。
    #[test]
    fn see_xray_recapture() {
        let board = Board::from_sfen("k3r4/9/9/4p4/9/9/4R4/4R4/8K b - 1");
        assert_eq!(see(&board, board.parse_usi_move("5g5d")), 100);
    }

    // why: 取る手の判定は並び替えと剪定の前提であり、打ち手は
    // 取る手ではなく、空きマスへの移動も取らないことを確認する。
    // （このテストは #[test] の付け忘れで長期間実行されておらず、
    // is_capture の変異が検出漏れになっていた。）
    #[test]
    fn is_capture_classification() {
        let board = Board::from_sfen("4k4/9/9/4p4/4G4/9/9/9/4K4 b - 1");
        assert!(is_capture(&board, board.parse_usi_move("5e5d")));
        assert!(!is_capture(&board, board.parse_usi_move("5e5f")));
        let board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1");
        assert!(!is_capture(&board, board.parse_usi_move("G*5d")));
    }

    // why: 相手の大駒が無防備に取れる局面では、その手を選ぶ。
    // 静止探索と本探索が取る手を正しく評価できることの確認。
    #[test]
    fn search_captures_hanging_rook() {
        let mut board = Board::from_sfen("k8/9/9/9/4R4/9/4r4/9/4K4 b - 1");
        let mut searcher = Searcher::default();
        let (m, _score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "5e5g");
    }

    // why: 初期局面の浅い探索は定跡手 7g7f を返し、評価が大きく
    // 偏らないことを確認する（Python版のベンチマークと一致）。
    #[test]
    fn startpos_depth4() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 4, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "7g7f");
        // Lv14のルート手順序付けで探索順が変わり、LMR等の近似により
        // 浅い探索の評価値は22になる（最善手は不変）。
        assert_eq!(score, 22);
    }

    // why: acc_push_copy が無言で何もしなくなると、ルートの
    // アキュムレータが積まれず、評価は毎回全計算のフォール
    // バックで正しく見えてしまう（値が同じで遅いだけになる）。
    // ミューテーション監査（EXP-0027）で検出漏れになったため、
    // 「複製が積まれ、元の変更に影響されない」ことを直接固定する。
    #[test]
    fn acc_push_copy_pushes_an_independent_copy() {
        let mut searcher = Searcher::default();
        let acc = vec![10, -20, 30];
        searcher.acc_push_copy(&acc);
        assert_eq!(searcher.acc_stack.len(), 1);
        assert_eq!(searcher.acc_stack.last().unwrap(), &acc);
        searcher.acc_pop();
        assert!(searcher.acc_stack.is_empty());
    }

    // why: 置換表エントリは16バイトに収める（ラウンド45段階0）。
    // 表は2^21エントリあり、24バイトだと48MiB・16バイトだと32MiBで、
    // キャッシュへの収まりが探索速度に効くため、フィールド追加で
    // 膨らんだらこのテストで検出する。空エントリの深さは実エントリ
    // （深さ1以上）より浅くなければならない（深さ比較で空が勝つと
    // 未保存の手を読んでしまう。EXP-0027の検出漏れ対策を継承）。
    #[test]
    fn tt_entry_is_16_bytes_and_empty_is_shallowest() {
        assert_eq!(std::mem::size_of::<TTEntry>(), 16);
        assert_eq!(TTEntry::EMPTY.depth, 0);
        assert_eq!(TTEntry::EMPTY.hash, 0);
    }

    // why: NNUEの差分アキュムレータが、全計算したアキュムレータと
    // 常に一致しなければ、探索中の評価が静かに壊れる。玉の移動・
    // 駒を取る手・打つ手が頻出する疎な局面でランダムに指し進め、
    // 着手と取り消しのたびに全計算と比較する。
    #[test]
    fn accumulator_matches_full_recompute() {
        use crate::nnue::{Network, Rng};
        let net = InferenceNet::from_network(&Network::new(1));
        let mut searcher = Searcher::default();
        searcher.set_evaluator(Evaluator::Nnue(Box::new(InferenceNet::from_network(
            &Network::new(1),
        ))));
        let mut board = Board::from_sfen("8k/9/9/3K5/9/9/9/9/9 b G2S2LP2p 1");
        let check = |searcher: &Searcher, board: &Board| {
            let full = net.accumulate_q(board);
            let top = searcher.acc_stack.last().unwrap();
            for j in 0..full.len() {
                assert_eq!(
                    full[j], top[j],
                    "acc mismatch at {j}: full={} incremental={}",
                    full[j], top[j]
                );
            }
        };
        searcher.acc_stack.push(net.accumulate_q(&board));
        check(&searcher, &board);
        let mut rng = Rng::new(42);
        let mut played = Vec::new();
        for _ in 0..120 {
            let legal = board.legal_moves();
            if legal.is_empty() {
                break;
            }
            let m = legal[rng.below(legal.len())];
            searcher.do_move(&mut board, m);
            played.push(m);
            check(&searcher, &board);
        }
        while played.pop().is_some() {
            searcher.undo_move(&mut board);
            check(&searcher, &board);
        }
        assert_eq!(searcher.acc_stack.len(), 1);
    }

    // why: 同種の駒を持ち駒に既に持っている状態でその駒を取る手は、
    // 「古い枚数の持ち駒特徴を取り除いてから新しい枚数を足す」
    // 分岐を通る。ランダム対局のテストではこの分岐が踏まれず、
    // ミューテーション監査（EXP-0027）で持ち駒の参照先と除去の
    // 符号の変異が検出漏れになったため、歩を持ったまま歩を取る
    // 局面で差分更新と全計算の一致を固定する。
    #[test]
    fn accumulator_capture_with_same_piece_in_hand() {
        use crate::nnue::Network;
        let net = InferenceNet::from_network(&Network::new(1));
        let mut searcher = Searcher::default();
        searcher.set_evaluator(Evaluator::Nnue(Box::new(InferenceNet::from_network(
            &Network::new(1),
        ))));
        // 先手: 玉5九、歩5四、持ち駒に歩1枚。後手: 玉5一、歩5三。
        let mut board = Board::from_sfen("4k4/9/4p4/4P4/9/9/9/9/4K4 b P 1");
        searcher.acc_stack.push(net.accumulate_q(&board));
        let m = board
            .legal_moves()
            .into_iter()
            .find(|&m| move_to_usi(m) == "5d5c")
            .expect("歩を取る手がある");
        searcher.do_move(&mut board, m);
        let full = net.accumulate_q(&board);
        let top = searcher.acc_stack.last().unwrap();
        assert_eq!(&full, top);
    }

    // why: 並び替えは手の「順序」だけを変えるもので、手の集合を
    // 変えてはならない（手を落としたり重複させたりすると探索が
    // 静かに壊れる）。SEE順序付けと負SEE降格の有無で、並び替え
    // 結果が合法手の順列になっていることをランダム局面で保証
    // する。固定深さスコアの一致は性質にできない: 静止探索の
    // デルタ剪定が現在のαに依存するため、スコアは並び替えで
    // 小さく変わりうる（EXP-0014・LES-0006）。
    #[test]
    fn prop_ordering_preserves_move_set() {
        let configs = [
            SearchConfig::BASE,
            SearchConfig {
                use_see_ordering: true,
                ..SearchConfig::BASE
            },
            SearchConfig {
                use_see_ordering: true,
                demote_losing_captures: true,
                ..SearchConfig::BASE
            },
        ];
        let searchers: Vec<Searcher> = configs
            .iter()
            .map(|&config| Searcher {
                config,
                ..Searcher::default()
            })
            .collect();
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let legal = board.legal_moves();
                let mut expected = legal.clone();
                expected.sort_unstable();
                for (config, searcher) in configs.iter().zip(&searchers) {
                    let mut ordered = searcher.ordered_moves(board, legal.clone(), None, 0);
                    ordered.sort_unstable();
                    if ordered != expected {
                        return Err(format!("並び替えで手の集合が変わる: config={config:?}"));
                    }
                }
                Ok(())
            });
        }
    }

    /// MovePickerの独立参照実装（テスト専用）。
    ///
    /// 全手の正確なスコアを先に計算し、安定ソートで並べる素朴な
    /// 実装。MovePicker（SEE上限による遅延評価＋最大値選択）とは
    /// 経路を共有しないため、上限の過小評価や遅延評価の取り違えを
    /// 検出できる。ordered_moves は MovePicker 経由のため参照に
    /// 使えない（自己参照になる。構造相談2026-12-24で指摘）。
    /// スコア定義そのもの（加点の値）は仕様としてここに書き写す。
    fn reference_ordered_moves(
        searcher: &Searcher,
        board: &Board,
        moves: &[u16],
        tt_move: Option<u16>,
        ply: i32,
    ) -> Vec<u16> {
        let config = searcher.config;
        let killers: [u16; 2] = if ply >= 0 && (ply as usize) < searcher.killers.len() {
            searcher.killers[ply as usize]
        } else {
            [u16::MAX, u16::MAX]
        };
        let mut scored: Vec<(i64, usize, u16)> = moves
            .iter()
            .enumerate()
            .map(|(idx, &m)| {
                let mut extra: i64 = 0;
                if tt_move == Some(m) {
                    extra += 100_000_000;
                }
                if m == killers[0] {
                    extra += 1_000_000;
                } else if m == killers[1] {
                    extra += 1_000_000 - 1000;
                }
                if move_is_promotion(m) {
                    extra += 100_000;
                }
                extra += if config.use_history_key_split {
                    // 参照側でも添字式を書き写し、製品側の
                    // history_split_index とは経路を共有しない。
                    let turn_idx = if board.turn == SENTE { 0 } else { 1 };
                    let piece = if move_is_drop(m) {
                        move_drop_type(m)
                    } else {
                        board.squares[move_from_sq(m) as usize].abs()
                    };
                    let piece_idx = (piece.abs() - 1).clamp(0, 13) as usize;
                    searcher.history_split[(turn_idx * 14 + piece_idx) * 81 + move_to_sq(m)] as i64
                } else {
                    searcher.history[m as usize] as i64
                };
                let capture = !move_is_drop(m) && board.squares[move_to_sq(m)] != 0;
                let score = if capture && config.use_see_ordering {
                    let s = config_see(board, m, &config) as i64;
                    if s >= 0 || !config.demote_losing_captures {
                        extra + 10_000_000 + s * 16
                    } else {
                        extra + s * 16
                    }
                } else if capture {
                    let victim = board.squares[move_to_sq(m)];
                    let attacker = board.squares[move_from_sq(m) as usize];
                    extra + 10_000_000 + piece_value(victim.abs()) as i64 * 16
                        - piece_value(attacker.abs()) as i64
                } else {
                    extra
                };
                (score, idx, m)
            })
            .collect();
        // スコア降順、同点は元の列で先のものを優先（安定ソートと
        // 同じ同点順序を明示する）。
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, m)| m).collect()
    }

    // why: 段階的順序付け（SEE遅延評価の最大値選択）は、全手
    // スコア計算＋安定ソートの独立参照と同点手の順序まで完全
    // 一致しなければビット完全にならない。ordered_moves 自体が
    // MovePicker 経由のため、参照はテスト専用の独立実装を使う。
    // ランダム局面で、設定・TT手・キラー手・履歴を変えて列全体の
    // 一致を保証する。
    #[test]
    fn prop_move_picker_matches_independent_reference() {
        let configs = [
            SearchConfig::BASE,
            SearchConfig {
                use_see_ordering: true,
                demote_losing_captures: true,
                use_see_promotion_gain: true,
                ..SearchConfig::BASE
            },
            SearchConfig {
                use_see_ordering: true,
                ..SearchConfig::BASE
            },
            SearchConfig {
                use_see_ordering: true,
                demote_losing_captures: true,
                use_see_promotion_gain: true,
                use_see_hand_value: true,
                ..SearchConfig::BASE
            },
            SearchConfig {
                use_see_ordering: true,
                demote_losing_captures: true,
                use_history_key_split: true,
                ..SearchConfig::BASE
            },
        ];
        // 置換表の確保が重いため、探索器は局面ごとに作らない。
        let mut searchers: Vec<Searcher> = configs
            .iter()
            .map(|&config| Searcher {
                config,
                ..Searcher::default()
            })
            .collect();
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let legal = board.legal_moves();
                if legal.is_empty() {
                    return Ok(());
                }
                for (&config, searcher) in configs.iter().zip(searchers.iter_mut()) {
                    searcher.record_killer(0, legal[legal.len() / 2]);
                    searcher.history[legal[legal.len() / 3] as usize] = 12345;
                    let hm = legal[legal.len() / 3];
                    searcher.history_split[history_split_index(
                        board.turn,
                        history_piece_type(board, hm),
                        move_to_sq(hm),
                    )] = 12345;
                    let tt = Some(legal[legal.len() / 4]);
                    let expected = reference_ordered_moves(searcher, board, &legal, tt, 0);
                    let mut picker = searcher.move_picker(board, legal.clone(), tt, 0);
                    let mut got = Vec::new();
                    while let Some(m) = picker.next(board, config) {
                        got.push(m);
                    }
                    if got != expected {
                        return Err(format!(
                            "段階的順序付けが従来順序と一致しない: config={config:?}"
                        ));
                    }
                }
                Ok(())
            });
        }
    }

    // why: 探索は合法手のある局面では必ず合法手を返さなければ
    // ならない（非法手の bestmove は対局を破綻させる）。
    // ランダム対局から標本した局面で、最強構成（既定）の
    // 深さ2探索について保証する。全局面での探索はテスト時間の
    // 都合で標本に限る。
    #[test]
    fn prop_search_returns_legal_move() {
        for seed in 1..=6 {
            let moves = random_playout(seed, 200);
            for ply in (16..=192).step_by(16) {
                if ply > moves.len() {
                    break;
                }
                let position = &moves[..ply];
                let mut board = board_after(position);
                let legal = board.legal_moves();
                if legal.is_empty() {
                    continue;
                }
                let mut searcher = Searcher::default();
                let (m, _score) = searcher.search_bestmove(&mut board, 2, None, None);
                // 入玉宣言可能な局面では指し手なし（None）が正しい。
                assert!(
                    matches!(m, Some(mv) if legal.contains(&mv))
                        || (m.is_none() && board.can_declare_nyugyoku()),
                    "探索が合法手を返さない: seed={seed} ply={ply} move={m:?} moves={}",
                    usi_history(position)
                );
            }
        }
    }

    /// SFEN局面からUSI手順を再生した局面を返す（ルール判定テスト用）。
    fn board_after_usi(sfen: &str, moves: &[&str]) -> Board {
        let mut board = Board::from_sfen(sfen);
        for usi in moves {
            let m = board.parse_usi_move(usi);
            board.make_move(m);
            board.resolve_check_history();
        }
        board
    }

    // why: 連続王手の千日手は王手をかけ続けた側の反則負けであり、
    // 引き分け0点として扱うと、負けている側が王手を繰り返して
    // 引き分けに逃げる読みを正当化してしまうため。循環区間で
    // 片方の手がすべて王手なら、その側の負け（詰み値）にする。
    #[test]
    fn repetition_perpetual_check_loses() {
        // 後手玉2b・先手飛車2eで後手が王手されている局面。
        // △1b玉 ▲1e飛（王手）△2b玉 ▲2e飛（王手）で元の局面に戻る。
        // 先手の手はすべて王手なので先手の負け。手番は後手のため
        // 手番視点では詰み値の勝ちになる。
        let mut board = board_after_usi(
            "9/7k1/9/9/7R1/9/9/9/4K4 w - 1",
            &["2b1b", "2e1e", "1b2b", "1e2e"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(MATE_SCORE - 4));
        // 同じ循環を先手番の局面（△1b玉の直後）から始めた場合も、
        // 王手側は先手であり、手番視点では詰み値の負けになる。
        // 連続王手の成立は千日手が成立した手番によらない。
        let mut board = board_after_usi(
            "9/8k/9/9/7R1/9/9/9/4K4 b - 1",
            &["2e1e", "1b2b", "1e2e", "2b1b"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(-MATE_SCORE + 4));
    }

    // why: 連続王手の帰属は王手側が後手の場合も、循環区間の開始
    // 位置（履歴の添字）が奇数の場合も正しくなければならない。
    // 帰属を取り違えると反則負けと引き分け・勝敗が入れ替わるため
    // （ラウンド46ミューテーションで検出漏れだった範囲）。
    #[test]
    fn repetition_perpetual_check_gote_and_odd_offset() {
        // 後手飛車2eが先手玉2hに王手。▲1h玉 △1e飛（王手）
        // ▲2h玉 △2e飛（王手）で戻る。後手の手はすべて王手なので
        // 後手の反則負け、手番の先手視点では詰み値の勝ち。
        let mut board = board_after_usi(
            "4k4/9/9/9/7r1/9/9/7K1/9 b - 1",
            &["2h1h", "2e1e", "1h2h", "1e2e"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(MATE_SCORE - 4));
        // 同じ後手連続王手を先手番の局面から始めた場合は、手番視点
        // では詰み値の負けになる。
        let mut board = board_after_usi(
            "4k4/9/9/9/7r1/9/9/8K/9 w - 1",
            &["2e1e", "1h2h", "1e2e", "2h1h"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(-MATE_SCORE + 4));
        // 循環区間の開始が履歴の奇数添字の場合: 先に無関係な1手を
        // 指してから先手連続王手の循環に入る。
        let mut board = board_after_usi(
            "9/7k1/9/9/7R1/9/9/9/4K4 b - 1",
            &["5i5h", "2b1b", "2e1e", "1b2b", "1e2e"],
        );
        assert_eq!(repetition_score(&mut board, 5), Some(MATE_SCORE - 5));
    }

    // why: 王手を含む循環でも、王手側の手に王手でない手が混ざれば
    // 連続王手には当たらず通常の千日手（引き分け）であるため、
    // 「すべて王手」の条件を取り違えないことを固定する。
    #[test]
    fn repetition_with_non_check_move_is_draw() {
        // ▲3e飛（王手でない）△1b玉 ▲2e飛（王手）△2b玉で戻る循環。
        let mut board = board_after_usi(
            "9/7k1/9/9/7R1/9/9/9/4K4 b - 1",
            &["2e3e", "2b1b", "3e2e", "1b2b"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(0));
        // 王手を全く含まない循環も引き分け。
        let mut board = board_after_usi(
            "4k4/9/9/9/9/9/9/9/R3K4 b - 1",
            &["9i9h", "5a5b", "9h9i", "5b5a"],
        );
        assert_eq!(repetition_score(&mut board, 4), Some(0));
    }

    // why: 判定関数の正しさだけでなく、探索が連続王手の循環を
    // 引き分けとして選ばないことを固定する。駒損で負けている
    // 先手が飛車で王手を繰り返せる局面では、従来は循環が0点に
    // なり引き分けと評価されていたが、反則負けである以上は
    // 駒損の負け評価にならなければならない。
    #[test]
    fn search_does_not_escape_by_perpetual_check() {
        // 先手飛車2e、後手玉1b・飛車9a・角8b。先手は角1枚損。
        let mut board = Board::from_sfen("r8/1b6k/9/9/7R1/9/9/9/4K4 b - 1");
        let mut searcher = Searcher::default();
        let (_m, score) = searcher.search_bestmove(&mut board, 4, None, None);
        assert!(
            score < -300 && score > -MATE_SCORE + 1000,
            "連続王手で引き分けに逃げる評価になっている: score={score}"
        );
    }

    // why: 入玉宣言可能な局面はその時点で勝ちであり、指し手を
    // 探す対象ではない。ルートでは手なし（None）と詰み値を返し、
    // USI側が bestmove win に変換できる形を固定する。
    #[test]
    fn search_root_declares_nyugyoku() {
        // 先手: 敵陣内13枚・29点で宣言可能（board.rsのテスト局面）。
        let mut board = Board::from_sfen("1R2K2R1/1B5B1/GGGGGGGGG/9/9/9/9/9/4k4 b - 1");
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(m, None);
        assert_eq!(score, MATE_SCORE);
    }

    // why: 宣言は相手の手番でも成立するため、探索途中の局面
    // （通常探索・静止探索のどちらでも）で手番側が宣言可能なら
    // 詰み値の勝ちとして打ち切らなければならない。これがないと
    // 相手の宣言勝ちを許す手を選んでしまう。
    #[test]
    fn search_nodes_declare_nyugyoku() {
        // 後手: 敵陣内13枚・27点で宣言可能（board.rsのテスト局面）。
        let mut board = Board::from_sfen("4K4/9/9/9/9/9/ggggggg2/1b5b1/1r2k2r1 w - 1");
        let mut searcher = Searcher::default();
        let score = searcher.negamax(&mut board, 3, -INF, INF, 1, true).unwrap();
        assert_eq!(score, MATE_SCORE - 1);
        let score = searcher.quiescence(&mut board, -INF, INF, 2).unwrap();
        assert_eq!(score, MATE_SCORE - 2);
    }

    // why: 相手が次の手番で宣言できる局面では、宣言を阻止する手
    // （点数を下げる駒取り・王手等）を選ばなければならず、阻止
    // できない場合は詰み値の負けとして評価されることを固定する。
    #[test]
    fn search_avoids_opponent_nyugyoku() {
        // 後手は27点で宣言可能だが手番は先手。先手飛車5eが5gの金を
        // 取れば後手は26点に落ちて宣言できなくなる。
        let mut board = Board::from_sfen("4K4/9/9/9/4R4/9/ggggggg2/1b5b1/1r2k2r1 b - 1");
        // Lv22構成に固定する。Lv23候補（TT名目深さ）では割引
        // ヒットが消えて宣言筋を深く読み、同じ手でも評価が
        // 詰み水準になる（EXP-0068実装時の確認。ノード205→583）。
        let mut searcher = Searcher {
            config: difficulty_config(22),
            ..Searcher::default()
        };
        let (m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(m, Some(board.parse_usi_move("5e5g")));
        assert!(score > -MATE_SCORE + 1000, "score={score}");
        // 阻止手段がない（先手は玉のみ）場合は宣言を許す負けになる。
        let mut board = Board::from_sfen("4K4/9/9/9/9/9/ggggggg2/1b5b1/1r2k2r1 b - 1");
        let mut searcher = Searcher {
            config: difficulty_config(22),
            ..Searcher::default()
        };
        let (_m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert!(score < -MATE_SCORE + 1000, "score={score}");
    }

    // why: 同一局面が履歴にない通常局面では千日手判定が発火しては
    // ならず、探索結果が変わらないことの前提になるため。
    #[test]
    fn repetition_none_without_repeat() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        assert_eq!(repetition_score(&mut board, 0), None);
        let mut board = board_after_usi(STARTPOS_SFEN, &["7g7f", "3c3d"]);
        assert_eq!(repetition_score(&mut board, 2), None);
    }
}
