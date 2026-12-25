//! CFP for Android, first stage: board, legal moves and a simple built-in opponent.

use std::{cell::RefCell, rc::Rc};

use shakmaty::{Chess, Color, Move, Position, Role, Square};
use slint::{ComponentHandle, ModelRc, VecModel};

slint::include_modules!();

fn value(r: Role) -> i32 {
    match r {
        Role::Pawn => 100,
        Role::Knight => 300,
        Role::Bishop => 320,
        Role::Rook => 500,
        Role::Queen => 900,
        Role::King => 0,
    }
}

/// Material and centre control from the side to move's view; mate is decisive.
fn score(p: &Chess) -> i32 {
    if p.is_checkmate() {
        return -100_000;
    }
    if p.is_stalemate() || p.is_insufficient_material() {
        return 0;
    }
    let b = p.board();
    b.occupied()
        .into_iter()
        .filter_map(|s| b.piece_at(s).map(|x| (s, x)))
        .map(|(s, x)| {
            let (f, r) = (u32::from(s) % 8, u32::from(s) / 8);
            let centre = if (2..6).contains(&f) && (2..6).contains(&r) && x.role != Role::King { 12 } else { 0 };
            let v = value(x.role) + centre;
            if x.color == p.turn() { v } else { -v }
        })
        .sum()
}

fn search(p: &Chess, depth: u8, mut alpha: i32, beta: i32) -> i32 {
    let moves = p.legal_moves();
    if depth == 0 || moves.is_empty() {
        return score(p);
    }
    for m in &moves {
        let mut next = p.clone();
        next.play_unchecked(m);
        alpha = alpha.max(-search(&next, depth - 1, -beta, -alpha));
        if alpha >= beta {
            break;
        }
    }
    alpha
}

fn best_move(p: &Chess) -> Option<Move> {
    p.legal_moves().into_iter().max_by_key(|m| {
        let mut next = p.clone();
        next.play_unchecked(m);
        -search(&next, 2, -200_000, 200_000)
    })
}

/// Where the user taps to make this move (castling: the king's destination).
fn target(m: &Move) -> Square {
    match m {
        Move::Castle { king, rook } => Square::from_coords(if rook > king { shakmaty::File::G } else { shakmaty::File::C }, king.rank()),
        _ => m.to(),
    }
}

#[derive(Default)]
struct Game {
    history: Vec<(Chess, Option<Move>)>,
    selected: Option<Square>,
    flipped: bool,
}

impl Game {
    fn position(&self) -> Chess {
        self.history.last().map(|h| h.0.clone()).unwrap_or_default()
    }

    fn square(&self, i: i32) -> Square {
        let (col, row) = ((i % 8) as u32, (i / 8) as u32);
        let (file, rank) = if self.flipped { (7 - col, row) } else { (col, 7 - row) };
        Square::new(rank * 8 + file)
    }

    fn play(&mut self, m: &Move) {
        let mut next = self.position();
        next.play_unchecked(m);
        self.history.push((next, Some(m.clone())));
        self.selected = None;
    }

    /// Returns true if the user's move was made. Promotion is always a queen.
    fn tap(&mut self, sq: Square) -> bool {
        let p = self.position();
        if p.turn() != Color::White || p.is_game_over() {
            return false;
        }
        if let Some(from) = self.selected {
            let m = p.legal_moves().into_iter().find(|m| {
                m.from() == Some(from) && target(m) == sq && matches!(m.promotion(), None | Some(Role::Queen))
            });
            if let Some(m) = m {
                self.play(&m);
                return true;
            }
        }
        self.selected = p.board().piece_at(sq).filter(|x| x.color == Color::White).map(|_| sq);
        false
    }

    fn show(&self, ui: &MainWindow) {
        let p = self.position();
        let last = self.history.last().and_then(|h| h.1.clone());
        let targets: Vec<Square> = p.legal_moves().iter().filter(|m| m.from().is_some() && m.from() == self.selected).map(target).collect();
        let cells: Vec<Cell> = (0..64)
            .map(|i| {
                let s = self.square(i);
                Cell {
                    piece: p.board().piece_at(s).map(|x| if x.color == Color::White { 0 } else { 6 } + x.role as i32 - 1).unwrap_or(-1),
                    selected: self.selected == Some(s),
                    target: targets.contains(&s),
                    last: last.as_ref().is_some_and(|m| m.from() == Some(s) || target(m) == s),
                }
            })
            .collect();
        ui.set_cells(ModelRc::new(VecModel::from(cells)));
        let status = if p.is_checkmate() {
            if p.turn() == Color::White { "كش مات، خسرت" } else { "كش مات، فزت!" }
        } else if p.is_game_over() {
            "تعادل"
        } else if p.turn() == Color::Black {
            "الخصم يفكر…"
        } else if p.is_check() {
            "كش! دورك"
        } else {
            "دورك (الأبيض)"
        };
        ui.set_status(status.into());
    }
}

pub fn run() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    let game = Rc::new(RefCell::new(Game::default()));
    game.borrow().show(&ui);
    // every new game or takeback invalidates a reply that is still pending
    let turn = Rc::new(std::cell::Cell::new(0u64));

    let (g, w, t) = (game.clone(), ui.as_weak(), turn.clone());
    ui.on_tap(move |i| {
        let Some(ui) = w.upgrade() else { return };
        let square = g.borrow().square(i);
        let moved = g.borrow_mut().tap(square);
        g.borrow().show(&ui);
        if moved {
            let (g, w, t) = (g.clone(), w.clone(), t.clone());
            let expected = t.get();
            slint::Timer::single_shot(std::time::Duration::from_millis(700), move || {
                let Some(ui) = w.upgrade() else { return };
                if t.get() != expected {
                    return;
                }
                let reply = best_move(&g.borrow().position());
                if let Some(m) = reply {
                    g.borrow_mut().play(&m);
                    g.borrow().show(&ui);
                }
            });
        }
    });
    let (g, w, t) = (game.clone(), ui.as_weak(), turn.clone());
    ui.on_new_game(move || {
        t.set(t.get() + 1);
        let flipped = g.borrow().flipped;
        *g.borrow_mut() = Game { flipped, ..Game::default() };
        if let Some(ui) = w.upgrade() {
            g.borrow().show(&ui);
        }
    });
    let (g, w, t) = (game.clone(), ui.as_weak(), turn.clone());
    ui.on_undo(move || {
        t.set(t.get() + 1);
        {
            let mut game = g.borrow_mut();
            // back to the user's previous turn
            game.history.pop();
            if game.position().turn() == Color::Black {
                game.history.pop();
            }
            game.selected = None;
        }
        if let Some(ui) = w.upgrade() {
            g.borrow().show(&ui);
        }
    });
    let (g, w) = (game.clone(), ui.as_weak());
    ui.on_flip(move || {
        let flipped = g.borrow().flipped;
        g.borrow_mut().flipped = !flipped;
        if let Some(ui) = w.upgrade() {
            g.borrow().show(&ui);
        }
    });
    ui.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    slint::android::init(app).expect("Android backend");
    run().expect("run");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_move_pieces_and_the_bot_answers() {
        let mut g = Game::default();
        assert!(!g.tap(Square::E2));
        assert!(g.tap(Square::E4));
        let m = best_move(&g.position()).unwrap();
        g.play(&m);
        assert_eq!(g.position().turn(), Color::White);
    }
}
