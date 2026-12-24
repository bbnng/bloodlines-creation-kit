//! A conversation as a picture: each line of the character is a card with the player's replies in it,
//! and lines lead from the replies to what comes next. It arranges itself.

use std::collections::HashMap;

use bck_formats::dlg::{DlgFile, DlgRow};
use bck_formats::script::{self, List};
use rune::{Color, Cursor, El, Live, LineCap, Phase, PointerButton, Shape, Tx, WheelEvent, canvas, col, el, row, text};
use rune_kit::{Kit, glyphs};

use crate::EditorState;
use crate::dialogue::{DialogueDoc, front};
use crate::steps;
use crate::theme::{self, muted};

const WIDTH: f32 = 300.0;
const ACROSS: f32 = 90.0;
const BETWEEN: f32 = 18.0;
const HEAD: f32 = 26.0;
const TEXT_LINE: f32 = 17.0;
const REPLY: f32 = 24.0;
const FOOT: f32 = 6.0;
/// Letters that surely fit beside each other.
const LETTERS: usize = 44;
const MOST_LINES: usize = 4;
const ZOOM: (f32, f32) = (0.02, 1.6);
/// Below this nobody can read it: cards are only shapes.
const READABLE: f32 = 0.33;

/// Where the view is, for one conversation. Points of the picture times the zoom, plus `pan`, are
/// points of the pane.
pub struct Camera {
    zoom: Live<f32>,
    pan: Live<[f32; 2]>,
    pane: [f32; 2],
    /// How far the current drag came.
    dragged: [f32; 2],
    /// A line that is being drawn from a reply, and where its end is in the picture.
    wire: Option<(usize, [f32; 2])>,
}

impl Default for Camera {
    fn default() -> Self {
        Self { zoom: Live::new(1.0), pan: Live::new([0.0; 2]), pane: [0.0; 2], dragged: [0.0; 2], wire: None }
    }
}

impl Camera {
    fn zoom_at(&self, at: [f32; 2], factor: f32) {
        let (old, pan) = (self.zoom.get(), self.pan.get());
        let new = (old * factor).clamp(ZOOM.0, ZOOM.1);
        self.zoom.set(new);
        self.pan.set([0, 1].map(|i| at[i] - (at[i] - pan[i]) * new / old));
    }

    /// The part of the picture that is in view, a little more on each side.
    fn in_view(&self) -> [f32; 4] {
        let (zoom, pan, more) = (self.zoom.get(), self.pan.get(), 60.0);
        [-pan[0] / zoom - more, -pan[1] / zoom - more, (self.pane[0] - pan[0]) / zoom + more, (self.pane[1] - pan[1]) / zoom + more]
    }
}

/// What a card is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Says {
    /// Where the conversation begins: a row for each rule, and one for the first line.
    Start,
    Line(usize),
}

#[derive(Debug)]
pub struct Card {
    says: Says,
    /// The replies, or the rules of the start.
    rows: Vec<usize>,
    at: [f32; 2],
    height: f32,
    /// Lines of text.
    lines: usize,
    /// The card it was reached from first, and by which of its rows.
    from: Option<(usize, usize)>,
}

impl Card {
    fn row_y(&self, row: usize) -> f32 {
        self.at[1] + self.height - FOOT - REPLY * (self.rows.len() - row) as f32 + REPLY / 2.0
    }

    /// Where lines to this card end.
    fn entry(&self) -> [f32; 2] {
        [self.at[0], self.at[1] + HEAD / 2.0]
    }

    fn holds(&self, p: [f32; 2]) -> bool {
        (self.at[0]..=self.at[0] + WIDTH).contains(&p[0]) && (self.at[1]..=self.at[1] + self.height).contains(&p[1])
    }
}

/// The whole picture.
pub struct Plan {
    cards: Vec<Card>,
    /// The card each line of the character has.
    of: HashMap<usize, usize>,
    size: [f32; 2],
    /// Where the cards begin that nothing leads to.
    loose: Option<f32>,
    /// The first of each group of those.
    pub loose_lines: Vec<usize>,
}

/// How many lines a text takes.
fn text_lines(said: &str) -> usize {
    let (mut lines, mut used) = (1, 0);
    for word in said.split_whitespace().map(|w| w.chars().count()) {
        if used > 0 && used + 1 + word > LETTERS {
            lines += 1;
            used = 0;
        }
        used += word + usize::from(used > 0);
    }
    lines.min(MOST_LINES)
}

impl Plan {
    pub fn new(file: &DlgFile) -> Self {
        let card = |says, rows: Vec<usize>, lines: usize| Card { says, rows, at: [0.0; 2], height: 0.0, lines, from: None };
        let mut cards = vec![card(Says::Start, Vec::new(), 0)];
        let mut of = HashMap::new();
        let mut speaking = None;
        for (i, r) in file.rows.iter().enumerate().filter(|(_, r)| r.is_there()) {
            if r.is_npc() {
                speaking = Some(cards.len());
                of.insert(i, cards.len());
                cards.push(card(Says::Line(i), Vec::new(), text_lines(r.male_text())));
            } else if r.is_start() {
                speaking = None;
                cards[0].rows.push(i);
            } else if let Some(at) = speaking {
                cards[at].rows.push(i);
            }
        }
        // without a rule that fits the conversation begins with its first line
        cards[0].rows.extend(file.rows.iter().position(DlgRow::is_there).filter(|i| file.rows[*i].is_npc()));
        for c in &mut cards {
            let said = if c.says == Says::Start { 0.0 } else { c.lines as f32 * TEXT_LINE + 6.0 };
            c.height = HEAD + said + c.rows.len() as f32 * REPLY + FOOT;
        }
        let mut plan = Self { cards, of, size: [0.0; 2], loose: None, loose_lines: Vec::new() };

        // the shortest way to each card decides its column
        let mut column = vec![None; plan.cards.len()];
        let mut kids = vec![Vec::new(); plan.cards.len()];
        let mut free: Vec<f32> = Vec::new();
        let mut roots = vec![0];
        // then those that nothing leads to, then what only goes around in circles
        let mut led_to = vec![false; plan.cards.len()];
        (0..plan.cards.len()).flat_map(|c| plan.leads(file, c)).for_each(|(_, to)| led_to[to] = true);
        roots.extend((1..plan.cards.len()).filter(|c| !led_to[*c]));
        roots.extend((1..plan.cards.len()).filter(|c| led_to[*c]));
        for root in roots {
            if column[root].is_some() {
                continue;
            }
            column[root] = Some(0);
            if let Says::Line(i) = plan.cards[root].says {
                plan.loose_lines.push(i);
            }
            let mut way = std::collections::VecDeque::from([root]);
            while let Some(c) = way.pop_front() {
                for (row, to) in plan.leads(file, c) {
                    if column[to].is_none() {
                        column[to] = column[c].map(|n: usize| n + 1);
                        plan.cards[to].from = Some((c, row));
                        kids[c].push(to);
                        way.push_back(to);
                    }
                }
            }
            if root != 0 && plan.loose.is_none() {
                let below = free.iter().copied().fold(0.0, f32::max) + 60.0;
                plan.loose = Some(below);
                free.iter_mut().for_each(|f| *f = below + 30.0);
                free.resize(free.len().max(1), below + 30.0);
            }
            let floor = plan.loose.map_or(0.0, |l| l + 30.0);
            plan.place(root, 0, floor, floor, &kids, &mut free);
        }
        for c in &plan.cards {
            plan.size = [plan.size[0].max(c.at[0] + WIDTH), plan.size[1].max(c.at[1] + c.height)];
        }
        plan
    }

    /// Puts a card level with the first that follows it, below all others in its column.
    fn place(&mut self, c: usize, column: usize, from: f32, floor: f32, kids: &[Vec<usize>], free: &mut Vec<f32>) -> f32 {
        if free.len() <= column {
            free.resize(column + 1, floor);
        }
        let mut y = from.max(free[column]);
        for (n, kid) in kids[c].iter().enumerate() {
            let there = self.place(*kid, column + 1, y, floor, kids, free);
            if n == 0 {
                y = there;
            }
        }
        self.cards[c].at = [column as f32 * (WIDTH + ACROSS), y];
        free[column] = y + self.cards[c].height + BETWEEN;
        y
    }

    /// The rows of a card that lead somewhere: which, and to which card.
    fn leads(&self, file: &DlgFile, c: usize) -> Vec<(usize, usize)> {
        let to = |i: usize| if file.rows[i].is_npc() { Some(i) } else { file.next(i) };
        self.cards[c].rows.iter().enumerate().filter_map(|(n, i)| Some((n, *self.of.get(&to(*i)?)?))).collect()
    }

    /// The card a line is in.
    fn card_of(&self, line: usize) -> Option<usize> {
        self.of.get(&line).copied().or_else(|| self.cards.iter().position(|c| c.rows.contains(&line)))
    }

    fn card_at(&self, p: [f32; 2]) -> Option<usize> {
        self.cards.iter().position(|c| c.holds(p))
    }
}

impl DialogueDoc {
    /// Shows all of the picture.
    pub fn whole_tree(&mut self) {
        let (plan, pane) = (Plan::new(&self.file), self.camera.pane);
        let room = |i: usize| (pane[i] - 60.0).max(50.0) / plan.size[i].max(1.0);
        let zoom = room(0).min(room(1)).clamp(ZOOM.0, 1.0);
        self.camera.zoom.set(zoom);
        self.camera.pan.set([0, 1].map(|i| ((pane[i] - plan.size[i] * zoom) / 2.0).max(30.0)));
    }

    /// Brings the selected line into view; `middle`: even if it is there already.
    pub fn show_in_tree(&mut self, middle: bool) {
        let plan = Plan::new(&self.file);
        let Some(card) = self.selected.and_then(|i| plan.card_of(i)).map(|c| &plan.cards[c]) else { return };
        let (cam, pane) = (&self.camera, self.camera.pane);
        let (zoom, pan) = (cam.zoom.get(), cam.pan.get());
        let inside = |i: usize, size: f32| (0.0..=pane[i] - size * zoom).contains(&(card.at[i] * zoom + pan[i]));
        if pane[0] < 1.0 || (!middle && zoom >= READABLE && inside(0, WIDTH) && inside(1, card.height)) {
            return;
        }
        let zoom = if zoom < READABLE { 1.0 } else { zoom };
        cam.zoom.set(zoom);
        cam.pan.set([pane[0] * 0.35 - WIDTH / 2.0 * zoom - card.at[0] * zoom, pane[1] * 0.4 - card.height / 2.0 * zoom - card.at[1] * zoom]);
    }

    fn pane_changed(&mut self, size: [f32; 2]) {
        let first = self.camera.pane[0] < 1.0;
        self.camera.pane = size;
        if !first || size[0] < 1.0 {
            return;
        }
        let plan = Plan::new(&self.file);
        let begins = self.selected.is_none_or(|i| plan.card_of(i).is_none_or(|c| c <= 1));
        if !begins {
            return self.show_in_tree(true);
        }
        // from the start on, all of it if that can still be read
        self.whole_tree();
        if self.camera.zoom.get() < 0.7 {
            let y = (size[1] * 0.35 - plan.cards[0].at[1]).min(30.0);
            self.camera.zoom.set(1.0);
            self.camera.pan.set([30.0, y]);
        }
    }

    /// Lets a reply lead to a card, or to a new line where nothing is.
    fn wire_done(&mut self, reply: usize) {
        let Some((_, end)) = self.camera.wire.take() else { return };
        let plan = Plan::new(&self.file);
        self.select(reply);
        match plan.card_at(end).map(|c| plan.cards[c].says) {
            Some(Says::Line(to)) if Some(to) != self.file.next(reply) => self.lead_to(self.file.rows[to].id()),
            Some(_) => {}
            None => self.add_answer(),
        }
    }
}

/// The line between two points, as the reader's eye follows it: out to the right, in from the left.
/// Far ones go straight down between the columns, so that those of one card lie on each other.
fn curve(a: [f32; 2], b: [f32; 2], in_hand: bool) -> Vec<[f32; 2]> {
    const ROUND: f32 = 22.0;
    if !in_hand && (b[1] - a[1]).abs() > 420.0 && b[0] >= a[0] + ACROSS {
        let (middle, down) = (a[0] + ACROSS / 2.0, (b[1] - a[1]).signum());
        let corner = |from: [f32; 2], over: [f32; 2], to: [f32; 2]| {
            (0..=6).map(move |n| {
                let t = n as f32 / 6.0;
                [0, 1].map(|i| (1.0 - t) * (1.0 - t) * from[i] + 2.0 * (1.0 - t) * t * over[i] + t * t * to[i])
            })
        };
        let first = corner([middle - ROUND, a[1]], [middle, a[1]], [middle, a[1] + ROUND * down]);
        let second = corner([middle, b[1] - ROUND * down], [middle, b[1]], [middle + ROUND, b[1]]);
        return [a].into_iter().chain(first).chain(second).chain([b]).collect();
    }
    let pull = ((b[0] - a[0]).abs() * 0.5).clamp(36.0, 160.0);
    let (c, d) = ([a[0] + pull, a[1]], [b[0] - if in_hand { 0.0 } else { pull }, b[1]]);
    let point = |t: f32| {
        let s = 1.0 - t;
        [0, 1].map(|i| s * s * s * a[i] + 3.0 * s * s * t * c[i] + 3.0 * s * t * t * d[i] + t * t * t * b[i])
    };
    (0..=20).map(|n| point(n as f32 / 20.0)).collect()
}

pub fn view(doc: &DialogueDoc, s: &EditorState, k: &'static Kit) -> El {
    let plan = Plan::new(&doc.file);
    let (cam, zoom) = (&doc.camera, doc.camera.zoom.get());
    let seen = cam.in_view();
    let hits = doc.narrowed().then(|| doc.matches());
    let fits = |line: usize| hits.as_ref().is_none_or(|h| h.binary_search(&line).is_ok());
    let chosen = doc.selected.and_then(|i| plan.card_of(i));

    // the lines; those of the chosen card on top
    let mut shape = Shape::new();
    let mut above: Vec<(Vec<[f32; 2]>, f32, Color)> = Vec::new();
    let corner = [seen[0], seen[1]];
    let here = |points: Vec<[f32; 2]>| points.into_iter().map(|p| [p[0] - corner[0], p[1] - corner[1]]).collect::<Vec<_>>();
    let thin = (1.25 / zoom).min(4.0);
    for (c, card) in plan.cards.iter().enumerate() {
        for (row, to) in plan.leads(&doc.file, c) {
            let line = card.rows[row];
            let from_chosen = chosen == Some(c) && doc.selected.is_none_or(|i| i == line || !card.rows.contains(&i));
            let lit = from_chosen || (chosen == Some(to) && doc.selected.is_some_and(|i| plan.of.contains_key(&i)));
            // the other ways to a card would be a tangle: they are named, and drawn if they matter
            if !lit && plan.cards[to].from != Some((c, row)) {
                continue;
            }
            let (a, b) = ([card.at[0] + WIDTH, card.row_y(row)], plan.cards[to].entry());
            let out = |i: usize| a[i].max(b[i]) + 170.0 < seen[i] || a[i].min(b[i]) - 170.0 > seen[i + 2];
            if out(0) || out(1) {
                continue;
            }
            let points = here(curve(a, b, false));
            match lit {
                true => above.push((points, thin * 1.4, k.c.text_base)),
                false => shape = shape.stroke_with(points, false, thin, LineCap::Round, k.c.border_strong),
            }
        }
    }
    for (points, width, color) in above {
        shape = shape.stroke_with(points, false, width, LineCap::Round, color);
    }
    // the line in the hand lies over the cards
    let in_hand = cam.wire.and_then(|(reply, end)| {
        let card = &plan.cards[plan.card_of(reply)?];
        let row = card.rows.iter().position(|r| *r == reply)?;
        let points = here(curve([card.at[0] + WIDTH, card.row_y(row)], end, true));
        Some(Shape::new().stroke_with(points, false, thin * 1.6, LineCap::Round, k.c.text_accent))
    });
    let over = |shape: Shape| canvas(shape).absolute(seen[0], seen[1]).size(seen[2] - seen[0], seen[3] - seen[1]);
    let target = cam.wire.and_then(|w| plan.card_at(w.1));
    let mut picture = el()
        .key("tree-picture")
        .absolute(0.0, 0.0)
        .size(plan.size[0].max(1.0), plan.size[1].max(1.0))
        .origin(0.0, 0.0)
        .live_scale(&cam.zoom)
        .live_offset(&cam.pan)
        .child(over(shape));
    if let Some(y) = plan.loose.filter(|_| zoom >= READABLE) {
        picture = picture.child(muted(k, "No reply leads to these. A script may still start with them.").absolute(0.0, y));
    }
    for (c, card) in plan.cards.iter().enumerate() {
        let ends = [card.at[0] + WIDTH, card.at[1] + card.height];
        if card.at[0] > seen[2] || card.at[1] > seen[3] || ends[0] < seen[0] || ends[1] < seen[1] {
            continue;
        }
        let known = match card.says {
            Says::Line(i) => fits(i) || card.rows.iter().any(|r| fits(*r)),
            Says::Start => card.rows.iter().any(|r| fits(*r)),
        };
        let look = match (target == Some(c), chosen == Some(c)) {
            (true, _) => k.c.text_accent,
            (_, true) => k.c.text_base,
            _ => k.c.border_weak,
        };
        let far = zoom < READABLE;
        let mut out = if far { shape_of(k, card) } else { card_view(doc, s, k, &plan, c) };
        let edge = if far && chosen == Some(c) { 2.0 / zoom } else { 1.0 };
        out = out.absolute(card.at[0], card.at[1]).size(WIDTH, card.height).padding(1.0).radius(8.0).fill(k.c.layer_01).border(edge, look);
        picture = picture.child(if known { out } else { out.opacity(0.25) });
    }
    picture = picture.children(in_hand.map(over));
    el()
        .key("tree-pane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(k.c.bg_deep)
        .cursor(Cursor::Default)
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_layout(|s: &mut EditorState, [_, _, w, h]| {
            if let Some(d) = front(s).filter(|d| d.camera.pane != [w, h]) {
                d.pane_changed([w, h]);
            }
        })
        .on_drag(|s: &mut EditorState, d, _: &mut Tx| {
            let Some(doc) = front(s) else { return };
            let cam = &mut doc.camera;
            if d.phase == Phase::Down {
                cam.dragged = [0.0; 2];
            }
            let step = [d.dx - cam.dragged[0], d.dy - cam.dragged[1]];
            cam.dragged = [d.dx, d.dy];
            let pan = cam.pan.get();
            cam.pan.set([pan[0] + step[0], pan[1] + step[1]]);
        })
        .on_wheel(|s: &mut EditorState, ev: WheelEvent, _| {
            if let Some(d) = front(s) {
                d.camera.zoom_at([ev.x, ev.y], (ev.dy / 48.0).clamp(-3.0, 3.0).mul_add(0.11, 1.0).clamp(0.7, 1.4));
            }
            true
        })
        .child(picture)
}

/// A card from far away.
fn shape_of(k: &Kit, card: &Card) -> El {
    let bar = |y: f32, w: f32, h: f32, color| el().absolute(12.0, y).size(w, h).radius(3.0).fill(color);
    let mut out = el();
    if card.lines > 0 {
        out = out.child(bar(HEAD, WIDTH - 40.0, card.lines as f32 * TEXT_LINE - 4.0, k.c.border_strong));
    }
    if !card.rows.is_empty() {
        out = out.child(bar(card.row_y(0) - card.at[1] - 8.0, WIDTH - 90.0, card.rows.len() as f32 * REPLY - 8.0, k.c.layer_03));
    }
    out
}

fn card_view(doc: &DialogueDoc, s: &EditorState, k: &'static Kit, plan: &Plan, c: usize) -> El {
    let card = &plan.cards[c];
    let words = |list: List, code: &str| steps::in_words(s.catalog.as_deref(), list, code);
    let press = |line: usize| {
        move |s: &mut EditorState| {
            if let Some(d) = front(s) {
                d.select(line);
            }
        }
    };
    let tag = |label: String, help: String| {
        el().px(5.0).h(16.0).center().radius(k.radius.xs).fill(k.c.layer_03).help(help).child(muted(k, label))
    };
    let warning = |line: usize| {
        let bad = doc.bad.contains(&line);
        bad.then(|| theme::glyph(&glyphs::WARNING, 13.0, k.c.warning.fg).help(doc.file.problems(line).join("\n")))
    };
    let mut out = col();
    match card.says {
        Says::Start => {
            out = out.child(row().h(HEAD).px(10.0).center_y().child(text("The conversation starts").font(k.ty.small_medium).color(k.c.text_base)));
        }
        Says::Line(i) => {
            let r = &doc.file.rows[i];
            let color = if doc.file.is_changed(r) { k.c.warning.fg } else { k.c.text_faint };
            let mut head = row().w_full().h(HEAD).px(10.0).gap(6.0).center_y().child(muted(k, r.id().to_string()).color(color)).child(el().grow(1.0));
            if let Some((mood, _)) = script::mood(r.condition()) {
                head = head.child(tag(mood, words(List::Actions, r.condition())));
            } else if !r.condition().is_empty() {
                head = head.child(tag("does".into(), words(List::Actions, r.condition())));
            }
            if !r.action().is_empty() {
                head = head.child(tag("does".into(), words(List::Actions, r.action())));
            }
            let said = text(r.male_text().to_owned()).font(k.ty.ui_compact).color(k.c.text_base).w_full().wrap_anywhere().max_lines(card.lines);
            let said = el().w_full().h(card.lines as f32 * TEXT_LINE + 6.0).px(10.0).child(said);
            let top = col().key(format!("card-{i}")).w_full().radius(7.0).hover(k.c.hover).on_press(press(i));
            let top = if doc.selected == Some(i) { top.fill(theme::chosen()) } else { top };
            out = out.child(top.child(head.children(warning(i))).child(said));
        }
    }
    for (n, i) in card.rows.iter().copied().enumerate() {
        let r = &doc.file.rows[i];
        let start = card.says == Says::Start;
        let leads = if r.is_npc() { Some(i) } else { doc.file.next(i) }.and_then(|to| plan.of.get(&to).map(|c| (to, *c)));
        let said = match () {
            () if start && r.is_npc() && card.rows.len() == 1 => "Always".into(),
            () if start && r.is_npc() => "Otherwise".into(),
            () if start => format!("If {}", rule(&words(List::Conditions, r.condition()))),
            () if r.is_automatic() => "goes on by itself".into(),
            () => r.male_text().to_owned(),
        };
        let quiet = start || r.is_automatic();
        let label = text(said).font(k.ty.small).color(if quiet { k.c.text_faint } else { k.c.text_muted }).truncate().grow(1.0).min_w(0.0);
        let mut line = row()
            .key(format!("reply-{i}"))
            .w_full()
            .h(REPLY)
            .pl(10.0)
            .pr(12.0)
            .gap(6.0)
            .center_y()
            .radius(k.radius.sm)
            .fill(if doc.selected == Some(i) && !r.is_npc() { theme::chosen() } else { Color::TRANSPARENT })
            .hover(k.c.hover)
            .on_press(press(i))
            .child(label);
        if !start && !r.condition().is_empty() {
            line = line.child(tag("if".into(), words(List::Conditions, r.condition())));
        }
        if !r.action().is_empty() && !r.is_npc() {
            line = line.child(tag("does".into(), words(List::Actions, r.action())));
        }
        line = line.children(warning(i).filter(|_| !r.is_npc()));
        // a way that is not drawn is named; a press goes there
        match leads {
            Some((to, there)) if plan.cards[there].from != Some((c, n)) => {
                let go = el()
                    .key(format!("jump-{i}"))
                    .px(3.0)
                    .radius(k.radius.xs)
                    .hover(k.c.hover)
                    .help("Go there")
                    .on_press(move |s: &mut EditorState| {
                        if let Some(d) = front(s) {
                            d.go_to(to);
                        }
                    })
                    .child(muted(k, format!("→ {}", doc.file.rows[to].id())));
                line = line.child(go);
            }
            None if !start => line = line.child(muted(k, "ends").color(k.c.text_faint)),
            _ => {}
        }
        out = out.child(line);
        out = out.child(if r.is_npc() {
            let dot = el().size(9.0, 9.0).radius(4.5).fill(k.c.icon_muted);
            dot.absolute(WIDTH - 5.5, card.row_y(n) - card.at[1] - 4.5)
        } else {
            knob(k, i, card, n, leads.is_some())
        });
    }
    out
}

/// A rule of the start within a sentence.
fn rule(words: &str) -> String {
    let part = |p: &str| match p.strip_prefix("Remembered: ") {
        Some(name) => name.to_owned(),
        None => p[..1].to_lowercase() + &p[1..],
    };
    words.lines().filter(|p| p.is_char_boundary(1)).map(part).collect::<Vec<_>>().join(", ")
}

/// The end of a reply, to draw a line from.
fn knob(k: &'static Kit, reply: usize, card: &Card, n: usize, leads: bool) -> El {
    let from = [card.at[0] + WIDTH, card.row_y(n)];
    let dot = el().size(9.0, 9.0).radius(4.5).border(1.5, k.c.icon_muted).fill(if leads { k.c.icon_muted } else { k.c.layer_01 });
    el()
        .key(format!("knob-{reply}"))
        .absolute(WIDTH - 10.0, from[1] - card.at[1] - 10.0)
        .size(20.0, 20.0)
        .center()
        .cursor(Cursor::Pointer)
        .help("Drag to what comes next, or into the empty space for a new line")
        .on_drag(move |s: &mut EditorState, d, _: &mut Tx| {
            let Some(doc) = front(s) else { return };
            let zoom = doc.camera.zoom.get();
            let far = d.dx.hypot(d.dy) > 12.0;
            match d.phase {
                Phase::Up if far => doc.wire_done(reply),
                Phase::Move if far => doc.camera.wire = Some((reply, [from[0] + d.dx / zoom, from[1] + d.dy / zoom])),
                _ => doc.camera.wire = None,
            }
        })
        .child(dot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i32, said: &str, next: &str, condition: &str) -> String {
        format!("{{ {id} }}{{ {said} }}{{ {said} }}{{ {next} }}{{ {condition} }}{{ }}\n")
    }

    #[test]
    fn cards_stand_in_order_and_apart() {
        let src = [
            line(1, "Hello.", "#", ""),
            line(2, "Work?", "11", ""),
            line(3, "Bye.", "0", ""),
            line(4, "Who are you?", "21", ""),
            line(11, "No.", "#", ""),
            line(12, "Sorry.", "1", ""),
            line(21, "Nobody.", "#", ""),
            line(22, "I see.", "11", ""),
            line(31, "Lost.", "#", ""),
            line(41, "(Starting Condition)", "21", "G.x == 1"),
        ];
        let file = DlgFile::parse(&src.concat());
        let plan = Plan::new(&file);
        let at = |id: i32| &plan.cards[plan.of[&file.index_of(id).unwrap()]];
        // the start, then what it leads to, then what those lead to
        assert_eq!(plan.cards[0].rows.len(), 2);
        let columns = [1, 21, 11, 31].map(|id| (at(id).at[0] / (WIDTH + ACROSS)).round() as i32);
        assert_eq!(columns, [1, 1, 2, 0]);
        assert_eq!(at(11).from, Some((plan.of[&file.index_of(21).unwrap()], 0)));
        assert!(at(31).at[1] > plan.loose.unwrap() && plan.loose.unwrap() > at(1).at[1].max(at(21).at[1]));
        for (n, a) in plan.cards.iter().enumerate() {
            for b in &plan.cards[..n] {
                assert!(a.at[0] != b.at[0] || a.at[1] >= b.at[1] + b.height || b.at[1] >= a.at[1] + a.height, "{a:?} {b:?}");
            }
        }
        assert_eq!(plan.loose_lines, [file.index_of(31).unwrap()]);
        assert_eq!(plan.card_at([at(11).at[0] + 5.0, at(11).at[1] + 5.0]), plan.card_of(file.index_of(12).unwrap()));
        assert_eq!((text_lines("Hello."), text_lines(&"word ".repeat(100))), (1, MOST_LINES));
    }

    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_trees() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = bck_vfs::VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let paths: Vec<String> = vfs.entries().map(|e| e.path.clone()).filter(|p| p.ends_with(".dlg")).collect();
        let (mut cards, mut loose, mut slowest) = (0, 0, (std::time::Duration::ZERO, String::new()));
        for path in &paths {
            let file = bck_project::load_dialogue(&vfs, path).unwrap();
            let begin = std::time::Instant::now();
            let plan = Plan::new(&file);
            slowest = slowest.max((begin.elapsed(), path.clone()));
            let mut columns: HashMap<i32, Vec<(f32, f32)>> = HashMap::new();
            for c in &plan.cards {
                columns.entry(c.at[0] as i32).or_default().push((c.at[1], c.at[1] + c.height));
                loose += usize::from(plan.loose.is_some_and(|l| c.at[1] > l));
            }
            for column in columns.values_mut() {
                column.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert!(column.windows(2).all(|w| w[0].1 <= w[1].0), "{path}");
            }
            assert_eq!(plan.of.len() + 1, plan.cards.len(), "{path}");
            cards += plan.cards.len();
        }
        println!("{} conversations, {cards} cards, {loose} nothing leads to, at most {:?} for {}", paths.len(), slowest.0, slowest.1);
    }

    #[test]
    fn a_reply_is_wired_to_a_card_or_a_new_line() {
        let src = [line(1, "Hello.", "#", ""), line(2, "Bye.", "0", ""), line(11, "Wait.", "#", "")];
        let mut doc = DialogueDoc::new("dlg/a.dlg".into(), DlgFile::parse(&src.concat()));
        let plan = Plan::new(&doc.file);
        let end = plan.cards[plan.of[&2]].at.map(|v| v + 4.0);
        doc.camera.wire = Some((1, end));
        doc.wire_done(1);
        assert_eq!(doc.file.rows[1].link_id(), "11");
        doc.camera.wire = Some((1, [-500.0, -500.0]));
        doc.wire_done(1);
        let new = doc.selected.unwrap();
        assert_eq!((doc.file.rows[new].male_text(), doc.file.rows[1].link_id()), ("New line", "21"));
        doc.undo_or_redo(true);
        doc.undo_or_redo(true);
        assert_eq!((doc.file.rows[1].link_id(), doc.file.rows.iter().filter(|r| r.is_there()).count()), ("0", 3));
    }
}
