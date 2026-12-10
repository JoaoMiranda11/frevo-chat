use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Menor caminho em grid 2D (4 direções). A sequência exclui o ponto inicial.
pub fn find_path(
    width: i32,
    height: i32,
    blocked: &HashSet<Point>,
    start: Point,
    goal: Point,
) -> Vec<Point> {
    if start == goal {
        return Vec::new();
    }
    if goal.x < 0 || goal.x >= width || goal.y < 0 || goal.y >= height || blocked.contains(&goal) {
        return Vec::new();
    }

    let mut open = BinaryHeap::new();
    open.push(Node {
        p: start,
        g: 0,
        f: manhattan(start, goal),
    });

    let mut came_from = HashMap::new();
    let mut g_score = HashMap::from([(start, 0)]);
    let mut closed = HashSet::new();
    let dirs = [
        Point { x: 1, y: 0 },
        Point { x: -1, y: 0 },
        Point { x: 0, y: 1 },
        Point { x: 0, y: -1 },
    ];

    while let Some(curr) = open.pop() {
        if curr.p == goal {
            return reconstruct(&came_from, start, goal);
        }
        if !closed.insert(curr.p) {
            continue;
        }
        for d in dirs {
            let next = Point {
                x: curr.p.x + d.x,
                y: curr.p.y + d.y,
            };
            if next.x < 0 || next.x >= width || next.y < 0 || next.y >= height {
                continue;
            }
            if blocked.contains(&next) || closed.contains(&next) {
                continue;
            }
            let tentative = curr.g + 1;
            if g_score.get(&next).is_none_or(|prev| tentative < *prev) {
                came_from.insert(next, curr.p);
                g_score.insert(next, tentative);
                open.push(Node {
                    p: next,
                    g: tentative,
                    f: tentative + manhattan(next, goal),
                });
            }
        }
    }
    Vec::new()
}

fn reconstruct(came_from: &HashMap<Point, Point>, start: Point, goal: Point) -> Vec<Point> {
    let mut rev = Vec::new();
    let mut p = goal;
    while p != start {
        rev.push(p);
        p = match came_from.get(&p) {
            Some(prev) => *prev,
            None => return Vec::new(),
        };
    }
    rev.reverse();
    rev
}

fn manhattan(a: Point, b: Point) -> i32 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct Node {
    p: Point,
    g: i32,
    f: i32,
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .cmp(&self.f)
            .then(other.g.cmp(&self.g))
            .then(self.p.x.cmp(&other.p.x))
            .then(self.p.y.cmp(&other.p.y))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_avoids_obstacles() {
        let blocked = HashSet::from([Point { x: 1, y: 0 }, Point { x: 1, y: 1 }]);
        let path = find_path(5, 5, &blocked, Point { x: 0, y: 0 }, Point { x: 2, y: 0 });
        assert!(!path.is_empty(), "esperava caminho válido");
        assert!(path.iter().all(|p| !blocked.contains(p)));
        assert_eq!(*path.last().unwrap(), Point { x: 2, y: 0 });
    }
}
