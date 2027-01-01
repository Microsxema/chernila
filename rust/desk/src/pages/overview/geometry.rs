//! Зазоры между карточками: близость, подход вплотную, скольжение.

/// Рамка [x, y, ширина, высота] в пикселях холста.
pub type B = [i32; 4];

/// Между карточками всегда остаётся зазор.
pub const GAP: i32 = 14;

/// Две рамки слишком близко или налезают.
pub fn near(a: &B, b: &B) -> bool {
    a[0] < b[0] + b[2] + GAP && b[0] < a[0] + a[2] + GAP && a[1] < b[1] + b[3] + GAP && b[1] < a[1] + a[3] + GAP
}

/// Ближайшая допустимая точка по пути from → to (бисекция): карточка доходит до соседа, а не залипает раньше.
fn approach(ok: &dyn Fn([i32; 2]) -> bool, from: [i32; 2], to: [i32; 2]) -> [i32; 2] {
    if ok(to) {
        return to;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let at = |t: f64| [0, 1].map(|k| from[k] + ((to[k] - from[k]) as f64 * t).round() as i32);
    for _ in 0..9 {
        let mid = (lo + hi) / 2.0;
        if ok(at(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(lo)
}

/// Куда реально можно сдвинуться: сразу к цели либо вдоль одной из осей — что дальше.
pub fn slide(ok: &dyn Fn([i32; 2]) -> bool, cur: [i32; 2], target: [i32; 2]) -> [i32; 2] {
    let far = |p: [i32; 2]| ((p[0] - cur[0]) as f64).hypot((p[1] - cur[1]) as f64);
    [target, [target[0], cur[1]], [cur[0], target[1]]]
        .into_iter()
        .map(|t| approach(ok, cur, t))
        .max_by(|p, q| far(*p).partial_cmp(&far(*q)).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(cur)
}

/// Первое свободное место слева-сверху, где рамка w×h не задевает занятые.
pub fn free_spot(taken: &[B], w: i32, h: i32, width: i32, limit: i32) -> Option<[i32; 2]> {
    log::trace!(
        "desk:pages/overview/geometry::free_spot({})",
        [
            chernila_core::journal::arg("w", &w),
            chernila_core::journal::arg("h", &h),
            chernila_core::journal::arg("width", &width),
            chernila_core::journal::arg("limit", &limit)
        ]
        .join(", ")
    );
    let mut top = 16;
    while top < limit {
        let mut left = 16;
        while left + w <= width - 16 {
            if !taken.iter().any(|t| near(&[left, top, w, h], t)) {
                return Some([left, top]);
            }
            left += 16;
        }
        top += 16;
    }
    None
}

/// Раскладка карточек зоны: положения относительно левого верхнего угла зоны и нужная высота зоны.
pub struct Flow {
    pub at: Vec<[i32; 2]>,
    pub height: i32,
}

/// Карточки ложатся рядами слева направо под шапку высотой `head`; когда ряд не вмещается в `width`, начинается новый.
/// Зазоры между карточками и до краёв зоны равны `GAP`, поэтому карточки никогда не налезают друг на друга.
pub fn flow(width: i32, head: i32, sizes: &[[i32; 2]]) -> Flow {
    log::trace!(
        "desk:pages/overview/geometry::flow({})",
        [chernila_core::journal::arg("width", &width), chernila_core::journal::arg("head", &head)].join(", ")
    );
    let (mut x, mut y, mut tallest) = (GAP, head, 0);
    let mut at = Vec::with_capacity(sizes.len());
    for &[w, h] in sizes {
        if x > GAP && x + w + GAP > width {
            x = GAP;
            y += tallest + GAP;
            tallest = 0;
        }
        at.push([x, y]);
        x += w + GAP;
        tallest = tallest.max(h);
    }
    Flow { at, height: y + tallest + GAP }
}

/// Рамка зоны после растяжения за край или угол: `sides` = [-1, 0 или 1] по x и по y (левый/правый, верхний/нижний край), `d` — смещение курсора.
/// Зона не уже и не ниже `floor`, не выходит за [0, `right`] и не отпускает карточки `members`: они остаются внутри, а над верхней из них остаётся шапка высотой `head`.
pub fn edge_resize(start: &B, d: [i32; 2], sides: [i32; 2], members: &[B], head: i32, floor: [i32; 2], right: i32) -> B {
    log::trace!(
        "desk:pages/overview/geometry::edge_resize({})",
        [chernila_core::journal::arg("head", &head), chernila_core::journal::arg("right", &right)].join(", ")
    );
    let [x0, y0, w0, h0] = *start;
    let (left, top) = (x0, y0);
    let (rr, bb) = (x0 + w0, y0 + h0);
    let hold_l = members.iter().map(|m| m[0] - GAP).min().unwrap_or(rr - floor[0]);
    let hold_t = members.iter().map(|m| m[1] - head).min().unwrap_or(bb - floor[1]);
    let hold_r = members.iter().map(|m| m[0] + m[2] + GAP).max().unwrap_or(left + floor[0]);
    let hold_b = members.iter().map(|m| m[1] + m[3] + GAP).max().unwrap_or(top + floor[1]);
    // границы могут разойтись (карточка у самого края холста или выступает за зону): тогда верхняя граница подтягивается к нижней, а не паникует
    let within = |v: i32, lo: i32, hi: i32| v.max(lo).min(hi.max(lo));
    let l = if sides[0] < 0 { within(left + d[0], 0, hold_l.min(rr - floor[0])) } else { left };
    let t = if sides[1] < 0 { within(top + d[1], 0, hold_t.min(bb - floor[1])) } else { top };
    let r = if sides[0] > 0 { within(rr + d[0], hold_r.max(left + floor[0]), right.max(rr)) } else { rr };
    let b = if sides[1] > 0 { (bb + d[1]).max(hold_b.max(top + floor[1])) } else { bb };
    [l, t, r - l, b - t]
}

/// Левый верхний угол карточки `size`, прижатый так, чтобы она целиком лежала в зоне `zone` (слева и справа зазор, сверху шапка `head`, снизу зазор).
/// Если карточка в зону не помещается, возвращается `at` как есть.
pub fn keep_inside(zone: &B, size: [i32; 2], at: [i32; 2], head: i32) -> [i32; 2] {
    log::trace!("desk:pages/overview/geometry::keep_inside({})", [chernila_core::journal::arg("head", &head)].join(", "));
    let (max_x, max_y) = (zone[0] + zone[2] - GAP - size[0], zone[1] + zone[3] - GAP - size[1]);
    let (min_x, min_y) = (zone[0] + GAP, zone[1] + head);
    if max_x < min_x || max_y < min_y {
        return at;
    }
    [at[0].clamp(min_x, max_x), at[1].clamp(min_y, max_y)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_respects_gap() {
        assert!(near(&[0, 0, 100, 100], &[110, 0, 100, 100]));
        assert!(!near(&[0, 0, 100, 100], &[114, 0, 100, 100]));
    }

    #[test]
    fn slide_stops_at_neighbour_and_slides_along_axis() {
        let wall = [200, 0, 100, 500];
        let ok = |p: [i32; 2]| !near(&[p[0], p[1], 100, 100], &wall);
        let got = slide(&ok, [0, 0], [300, 300]);
        assert!(got[0] <= 200 - 100 - GAP + 1, "x {got:?}");
        assert!(got[1] > 100, "y {got:?}");
    }

    #[test]
    fn free_spot_skips_taken() {
        let taken = [[16, 16, 300, 200]];
        let p = free_spot(&taken, 300, 200, 1000, 4000).unwrap();
        assert!(!near(&[p[0], p[1], 300, 200], &taken[0]));
    }

    #[test]
    fn cards_flow_in_rows_and_never_overlap() {
        let sizes = [[200, 100], [200, 150], [200, 80], [300, 60]];
        let f = flow(460, 38, &sizes);
        // в ряд помещаются две карточки (14 + 200 + 14 + 200 + 14 = 442 ≤ 460)
        assert_eq!(f.at, vec![[14, 38], [228, 38], [14, 38 + 150 + GAP], [14, 38 + 150 + GAP + 80 + GAP]]);
        assert_eq!(f.height, 38 + 150 + GAP + 80 + GAP + 60 + GAP);
        for (i, p) in f.at.iter().enumerate() {
            for (j, q) in f.at.iter().enumerate().filter(|(j, _)| *j > i) {
                assert!(!near(&[p[0], p[1], sizes[i][0], sizes[i][1]], &[q[0], q[1], sizes[j][0], sizes[j][1]]), "{i} {j}");
            }
        }
    }

    #[test]
    fn zone_edges_move_but_keep_the_cards_inside() {
        let zone = [100, 100, 400, 400];
        let card = [[130, 160, 100, 100]];
        // нижний край вниз растёт, вверх не уходит выше карточки
        assert_eq!(edge_resize(&zone, [0, 80], [0, 1], &card, 38, [160, 100], 2000), [100, 100, 400, 480]);
        assert_eq!(edge_resize(&zone, [0, -400], [0, 1], &card, 38, [160, 100], 2000)[3], 160 + 100 + GAP - 100);
        // верхний край вверх растёт (зона уезжает вверх), вниз не заходит за шапку над карточкой
        assert_eq!(edge_resize(&zone, [0, -60], [0, -1], &card, 38, [160, 100], 2000), [100, 40, 400, 460]);
        assert_eq!(edge_resize(&zone, [0, 300], [0, -1], &card, 38, [160, 100], 2000)[1], 160 - 38);
        // левый край и угол
        assert_eq!(edge_resize(&zone, [-50, -50], [-1, -1], &card, 38, [160, 100], 2000), [50, 50, 450, 450]);
        // пустая зона не уже и не ниже минимума
        assert_eq!(edge_resize(&zone, [-900, -900], [1, 1], &[], 38, [160, 100], 2000)[2..], [160, 100]);
        // за правый предел не уходит
        assert_eq!(edge_resize(&zone, [900, 0], [1, 0], &card, 38, [160, 100], 700)[2], 600);
    }

    #[test]
    fn card_over_a_zone_is_kept_wholly_inside() {
        let zone = [100, 100, 500, 300];
        assert_eq!(keep_inside(&zone, [200, 100], [560, 380], 38), [600 - GAP - 200, 400 - GAP - 100]);
        assert_eq!(keep_inside(&zone, [200, 100], [90, 90], 38), [100 + GAP, 138]);
        assert_eq!(keep_inside(&zone, [200, 100], [300, 200], 38), [300, 200]);
        // слишком большая карточка не двигается
        assert_eq!(keep_inside(&zone, [600, 100], [50, 150], 38), [50, 150]);
    }

    #[test]
    fn zone_resize_never_panics_on_odd_geometry() {
        // карточка у левого и верхнего края холста, другая выступает за правый край зоны
        let zone = [0, 0, 400, 300];
        let cards = [[2, 5, 100, 100], [330, 100, 120, 100]];
        for sides in [[-1, 0], [1, 0], [0, -1], [0, 1], [-1, -1], [1, 1], [-1, 1], [1, -1]] {
            for d in [[-500, -500], [500, 500], [0, 0], [-30, 40]] {
                let r = edge_resize(&zone, d, sides, &cards, 38, [160, 100], 380);
                assert!(r[2] >= 160 || sides[0] == 0, "{sides:?} {d:?} {r:?}");
                assert!(r[0] >= 0 && r[1] >= 0 && r[3] >= 100, "{sides:?} {d:?} {r:?}");
            }
        }
    }
}
