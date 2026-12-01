//! The skill tree page of the companion: the own items, unlocked or not, each hung under the
//! player whose world holds it (as far as received items, hints and the own world tell), and
//! the other way round what the own world holds for everybody else (own slot, then the items,
//! then the players who get them). Drawn as a tree with
//! curved edges: the own slot at the root, players as branches, items as leaves.
use super::*;
use kastrel_core::archipelago::tree::{self, Branch, Holder, Leaf, LeafState};

/// Leaves a branch shows before "+ N more".
const LEAVES: usize = 6;
const ROOT_W: f32 = 132.;
const ROOT_H: f32 = 112.;
const BRANCH_W: f32 = 176.;
const BRANCH_H: f32 = 60.;
const LEAF_H: f32 = 42.;
const LEAF_GAP: f32 = 6.;
const COL_GAP: f32 = 44.;
const BLOCK_GAP: f32 = 22.;
/// Narrow pages (the overlay's column) draw the tree top-down, leaves indented under branches.
const WIDE: f32 = 640.;
const INDENT: f32 = 28.;

/// Dots that run along an edge: one trip takes `period` seconds, `dots` of them follow each
/// other, `back` runs them from the end to the start.
#[derive(Clone, Copy)]
struct Flow {
    period: f32,
    dots: usize,
    back: bool,
    color: Hsla,
}

/// The three kinds of node a line runs between.
#[derive(Clone, Copy, PartialEq)]
enum Node {
    Root,
    Branch,
    Leaf,
}

/// Whether an item travels along the line from `from` to `to`. An item starts where it lies
/// and ends with whoever gets it, and the tree is drawn in that order:
/// - what I need lies in the holder's world (the leaf is its spot there); the holder finds it
///   and it comes to me: leaf → branch → root, drawn root | branches | leaves;
/// - what waits on me lies in my world and goes to the player of the branch: root → leaf →
///   branch, drawn root | leaves | branches.
fn travels(side: TreeSide, from: Node, to: Node) -> bool {
    matches!(
        (side, from, to),
        (_, Node::Leaf, Node::Branch) | (TreeSide::Needs, Node::Branch, Node::Root) | (TreeSide::Waits, Node::Root, Node::Leaf)
    )
}

/// The colour of a line to an item nobody knows the place of yet: quiet, but still seen on
/// the dark glass (the border colour alone is almost invisible as a thin dashed line).
fn unknown_line(p: &Palette) -> Hsla {
    p.dim.opacity(0.5)
}

/// One line of the tree.
#[derive(Clone)]
struct Edge {
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Hsla,
    width: f32,
    dashed: bool,
    /// down a spine and then a bend into the node (top-down trees), else an S from left to right
    spine: bool,
    flow: Option<Flow>,
}

impl Edge {
    fn new(from: Point<Pixels>, to: Point<Pixels>, color: Hsla, width: f32, dashed: bool) -> Self {
        Self { from, to, color, width, dashed, spine: false, flow: None }
    }
    fn flow(mut self, period: f32, dots: usize, back: bool, color: Hsla) -> Self {
        self.flow = Some(Flow { period, dots, back, color });
        self
    }
    fn spine(mut self, on: bool) -> Self {
        self.spine = on;
        self
    }
    fn thinner(mut self) -> Self {
        // never so thin that a dashed line disappears
        self.width = (self.width * 0.7).max(1.2);
        self
    }
}

/// The lines of the tree as a view of their own: it redraws itself every frame for the
/// moving dots, without the rest of the companion being drawn again.
pub(super) struct EdgeLayer {
    edges: Vec<Edge>,
    start: std::time::Instant,
}

impl EdgeLayer {
    pub(super) fn new() -> Self {
        Self { edges: vec![], start: std::time::Instant::now() }
    }
}

/// The point at `u` (0 to 1) along an edge, as it is drawn.
fn along(a: Point<Pixels>, b: Point<Pixels>, spine: bool, u: f32) -> Point<Pixels> {
    let (ax, ay, bx, by) = (f32::from(a.x), f32::from(a.y), f32::from(b.x), f32::from(b.y));
    if !spine {
        // the S curve: control points halfway across, at the heights of the two ends
        let mid = (ax + bx) / 2.;
        let v = 1. - u;
        let x = v * v * v * ax + 3. * v * v * u * mid + 3. * v * u * u * mid + u * u * u * bx;
        let y = v * v * v * ay + 3. * v * v * u * ay + 3. * v * u * u * by + u * u * u * by;
        return point(px(x), px(y));
    }
    // down the spine, then the bend into the node, split by their lengths
    let bend = (by - 12.).max(ay);
    let straight = bend - ay;
    let curve = (bx - ax).abs() + (by - bend);
    let split = if straight + curve <= 0. { 0. } else { straight / (straight + curve) };
    if u <= split {
        let k = if split <= 0. { 0. } else { u / split };
        return point(px(ax), px(ay + straight * k));
    }
    let k = (u - split) / (1. - split).max(0.0001);
    let w = 1. - k;
    // quadratic from (ax, bend) over (ax, by) to (bx, by)
    let x = w * w * ax + 2. * w * k * ax + k * k * bx;
    let y = w * w * bend + 2. * w * k * by + k * k * by;
    point(px(x), px(y))
}

impl Render for EdgeLayer {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let moving = self.edges.iter().any(|e| e.flow.is_some());
        if moving {
            window.request_animation_frame();
        }
        let (edges, t) = (self.edges.clone(), self.start.elapsed().as_secs_f32());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for (i, e) in edges.iter().enumerate() {
                    let (a, b) = (bounds.origin + e.from, bounds.origin + e.to);
                    let mut path = PathBuilder::stroke(px(e.width));
                    if e.dashed {
                        path = path.dash_array(&[px(4.), px(4.)]);
                    }
                    path.move_to(a);
                    if !e.spine {
                        // an S from left to right
                        let mid = (f32::from(a.x) + f32::from(b.x)) / 2.;
                        path.cubic_bezier_to(b, point(px(mid), a.y), point(px(mid), b.y));
                    } else {
                        // down the spine, then a curve into the node
                        let bend = (f32::from(b.y) - 12.).max(f32::from(a.y));
                        path.line_to(point(a.x, px(bend)));
                        path.curve_to(b, point(a.x, b.y));
                    }
                    if let Ok(built) = path.build() {
                        window.paint_path(built, e.color);
                    }
                    let Some(f) = e.flow else { continue };
                    // each edge starts at its own place in the cycle, so they do not march in step
                    let phase = (i as f32 * 0.618).fract();
                    for k in 0..f.dots {
                        let mut u = (t / f.period + phase + k as f32 / f.dots as f32).fract();
                        if f.back {
                            u = 1. - u;
                        }
                        // fade in and out at the ends
                        let alpha = (u * std::f32::consts::PI).sin();
                        let c = along(a, b, e.spine, u);
                        for (r, o) in [(6., 0.18), (3., 0.95)] {
                            let r: f32 = r;
                            let dot = Bounds::new(point(c.x - px(r), c.y - px(r)), size(px(2. * r), px(2. * r)));
                            window.paint_quad(fill(dot, f.color.opacity(o * alpha)).corner_radii(px(r)));
                        }
                    }
                }
            },
        )
        .size_full()
    }
}

/// What the tree shows: the own needs, or who waits on the own world.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum TreeSide {
    #[default]
    Needs,
    Waits,
}

/// A row on the leaf side: an item, the button that shows the rest of a branch, or the one
/// that folds an opened branch back in.
enum Row<'a> {
    Leaf(&'a Leaf),
    More(usize),
    Less,
}

fn branch_key(h: &Holder) -> String {
    match h {
        Holder::Start => "#start".into(),
        Holder::Me => "#me".into(),
        Holder::Unknown => "#unknown".into(),
        Holder::Player(n) => n.clone(),
    }
}

impl Companion {
    fn leaf_matches(filter: &str, b: &Branch, l: &Leaf) -> bool {
        if filter.is_empty() {
            return true;
        }
        let holder = match &b.holder {
            Holder::Player(n) => n.as_str(),
            _ => "",
        };
        format!("{} {} {} {}", l.item, l.location, holder, b.game).to_lowercase().contains(filter)
    }

    /// The rows a branch shows: open branches all (and a button to fold them back in), others
    /// the first few; the unknown items only when asked for, since a game's list can be long.
    fn branch_rows<'a>(&self, b: &'a Branch, leaves: &[&'a Leaf], searching: bool) -> Vec<Row<'a>> {
        let opened = self.tree_open.contains(&branch_key(&b.holder));
        let open = searching || opened;
        let limit = match (&b.holder, open) {
            (_, true) => usize::MAX,
            (Holder::Unknown, false) => 0,
            _ => LEAVES,
        };
        let mut rows: Vec<Row> = leaves.iter().take(limit).map(|l| Row::Leaf(*l)).collect();
        if leaves.len() > limit {
            rows.push(Row::More(leaves.len() - limit));
        }
        // while searching everything shows anyway, so there is nothing to fold
        let folds = match &b.holder {
            Holder::Unknown => !leaves.is_empty(),
            _ => leaves.len() > LEAVES,
        };
        if opened && !searching && folds {
            rows.push(Row::Less);
        }
        rows
    }

    pub(super) fn render_tree(&mut self, st: &State, page_w: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let side = self.tree_side;
        let filter = self.search.read(cx).value().trim().to_lowercase();
        let searching = !filter.is_empty();
        let everything = self.tree_everything;
        let mut branches = match side {
            TreeSide::Needs => tree::needs(st),
            TreeSide::Waits => tree::waits(st),
        };
        // who waits on me: without the small stuff, only what matters or was asked for
        if side == TreeSide::Waits && !everything {
            for b in &mut branches {
                b.leaves.retain(|l| important(l.flags) || l.hint_status > 0);
            }
            branches.retain(|b| !b.leaves.is_empty());
        }
        let me = st.players.iter().find(|pl| pl.me).map(|pl| pl.name.clone()).unwrap_or_else(|| self.target.slot.clone());
        let (got, all) = (branches.iter().map(|b| b.unlocked()).sum::<usize>(), branches.iter().map(|b| b.leaves.len()).sum::<usize>());

        // ---- header: which way round, a legend, and the counts
        let seg = |id: &'static str, label: &'static str, ic: IconName, on: bool, to: TreeSide, cx: &mut Context<Self>| {
            pressable(id)
                .role(Role::Tab)
                .selected(on)
                .flex_1()
                .h(px(34.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .cursor_pointer()
                .when(on, |d| d.bg(p.accent_soft).text_color(p.text).font_weight(FontWeight::SEMIBOLD))
                .when(!on, |d| d.text_color(p.muted).hover(|s| s.bg(p.surface_hover)))
                .child(icon(ic).size_4().text_color(if on { p.accent } else { p.muted }))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tree_side = to;
                    cx.notify()
                }))
        };
        let legend_dot = |c: Hsla, dashed: bool, label: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(div().w(px(18.)).h(px(2.)).when(!dashed, |d| d.bg(c)).when(dashed, |d| d.border_t_2().border_color(c).border_dashed()))
                .child(div().text_xs().text_color(p.muted).child(label))
        };
        let (got_label, open_label) = match side {
            TreeSide::Needs => (tr("unlocked"), tr("still locked")),
            TreeSide::Waits => (tr("sent"), tr("still waiting")),
        };
        let narrow = page_w < WIDE;
        let about: &'static str = match side {
            TreeSide::Needs => tr("Every item of your game, hung under whoever unlocks it: the start, your own world, or the player whose world holds it. Where it lies comes from hints, so a hint moves an item out of the unknown."),
            TreeSide::Waits => tr("What your world holds for the others, under each player. Collect its place and the item goes to them; what they asked for with a hint is marked."),
        };
        let mut col = div().px(px(PAGE)).pb_6().flex().flex_col().gap_3();
        col = col
            .child(div().pt_3().child(Input::new(&self.search)))
            .child(
                glass(&p)
                    .p_1()
                    .flex()
                    .gap_1()
                    .child(seg("tree-needs", tr("What I need"), IconName::Backpack, side == TreeSide::Needs, TreeSide::Needs, cx))
                    .child(seg("tree-waits", tr("Who waits on me"), IconName::Earth, side == TreeSide::Waits, TreeSide::Waits, cx)),
            )
            // the explanation takes three lines: narrow pages (the overlay's column) keep it in
            // a tooltip, so the tree starts on the first screen
            .when(!narrow, |d| d.child(hint_text(&p, about)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_4()
                    .gap_y_1()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{got} {got_label} · {} {open_label}", all - got)))
                    .when(narrow, |d| {
                        d.child(div().id("tree-about").text_color(p.dim).hover(|s| s.text_color(p.text)).child(icon(IconName::Info).size_4()).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(about).build(window, cx)))
                    })
                    .child(legend_dot(p.accent, false, got_label))
                    .child(legend_dot(hint_color(&p, 30), true, tr("known where")))
                    .child(legend_dot(unknown_line(&p), true, tr("unknown")))
                    .when(side == TreeSide::Waits, |d| {
                        d.child(div().id("tree-all").flex().items_center().text_xs().text_color(p.muted).child(
                            Switch::new("tree-all-sw").checked(everything).small().label(tr("Small stuff too")).on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.tree_everything = *on;
                                cx.notify()
                            })),
                        ))
                    }),
            );
        if branches.is_empty() {
            let text = match side {
                TreeSide::Needs => tr("As soon as you are connected, your items show up here, each under whoever unlocks it."),
                TreeSide::Waits => tr("Your world holds nothing more that matters for the others."),
            };
            return col.child(quiet(&p, IconName::Network, text)).into_any_element();
        }

        // ---- the rows each branch shows, after the search
        let shown: Vec<(&Branch, Vec<&Leaf>)> = branches
            .iter()
            .map(|b| {
                let holder_hit = matches!(&b.holder, Holder::Player(n) if searching && n.to_lowercase().contains(&filter));
                (b, b.leaves.iter().filter(|l| holder_hit || Self::leaf_matches(&filter, b, l)).collect::<Vec<_>>())
            })
            .filter(|(_, l)| !l.is_empty())
            .collect();
        if shown.is_empty() {
            return col.child(quiet(&p, IconName::SearchX, tr("Nothing in the tree matches your search."))).into_any_element();
        }
        let wide = page_w >= WIDE;
        let inner_w = (page_w - 2. * PAGE).max(260.);
        let mut nodes: Vec<AnyElement> = vec![];
        let mut edges: Vec<Edge> = vec![];
        // an item's line: solid when done, dashed while it waits. Dots run the way the item
        // travels (see `travels`); what is on its way runs faster than what has arrived
        let leaf_edge = |from, to, l: &Leaf, (a, b): (Node, Node)| {
            let back = !travels(side, a, b);
            let hint = hint_color(&p, if l.hint_status > 0 { l.hint_status } else { 30 });
            match l.state {
                LeafState::Unlocked => Edge::new(from, to, item_color(&p, l.flags).opacity(0.8), 2., false).flow(3.4, 1, back, item_color(&p, l.flags)),
                LeafState::Known => Edge::new(from, to, hint.opacity(0.75), 1.6, true).flow(if l.hint_status == 30 { 1.3 } else { 2. }, 2, back, hint),
                LeafState::Locked => Edge::new(from, to, unknown_line(&p), 1.2, true),
            }
        };
        let more_edge = |from, to| Edge::new(from, to, unknown_line(&p), 1.2, true);
        // the root's line to a branch (what I need): what a player gives me runs into the root
        let root_edge = |from, to, b: &Branch| {
            let (done, waiting) = (b.unlocked(), b.leaves.iter().filter(|l| l.state == LeafState::Known).count());
            let strength = if b.leaves.is_empty() { 0. } else { done as f32 / b.leaves.len() as f32 };
            let c = if done > 0 { p.accent } else if waiting > 0 { hint_color(&p, 30) } else { unknown_line(&p) };
            let e = Edge::new(from, to, c.opacity(if done + waiting > 0 { 0.8 } else { 1. }), 1.4 + 2. * strength, done == 0);
            if done + waiting == 0 {
                return e;
            }
            e.flow(if waiting > 0 { 1.8 } else { 2.8 }, 1 + (done + waiting).min(6) / 3, !travels(side, Node::Root, Node::Branch), c)
        };
        // the height the rows of a branch take
        let rows_h = |rows: &[Row]| if rows.is_empty() { 0. } else { rows.len() as f32 * (LEAF_H + LEAF_GAP) - LEAF_GAP };
        let height;
        match (side, wide) {
            (TreeSide::Needs, true) => {
                // root | branches | leaves: the item comes from the player's world to me
                let leaf_x = ROOT_W + COL_GAP + BRANCH_W + COL_GAP;
                let leaf_w = (inner_w - leaf_x).clamp(180., 360.);
                let mut y = 0.;
                let mut branch_mid: Vec<(f32, usize)> = vec![];
                for (bi, (b, leaves)) in shown.iter().enumerate() {
                    let rows = self.branch_rows(b, leaves, searching);
                    let rh = rows_h(&rows);
                    let block = rh.max(BRANCH_H);
                    let by = y + (block - BRANCH_H) / 2.;
                    let ly = y + (block - rh) / 2.;
                    let bx = ROOT_W + COL_GAP;
                    nodes.push(self.branch_node(bi, b, me.as_str(), bx, by, BRANCH_W, cx));
                    let from = point(px(bx + BRANCH_W), px(by + BRANCH_H / 2.));
                    for (ri, row) in rows.iter().enumerate() {
                        let top = ly + ri as f32 * (LEAF_H + LEAF_GAP);
                        let to = point(px(leaf_x), px(top + LEAF_H / 2.));
                        match row {
                            Row::Leaf(l) => {
                                edges.push(leaf_edge(from, to, l, (Node::Branch, Node::Leaf)));
                                nodes.push(self.leaf_node((bi, ri), b, l, leaf_x, top, leaf_w, side, cx));
                            }
                            Row::More(_) => {
                                edges.push(more_edge(from, to));
                                nodes.push(self.more_node(bi, b, row, leaf_x, top, leaf_w, cx));
                            }
                            // a button, not an item: no line runs to it
                            Row::Less => nodes.push(self.more_node(bi, b, row, leaf_x, top, leaf_w, cx)),
                        }
                    }
                    branch_mid.push((by + BRANCH_H / 2., bi));
                    y += block + BLOCK_GAP;
                }
                height = (y - BLOCK_GAP).max(ROOT_H);
                // the root in the middle of the first screen of branches, so it is seen at once
                let root_y = ((height.min(560.) - ROOT_H) / 2.).max(0.);
                nodes.push(self.root_node(&me, &st.game, got, all, side, 0., root_y, ROOT_W, ROOT_H));
                let root_out = point(px(ROOT_W), px(root_y + ROOT_H / 2.));
                for (mid, bi) in branch_mid {
                    edges.push(root_edge(root_out, point(px(ROOT_W + COL_GAP), px(mid)), shown[bi].0));
                }
            }
            (TreeSide::Waits, true) => {
                // root | leaves | branches: the item goes from my world to the player who gets it
                let leaf_x = ROOT_W + COL_GAP;
                let leaf_w = (inner_w - leaf_x - COL_GAP - BRANCH_W).clamp(180., 360.);
                let bx = leaf_x + leaf_w + COL_GAP;
                let mut y = 0.;
                let mut ins: Vec<(f32, Option<&Leaf>)> = vec![];
                for (bi, (b, leaves)) in shown.iter().enumerate() {
                    let rows = self.branch_rows(b, leaves, searching);
                    let rh = rows_h(&rows);
                    let block = rh.max(BRANCH_H);
                    let by = y + (block - BRANCH_H) / 2.;
                    let ly = y + (block - rh) / 2.;
                    nodes.push(self.branch_node(bi, b, me.as_str(), bx, by, BRANCH_W, cx));
                    let to = point(px(bx), px(by + BRANCH_H / 2.));
                    for (ri, row) in rows.iter().enumerate() {
                        let top = ly + ri as f32 * (LEAF_H + LEAF_GAP);
                        let mid = top + LEAF_H / 2.;
                        let out = point(px(leaf_x + leaf_w), px(mid));
                        match row {
                            Row::Leaf(l) => {
                                edges.push(leaf_edge(out, to, l, (Node::Leaf, Node::Branch)));
                                nodes.push(self.leaf_node((bi, ri), b, l, leaf_x, top, leaf_w, side, cx));
                                ins.push((mid, Some(*l)));
                            }
                            Row::More(_) => {
                                edges.push(more_edge(out, to));
                                nodes.push(self.more_node(bi, b, row, leaf_x, top, leaf_w, cx));
                                ins.push((mid, None));
                            }
                            Row::Less => nodes.push(self.more_node(bi, b, row, leaf_x, top, leaf_w, cx)),
                        }
                    }
                    y += block + BLOCK_GAP;
                }
                height = (y - BLOCK_GAP).max(ROOT_H);
                let root_y = ((height.min(560.) - ROOT_H) / 2.).max(0.);
                nodes.push(self.root_node(&me, &st.game, got, all, side, 0., root_y, ROOT_W, ROOT_H));
                let root_out = point(px(ROOT_W), px(root_y + ROOT_H / 2.));
                // a line from my world to every item in it, thinner: many leave the root
                for (mid, l) in ins {
                    let at = point(px(leaf_x), px(mid));
                    edges.push(match l {
                        Some(l) => leaf_edge(root_out, at, l, (Node::Root, Node::Leaf)).thinner(),
                        None => more_edge(root_out, at).thinner(),
                    });
                }
            }
            (TreeSide::Needs, false) => {
                // top-down: the root, then each branch with its leaves indented below it
                let mut y = 0.;
                nodes.push(self.root_node(&me, &st.game, got, all, side, 0., y, inner_w, 64.));
                let root_out = point(px(22.), px(64.));
                y += 64. + BLOCK_GAP;
                for (bi, (b, leaves)) in shown.iter().enumerate() {
                    let bx = INDENT;
                    nodes.push(self.branch_node(bi, b, me.as_str(), bx, y, inner_w - bx, cx));
                    edges.push(root_edge(root_out, point(px(bx), px(y + BRANCH_H / 2.)), b).spine(true));
                    let from = point(px(bx + 20.), px(y + BRANCH_H));
                    y += BRANCH_H + LEAF_GAP;
                    for (ri, row) in self.branch_rows(b, leaves, searching).iter().enumerate() {
                        let lx = bx + INDENT + 12.;
                        let to = point(px(lx), px(y + LEAF_H / 2.));
                        match row {
                            Row::Leaf(l) => {
                                edges.push(leaf_edge(from, to, l, (Node::Branch, Node::Leaf)).spine(true));
                                nodes.push(self.leaf_node((bi, ri), b, l, lx, y, inner_w - lx, side, cx));
                            }
                            Row::More(_) => {
                                edges.push(more_edge(from, to).spine(true));
                                nodes.push(self.more_node(bi, b, row, lx, y, inner_w - lx, cx));
                            }
                            Row::Less => nodes.push(self.more_node(bi, b, row, lx, y, inner_w - lx, cx)),
                        }
                        y += LEAF_H + LEAF_GAP;
                    }
                    y += BLOCK_GAP - LEAF_GAP;
                }
                height = y;
            }
            (TreeSide::Waits, false) => {
                // top-down: the root, then per player its items off the root's spine with the
                // player beside them, so the item still goes from my world to the player
                let mut y = 0.;
                nodes.push(self.root_node(&me, &st.game, got, all, side, 0., y, inner_w, 64.));
                let root_out = point(px(22.), px(64.));
                y += 64. + BLOCK_GAP;
                let lx = INDENT + 12.;
                let chip_w = (inner_w * 0.32).clamp(96., 150.);
                let gap = 36.;
                let leaf_w = (inner_w - lx - gap - chip_w).max(120.);
                let bx = lx + leaf_w + gap;
                for (bi, (b, leaves)) in shown.iter().enumerate() {
                    let rows = self.branch_rows(b, leaves, searching);
                    let rh = rows_h(&rows);
                    let block = rh.max(BRANCH_H);
                    let by = y + (block - BRANCH_H) / 2.;
                    let ly = y + (block - rh) / 2.;
                    nodes.push(self.branch_node(bi, b, me.as_str(), bx, by, chip_w, cx));
                    let to = point(px(bx), px(by + BRANCH_H / 2.));
                    for (ri, row) in rows.iter().enumerate() {
                        let top = ly + ri as f32 * (LEAF_H + LEAF_GAP);
                        let (at, out) = (point(px(lx), px(top + LEAF_H / 2.)), point(px(lx + leaf_w), px(top + LEAF_H / 2.)));
                        match row {
                            Row::Leaf(l) => {
                                edges.push(leaf_edge(root_out, at, l, (Node::Root, Node::Leaf)).thinner().spine(true));
                                edges.push(leaf_edge(out, to, l, (Node::Leaf, Node::Branch)));
                                nodes.push(self.leaf_node((bi, ri), b, l, lx, top, leaf_w, side, cx));
                            }
                            Row::More(_) => {
                                edges.push(more_edge(root_out, at).thinner().spine(true));
                                edges.push(more_edge(out, to));
                                nodes.push(self.more_node(bi, b, row, lx, top, leaf_w, cx));
                            }
                            Row::Less => nodes.push(self.more_node(bi, b, row, lx, top, leaf_w, cx)),
                        }
                    }
                    y += block + BLOCK_GAP;
                }
                height = y;
            }
        }
        self.tree_edges.update(cx, |layer, cx| {
            layer.edges = edges;
            cx.notify();
        });
        let lines = div().absolute().inset_0().child(self.tree_edges.clone());
        col.child(div().relative().w(px(inner_w)).h(px(height)).child(lines).children(nodes).with_animation(("tree", side as usize), Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()), |el, t| el.opacity(t)))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn root_node(&mut self, me: &str, game: &str, got: usize, all: usize, side: TreeSide, x: f32, y: f32, w: f32, h: f32) -> AnyElement {
        let p = self.pal;
        let pct = if all == 0 { 0. } else { got as f32 / all as f32 };
        let tall = h >= 100.;
        glass(&p)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .p_3()
            .border_color(p.accent.opacity(0.45))
            .bg(p.accent_soft)
            .flex()
            .when(tall, |d| d.flex_col().items_center().justify_center().gap_1())
            .when(!tall, |d| d.items_center().gap_3())
            .child(self.avatar(me, if tall { 44. } else { 38. }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .when(tall, |d| d.items_center())
                    .when(!tall, |d| d.flex_1())
                    .child(div().text_sm().font_weight(FontWeight::BOLD).truncate().child(me.to_string()))
                    .child(div().text_xs().text_color(p.muted).truncate().child(match side {
                        TreeSide::Needs => format!("{got}/{all} · {}", if game.is_empty() { tr("Your items") } else { game }),
                        TreeSide::Waits => format!("{got}/{all} {}", tr("sent")),
                    })),
            )
            .child(div().when(tall, |d| d.w_full()).when(!tall, |d| d.w(px(80.))).h(px(4.)).rounded_full().bg(p.surface_active).child(div().h_full().rounded_full().w(relative(pct.clamp(0.02, 1.))).bg(p.accent)))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn branch_node(&mut self, i: usize, b: &Branch, me: &str, x: f32, y: f32, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let (got, all) = (b.unlocked(), b.leaves.len());
        let (pic, name, sub): (AnyElement, String, String) = match &b.holder {
            Holder::Start => (round_icon(&p, IconName::Gift, p.accent), tr("Start").into(), tr("Given at the start").into()),
            Holder::Me => (self.avatar(me, 30.).into_any_element(), tr("Your world").into(), tr("You unlock these yourself").into()),
            Holder::Unknown => (round_icon(&p, IconName::CircleQuestionMark, p.dim), tr("Not found yet").into(), tr("No hint yet").into()),
            Holder::Player(n) => (self.avatar(n, 30.).into_any_element(), n.clone(), b.game.clone()),
        };
        let key = branch_key(&b.holder);
        let holder = b.holder.clone();
        glass_button(&p, ("tree-branch", i))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(BRANCH_H))
            .px_2p5()
            .flex()
            .items_center()
            .gap_2p5()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
            .child(pic)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().flex().items_center().gap_1p5().child(div().flex_1().min_w_0().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(name)).child(div().flex_shrink_0().text_xs().text_color(if got == all { p.accent } else { p.muted }).child(format!("{got}/{all}"))))
                    .child(div().text_xs().text_color(p.dim).truncate().child(sub))
                    .child(div().h(px(3.)).rounded_full().bg(p.surface_active).child(div().h_full().rounded_full().w(relative((got as f32 / all.max(1) as f32).clamp(0.02, 1.))).bg(if got > 0 { p.accent } else { p.border }))),
            )
            .on_click(cx.listener(move |this, _, _, cx| match &holder {
                Holder::Player(n) => this.open(Detail::Player(n.clone()), cx),
                // the others fold their leaves in and out
                _ => {
                    if !this.tree_open.remove(&key) {
                        this.tree_open.insert(key.clone());
                    }
                    cx.notify()
                }
            }))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn leaf_node(&mut self, id: (usize, usize), b: &Branch, l: &Leaf, x: f32, y: f32, w: f32, side: TreeSide, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let unlocked = l.state == LeafState::Unlocked;
        let locked = l.state == LeafState::Locked;
        let c = item_color(&p, l.flags);
        let sub = match (&b.holder, l.state, side) {
            (_, LeafState::Unlocked, TreeSide::Needs) => l.location.clone(),
            (_, LeafState::Unlocked, TreeSide::Waits) => format!("{} · {}", tr("Sent"), l.location),
            (Holder::Unknown, _, _) => tr("Nobody knows where yet").to_string(),
            _ => l.location.clone(),
        };
        let status = (l.hint_status > 0 && l.hint_status < 40 && !unlocked).then(|| pill(hint_label(l.hint_status), hint_color(&p, l.hint_status)));
        let item = l.item.clone();
        let place = l.location_id;
        let hint_btn = (locked && side == TreeSide::Needs).then(|| {
            let (feed, name) = (self.feed.clone(), l.item.clone());
            div().pr_2().child(Button::new(("tree-hint", id.0 * 10_000 + id.1)).xsmall().ghost().icon(IconName::Lightbulb).tooltip(tr("Ask the server where it lies (costs hint points)")).on_click(move |_, _, _| feed.say(format!("!hint {name}"))))
        });
        // the card; the leaf in it opens the item, the hint button next to it is a control of its own
        let el = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(LEAF_H))
            .rounded(px(12.))
            .border_1()
            .flex()
            .items_center()
            .when(unlocked, |d| d.bg(c.opacity(0.10)).border_color(c.opacity(0.35)))
            .when(l.state == LeafState::Known, |d| d.bg(p.surface).border_color(hint_color(&p, if l.hint_status > 0 { l.hint_status } else { 30 }).opacity(0.45)).border_dashed())
            .when(locked, |d| d.bg(p.surface).border_color(p.border).border_dashed().opacity(0.62))
            .hover(|s| s.bg(p.surface_hover).opacity(1.))
            .child(
                pressable(("tree-leaf", id.0 * 10_000 + id.1))
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .child(if locked { round_icon(&p, IconName::Lock, p.dim) } else { item_badge(&p, l.flags, 26.).into_any_element() })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().truncate().when(unlocked, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c)).child(l.item.clone()))
                            .when(!sub.is_empty(), |d| d.child(div().text_xs().text_color(p.dim).truncate().child(sub))),
                    )
                    .children(status)
                    .when(l.count > 1, |d| d.child(div().flex_shrink_0().h(px(20.)).px_2().rounded_full().bg(p.surface_active).text_xs().font_weight(FontWeight::BOLD).flex().items_center().child(format!("×{}", l.count))))
                    .when(unlocked, |d| d.child(icon(IconName::Check).size_4().flex_shrink_0().text_color(c)))
                    .on_click(cx.listener(move |this, _, _, cx| match (side, place) {
                        (TreeSide::Waits, Some(id)) => this.open(Detail::Place(id), cx),
                        _ => this.open(Detail::Item(item.clone()), cx),
                    })),
            )
            .children(hint_btn);
        if l.state != LeafState::Known {
            return el.into_any_element();
        }
        // waiting: the border breathes in the hint's colour (an urgent one faster)
        let hc = hint_color(&p, if l.hint_status > 0 { l.hint_status } else { 30 });
        let period = if l.hint_status == 30 { 1100 } else { 1900 };
        el.with_animation((SharedString::from(format!("tree-pulse-{}", l.item)), id.0 * 10_000 + id.1), Animation::new(Duration::from_millis(period)).repeat(), move |el, t| {
            let breath = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
            el.border_color(hc.opacity(0.25 + 0.65 * breath)).bg(hc.opacity(0.03 + 0.07 * breath))
        })
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn more_node(&mut self, i: usize, b: &Branch, row: &Row, x: f32, y: f32, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let key = branch_key(&b.holder);
        let less = matches!(row, Row::Less);
        let label = match row {
            Row::More(n) => format!("{} {n} {}", if b.holder == Holder::Unknown && *n == b.leaves.len() { tr("Show") } else { "+" }, tr("more")),
            _ => tr("Show less").to_string(),
        };
        pressable(("tree-more", i))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(LEAF_H))
            .px_3()
            .rounded(px(12.))
            .border_1()
            .border_dashed()
            .border_color(p.border)
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(p.muted)
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover).text_color(p.text))
            .child(icon(if less { IconName::ChevronUp } else { IconName::ChevronDown }).size_4())
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if less {
                    this.tree_open.remove(&key);
                } else {
                    this.tree_open.insert(key.clone());
                }
                cx.notify()
            }))
            .into_any_element()
    }
}

/// A round icon in place of a face.
fn round_icon(_p: &Palette, ic: IconName, color: Hsla) -> AnyElement {
    div().size(px(30.)).flex_shrink_0().rounded_full().bg(color.opacity(0.14)).flex().items_center().justify_center().child(icon(ic).size_4().text_color(color)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{travels, Node, TreeSide};

    #[test]
    fn items_run_from_where_they_lie_to_who_gets_them() {
        use Node::*;
        // what I need: item → holder → me
        assert!(travels(TreeSide::Needs, Leaf, Branch) && !travels(TreeSide::Needs, Branch, Leaf));
        assert!(travels(TreeSide::Needs, Branch, Root) && !travels(TreeSide::Needs, Root, Branch));
        // who waits on me: me → item → player
        assert!(travels(TreeSide::Waits, Leaf, Branch) && !travels(TreeSide::Waits, Branch, Leaf));
        assert!(travels(TreeSide::Waits, Root, Leaf) && !travels(TreeSide::Waits, Leaf, Root));
    }
}
