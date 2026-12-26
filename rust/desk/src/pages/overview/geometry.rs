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
}
