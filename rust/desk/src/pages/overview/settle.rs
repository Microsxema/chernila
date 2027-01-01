//! Расстановка при загрузке: что куда ложится и что нужно сохранить.
//!
//! `plan` ничего не пишет на диск: она двигает карточки и зоны в `Lay` и возвращает, что изменилось.
//! Запись делает `settle`. Так расстановку можно проверять тестами без окна.

use std::collections::BTreeSet;

use super::*;

/// Запомнить положение карточки (или убрать её с холста при None): сначала в данных окна, затем в ядре.
pub(super) fn save_place(app: &Rc<App>, id: &str, b: Option<B>) {
    log::debug!("desk:pages/overview/settle::save_place({})", [chernila_core::journal::arg("id", &id)].join(", "));
    app.data.borrow_mut()["canvas"][id] = match b {
        Some(b) => json!(b),
        None => Value::Null,
    };
    app.call_bg("place", app.in_space(json!({"card": id, "box": b})), |app, done| match done {
        Ok(_) => app.refresh_git(),
        Err(e) => app.fail(&e),
    });
}

/// Запомнить положение зоны.
pub(super) fn save_zone(app: &Rc<App>, id: &str, b: B) {
    log::debug!("desk:pages/overview/settle::save_zone({})", [chernila_core::journal::arg("id", &id)].join(", "));
    if let Some(zones) = app.data.borrow_mut()["zones"].as_array_mut() {
        if let Some(z) = zones.iter_mut().find(|z| z["id"] == id) {
            z["box"] = json!(b);
        }
    }
    app.call_bg("update_zone", app.in_space(json!({"zone": id, "box": b})), |app, done| match done {
        Ok(_) => app.refresh_git(),
        Err(e) => app.fail(&e),
    });
}

/// Что сдвинула расстановка: номера карточек и зон в `Lay`.
#[derive(Default)]
pub(super) struct Moves {
    cards: BTreeSet<usize>,
    zones: BTreeSet<usize>,
}

impl Lay {
    /// Поставил ли человек эту карточку сам (есть сохранённое положение).
    fn saved_at(&self, i: usize) -> bool {
        log::trace!("desk:pages/overview/settle::saved_at({})", [chernila_core::journal::arg("i", &i)].join(", "));
        matches!(self.saved.get(&self.specs[i].id), Some(Some(_)))
    }

    /// Карточка, которую человек уже ставил сам, запоминает новое место; остальные просто занимают его.
    fn move_card(&mut self, i: usize, b: B, moves: &mut Moves) {
        log::debug!("desk:pages/overview/settle::move_card({})", [chernila_core::journal::arg("i", &i)].join(", "));
        if b == self.specs[i].b {
            return;
        }
        self.specs[i].b = b;
        if self.saved_at(i) {
            let id = self.specs[i].id.clone();
            self.saved.insert(id, Some(b));
            moves.cards.insert(i);
        }
    }

    /// Сдвинуть зону и пометить её как изменившуюся.
    fn move_zone(&mut self, zi: usize, b: B, moves: &mut Moves) {
        log::debug!("desk:pages/overview/settle::move_zone({})", [chernila_core::journal::arg("zi", &zi)].join(", "));
        if b != self.zones[zi].b {
            self.zones[zi].b = b;
            moves.zones.insert(zi);
        }
    }

    /// Карточки зоны: у развёрнутой — поставленные человеком, чей центр лежит в ней; у свёрнутой — только записанные в её составе (остальные на холсте видны и ей не принадлежат).
    fn members_of(&self, zi: usize) -> Vec<usize> {
        log::trace!("desk:pages/overview/settle::members_of({})", [chernila_core::journal::arg("zi", &zi)].join(", "));
        let z = &self.zones[zi];
        (0..self.specs.len())
            .filter(|&i| self.saved_at(i) && if z.folded { z.members.contains(&self.specs[i].id) } else { in_zone_box(z, &self.specs[i].b) })
            .collect()
    }
}

/// Карточки вне зон не налезают друг на друга и не уходят за край; зона с карточками уезжает вниз, если на неё налезли.
pub(super) fn settle(app: &Rc<App>, lay: &mut Lay, width: i32) {
    log::trace!("desk:pages/overview/settle::settle({})", [chernila_core::journal::arg("width", &width)].join(", "));
    let moves = plan(lay, width);
    for &i in &moves.cards {
        save_place(app, &lay.specs[i].id, Some(lay.specs[i].b));
    }
    for &zi in &moves.zones {
        save_zone(app, &lay.zones[zi].id, lay.zones[zi].b);
    }
}

/// Привести расстановку в порядок: вернуть в окно ушедшее за край, развести наложенное, поставить карточки в зонах под заголовок. Ничего не пишет, только возвращает, что изменилось.
pub(super) fn plan(lay: &mut Lay, width: i32) -> Moves {
    log::trace!("desk:pages/overview/settle::plan({})", [chernila_core::journal::arg("width", &width)].join(", "));
    for c in &mut lay.specs {
        if let Some(Some(b)) = lay.saved.get(&c.id) {
            c.b = *b;
        }
    }
    let width = width.max(720);
    let mut moves = Moves::default();
    let kept = settle_free(lay, width, &mut moves);
    let mut order: Vec<usize> = (0..lay.zones.len()).collect();
    order.sort_by_key(|&i| lay.zones[i].b[1]);
    let mut zone_rects: Vec<B> = Vec::new();
    for zi in order {
        settle_zone(lay, zi, width, &kept, &mut zone_rects, &mut moves);
    }
    moves
}

/// Карточки вне зон: влезают в ширину, не налезают друг на друга. Возвращает занятые ими места.
fn settle_free(lay: &mut Lay, width: i32, moves: &mut Moves) -> Vec<B> {
    log::trace!("desk:pages/overview/settle::settle_free({})", [chernila_core::journal::arg("width", &width)].join(", "));
    let mut free: Vec<usize> = (0..lay.specs.len())
        .filter(|&i| {
            let id = &lay.specs[i].id;
            // карточки свёрнутых зон скрыты: на холсте их нет, и мешать другим они не могут
            lay.saved.get(id) != Some(&None) && !lay.zones.iter().any(|z| if z.folded { z.members.contains(id) } else { in_zone_box(z, &lay.specs[i].b) })
        })
        .collect();
    free.sort_by_key(|&i| std::cmp::Reverse(lay.specs[i].b[2] * lay.specs[i].b[3]));
    let mut kept: Vec<B> = Vec::new();
    for i in free {
        let [x, y, w, tall] = lay.specs[i].b;
        let w = w.min(width - 32);
        let x = x.min(width - 16 - w).max(0);
        let mut b = [x, y, w, tall];
        if kept.iter().any(|k| near(&b, k)) {
            if let Some(p) = free_spot(&kept, w, tall, width, 6000) {
                b = [p[0], p[1], w, tall];
            }
        }
        lay.move_card(i, b, moves);
        kept.push(lay.specs[i].b);
    }
    kept
}

/// Привести в порядок зону: втянуть своих внутрь, сложить столбиком под заголовком, отодвинуть от посторонних карточек.
fn settle_zone(lay: &mut Lay, zi: usize, width: i32, kept: &[B], zone_rects: &mut Vec<B>, moves: &mut Moves) {
    log::trace!(
        "desk:pages/overview/settle::settle_zone({})",
        [chernila_core::journal::arg("zi", &zi), chernila_core::journal::arg("width", &width)].join(", ")
    );
    let members = lay.members_of(zi);
    // свёрнутая зона занимает только полосу шапки, а её карточки скрыты: внутри них ничего не раскладывается
    let folded = lay.zones[zi].folded;
    pull_inside(lay, zi, &members, width, moves);
    if !folded {
        stack_members(lay, zi, &members, moves);
    }
    let height = if folded { ZONE_HEAD } else { lay.zones[zi].b[3] };
    clear_of_blockers(lay, zi, &members, height, kept, zone_rects, moves);
    let [x, y, w, _] = lay.zones[zi].b;
    zone_rects.push([x, y, w, height]);
}

/// Зона не уходит за правый край окна: вместе с карточками возвращается внутрь.
fn pull_inside(lay: &mut Lay, zi: usize, members: &[usize], width: i32, moves: &mut Moves) {
    log::debug!(
        "desk:pages/overview/settle::pull_inside({})",
        [chernila_core::journal::arg("zi", &zi), chernila_core::journal::arg("width", &width)].join(", ")
    );
    let [zx, zy, zw, zh] = lay.zones[zi].b;
    let maxx = (width - 16 - zw).max(0);
    if zx <= maxx {
        return;
    }
    let d = maxx - zx;
    lay.move_zone(zi, [maxx, zy, zw, zh], moves);
    for &m in members {
        let b = lay.specs[m].b;
        lay.move_card(m, [b[0] + d, b[1], b[2], b[3]], moves);
    }
}

/// Внутри зоны карточки не налезают друг на друга и не лезут на шапку; зона растёт под них, если иначе не помещаются.
fn stack_members(lay: &mut Lay, zi: usize, members: &[usize], moves: &mut Moves) {
    log::trace!("desk:pages/overview/settle::stack_members({})", [chernila_core::journal::arg("zi", &zi)].join(", "));
    let [zx, zy, zw, zh] = lay.zones[zi].b;
    let mut grown = zh;
    let mut order = members.to_vec();
    order.sort_by_key(|&i| (lay.specs[i].b[1], lay.specs[i].b[0]));
    let mut placed: Vec<B> = Vec::new();
    for i in order {
        let [x, y, w, t] = lay.specs[i].b;
        let w = w.min(zw - GAP * 2).max(120);
        let mut b = [x.max(zx + GAP).min(zx + zw - GAP - w), y.max(zy + ZONE_HEAD), w, t];
        while let Some(k) = placed.iter().find(|k| near(&b, k)) {
            b[1] = k[1] + k[3] + GAP;
        }
        placed.push(b);
        lay.move_card(i, b, moves);
        grown = grown.max(b[1] + b[3] + GAP - zy);
    }
    lay.move_zone(zi, [zx, zy, zw, grown], moves);
}

/// Если на зону (высотой `zh` на холсте) налезли чужие карточки или другая зона, она вместе со своими карточками уезжает вниз.
fn clear_of_blockers(lay: &mut Lay, zi: usize, members: &[usize], zh: i32, kept: &[B], zone_rects: &[B], moves: &mut Moves) {
    log::debug!(
        "desk:pages/overview/settle::clear_of_blockers({})",
        [chernila_core::journal::arg("zi", &zi), chernila_core::journal::arg("zh", &zh)].join(", ")
    );
    let [zx, zy, zw, _] = lay.zones[zi].b;
    let member_boxes: Vec<B> = members.iter().map(|&i| lay.specs[i].b).collect();
    let mut shift = 0;
    for _ in 0..30 {
        let rect = [zx, zy + shift, zw, zh];
        let blockers: Vec<B> = kept.iter().filter(|k| !member_boxes.contains(k)).chain(zone_rects.iter()).filter(|k| near(&rect, k)).copied().collect();
        if blockers.is_empty() {
            break;
        }
        shift = blockers.iter().map(|k| k[1] + k[3]).max().unwrap_or(0) + GAP - zy;
    }
    if shift == 0 {
        return;
    }
    let full = lay.zones[zi].b[3];
    lay.move_zone(zi, [zx, zy + shift, zw, full], moves);
    for &m in members {
        let b = lay.specs[m].b;
        lay.move_card(m, [b[0], b[1] + shift, b[2], b[3]], moves);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &str, b: B) -> Spec {
        Spec { id: id.into(), title: id.into(), color: String::new(), kind: Kind::Tasks, b }
    }

    fn zone(id: &str, b: B) -> ZoneD {
        ZoneD { id: id.into(), b, folded: false, members: vec![], title: String::new(), tags: Value::Null }
    }

    fn lay(specs: Vec<Spec>, zones: Vec<ZoneD>) -> Lay {
        let saved = specs.iter().map(|s| (s.id.clone(), Some(s.b))).collect();
        Lay { specs, saved, zones }
    }

    #[test]
    fn overlapping_cards_in_a_zone_are_stacked_below_the_header() {
        let mut l = lay(vec![spec("a", [30, 256, 246, 180]), spec("b", [30, 294, 246, 220])], vec![zone("z", [16, 250, 274, 276])]);
        let moves = plan(&mut l, 1600);
        let (a, b) = (l.specs[0].b, l.specs[1].b);
        assert!(a[1] >= 250 + ZONE_HEAD);
        assert!(!near(&a, &b), "карточки в зоне налезают друг на друга: {a:?} {b:?}");
        assert!(l.zones[0].b[3] >= b[1] + b[3] + GAP - 250, "зона не выросла под карточки");
        assert!(moves.zones.contains(&0) && !moves.cards.is_empty());
    }

    #[test]
    fn zone_past_the_right_edge_comes_back_with_its_cards() {
        let mut l = lay(vec![spec("a", [1500, 300, 200, 150])], vec![zone("z", [1480, 250, 300, 300])]);
        plan(&mut l, 1600);
        assert!(l.zones[0].b[0] + l.zones[0].b[2] <= 1600 - 16);
        let (z, c) = (l.zones[0].b, l.specs[0].b);
        assert!(c[0] >= z[0] && c[0] + c[2] <= z[0] + z[2], "карточка осталась снаружи зоны: {z:?} {c:?}");
    }

    #[test]
    fn free_cards_do_not_overlap_and_stay_in_the_window() {
        let mut l = lay(vec![spec("a", [16, 16, 300, 200]), spec("b", [30, 30, 300, 200]), spec("c", [1580, 16, 300, 200])], vec![]);
        plan(&mut l, 1600);
        let boxes: Vec<B> = l.specs.iter().map(|s| s.b).collect();
        for (i, p) in boxes.iter().enumerate() {
            assert!(p[0] >= 0 && p[0] + p[2] <= 1600, "карточка {i} вышла за окно: {p:?}");
            for q in &boxes[i + 1..] {
                assert!(!near(p, q), "карточки налезают: {p:?} {q:?}");
            }
        }
    }

    #[test]
    fn zone_moves_down_when_a_free_card_sits_on_it() {
        let mut l = lay(vec![spec("big", [16, 16, 600, 300]), spec("in", [30, 330, 200, 100])], vec![zone("z", [16, 300, 300, 200])]);
        plan(&mut l, 1600);
        assert!(l.zones[0].b[1] >= 16 + 300 + GAP, "зона не уехала из-под карточки: {:?}", l.zones[0].b);
        assert!(l.specs[1].b[1] >= l.zones[0].b[1], "карточка зоны осталась на месте, зона уехала без неё");
    }

    #[test]
    fn folded_zone_below_an_unfolded_one_is_pushed_down() {
        let mut folded = zone("f", [16, 400, 300, 200]);
        folded.folded = true;
        let mut l = lay(vec![spec("a", [30, 300, 200, 100])], vec![zone("z", [16, 250, 300, 300]), folded]);
        plan(&mut l, 1600);
        assert!(l.zones[1].b[1] >= 250 + 300 + GAP, "свёрнутая зона осталась под развёрнутой: {:?}", l.zones[1].b);
        assert_eq!(l.zones[1].b[3], 200, "полная высота свёрнутой зоны сохраняется");
    }

    #[test]
    fn folded_zone_under_free_cards_is_moved_below_them() {
        // как в жизни: свёрнутая зона высотой 100 и три карточки, чьи центры в неё не попадают
        let mut folded = zone("f", [20, 525, 935, 100]);
        folded.folded = true;
        let cards = vec![spec("a", [35, 510, 194, 204]), spec("b", [243, 510, 292, 180]), spec("c", [549, 510, 300, 180])];
        let mut l = lay(cards, vec![folded]);
        plan(&mut l, 1600);
        assert!(l.zones[0].b[1] >= 510 + 204 + GAP, "зона осталась под карточками: {:?}", l.zones[0].b);
    }

    #[test]
    fn hidden_cards_of_a_folded_zone_do_not_hold_back_the_next_zone() {
        // две свёрнутые зоны подряд: скрытые карточки верхней не должны отодвигать нижнюю
        let mut top = zone("t", [16, 250, 946, 154]);
        top.folded = true;
        top.members = vec!["a".into()];
        let mut next = zone("n", [16, 302, 900, 200]);
        next.folded = true;
        let mut l = lay(vec![spec("a", [30, 300, 200, 100])], vec![top, next]);
        plan(&mut l, 1600);
        assert_eq!(l.zones[1].b[1], 302, "нижняя зона уехала из-за скрытой карточки");
    }

    #[test]
    fn already_tidy_layout_changes_nothing() {
        let mut l = lay(vec![spec("a", [16, 16, 300, 200]), spec("b", [340, 16, 300, 200])], vec![]);
        let moves = plan(&mut l, 1600);
        assert!(moves.cards.is_empty() && moves.zones.is_empty());
    }
}
