use std::collections::HashSet;
use std::hash::Hash;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    Straight,
    MergeIn,
    BranchOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GraphEdge {
    pub from_column: usize,
    pub to_column: usize,
    pub colour: usize,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) column: usize,
    pub(crate) colour: usize,
}

struct Lane<T> {
    target: T,
    colour: usize,
    source: usize,
    is_merge: bool,
}

pub(crate) struct LaneLayout<T> {
    lanes: Vec<Option<Lane<T>>>,
    joins: Vec<Lane<T>>,
    placed: HashSet<T>,
    next_colour: usize,
    has_pending_row: bool,
    is_out_of_order: bool,
}

impl<T: Clone + Eq + Hash> LaneLayout<T> {
    pub(crate) fn new() -> LaneLayout<T> {
        LaneLayout {
            lanes: Vec::new(),
            joins: Vec::new(),
            placed: HashSet::new(),
            next_colour: 0,
            has_pending_row: false,
            is_out_of_order: false,
        }
    }

    pub(crate) fn place(&mut self, id: &T, parents: &[T]) -> (Placement, Option<Vec<GraphEdge>>) {
        let column = self.column_for(id);
        let previous_edges = self
            .has_pending_row
            .then(|| self.close_row(Some((id, column))));
        let mut colour = None;
        for slot in &mut self.lanes {
            if slot.as_ref().is_some_and(|lane| lane.target == *id) {
                if colour.is_none() {
                    colour = slot.as_ref().map(|lane| lane.colour);
                }
                *slot = None;
            }
        }
        let colour = colour.unwrap_or_else(|| self.new_colour());
        if self.lanes.len() <= column {
            self.lanes.resize_with(column + 1, || None);
        }
        self.placed.insert(id.clone());
        for (index, parent) in parents.iter().enumerate() {
            if self.placed.contains(parent) {
                self.is_out_of_order = true;
                continue;
            }
            if parents[..index].contains(parent) {
                continue;
            }
            self.place_parent(parent, index == 0, column, colour);
        }
        while self.lanes.last().is_some_and(Option::is_none) {
            self.lanes.pop();
        }
        self.has_pending_row = true;
        (Placement { column, colour }, previous_edges)
    }

    pub(crate) fn is_out_of_order(&self) -> bool {
        self.is_out_of_order
    }

    pub(crate) fn finish(&mut self) -> Vec<GraphEdge> {
        if self.has_pending_row {
            self.close_row(None)
        } else {
            Vec::new()
        }
    }

    fn place_parent(&mut self, parent: &T, is_first: bool, column: usize, colour: usize) {
        let existing = self.lane_column(parent);
        if is_first {
            match existing {
                Some(existing) if existing < column => self.joins.push(Lane {
                    target: parent.clone(),
                    colour,
                    source: column,
                    is_merge: false,
                }),
                _ => {
                    self.lanes[column] = Some(Lane {
                        target: parent.clone(),
                        colour,
                        source: column,
                        is_merge: false,
                    })
                }
            }
            return;
        }
        if let Some(existing) = existing {
            let colour = self.lanes[existing]
                .as_ref()
                .map_or(colour, |lane| lane.colour);
            self.joins.push(Lane {
                target: parent.clone(),
                colour,
                source: column,
                is_merge: true,
            });
            return;
        }
        let slot = self.free_column();
        if self.lanes.len() <= slot {
            self.lanes.resize_with(slot + 1, || None);
        }
        let colour = self.new_colour();
        self.lanes[slot] = Some(Lane {
            target: parent.clone(),
            colour,
            source: column,
            is_merge: true,
        });
    }

    fn close_row(&mut self, next: Option<(&T, usize)>) -> Vec<GraphEdge> {
        let mut edges = Vec::new();
        for (index, lane) in self.lanes.iter().enumerate() {
            if let Some(lane) = lane {
                let to = match next {
                    Some((id, column)) if lane.target == *id => column,
                    _ => index,
                };
                edges.push(edge(lane, to));
            }
        }
        let joins = std::mem::take(&mut self.joins);
        for join in joins {
            let to = match next {
                Some((id, column)) if join.target == *id => column,
                _ => self.lane_column(&join.target).unwrap_or(join.source),
            };
            edges.push(edge(&join, to));
        }
        for (index, lane) in self.lanes.iter_mut().enumerate() {
            if let Some(lane) = lane {
                lane.source = index;
                lane.is_merge = false;
            }
        }
        self.has_pending_row = false;
        edges
    }

    fn column_for(&self, id: &T) -> usize {
        self.lane_column(id).unwrap_or_else(|| self.free_column())
    }

    fn lane_column(&self, id: &T) -> Option<usize> {
        self.lanes
            .iter()
            .position(|lane| lane.as_ref().is_some_and(|lane| lane.target == *id))
    }

    fn free_column(&self) -> usize {
        self.lanes
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.lanes.len())
    }

    fn new_colour(&mut self) -> usize {
        let colour = self.next_colour;
        self.next_colour += 1;
        colour
    }
}

fn edge<T>(lane: &Lane<T>, to_column: usize) -> GraphEdge {
    let kind = if lane.source == to_column {
        EdgeKind::Straight
    } else if lane.is_merge {
        EdgeKind::MergeIn
    } else {
        EdgeKind::BranchOut
    };
    GraphEdge {
        from_column: lane.source,
        to_column,
        colour: lane.colour,
        kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(column: usize, colour: usize) -> GraphEdge {
        GraphEdge {
            from_column: column,
            to_column: column,
            colour,
            kind: EdgeKind::Straight,
        }
    }

    fn diagonal(from_column: usize, to_column: usize, colour: usize, kind: EdgeKind) -> GraphEdge {
        GraphEdge {
            from_column,
            to_column,
            colour,
            kind,
        }
    }

    fn layout(rows: &[(u32, &[u32])]) -> Vec<(Placement, Vec<GraphEdge>)> {
        let mut layout = LaneLayout::new();
        let mut result: Vec<(Placement, Vec<GraphEdge>)> = Vec::new();
        for (id, parents) in rows {
            let (placement, previous) = layout.place(id, parents);
            if let Some(previous) = previous {
                result.last_mut().unwrap().1 = previous;
            }
            result.push((placement, Vec::new()));
        }
        result.last_mut().unwrap().1 = layout.finish();
        result
    }

    #[test]
    fn linear_history_stays_in_one_column() {
        let rows = layout(&[(3, &[2]), (2, &[1]), (1, &[])]);
        assert!(rows.iter().all(|(placement, _)| placement.column == 0));
        assert!(rows.iter().all(|(placement, _)| placement.colour == 0));
        assert_eq!(rows[0].1, vec![straight(0, 0)]);
        assert_eq!(rows[1].1, vec![straight(0, 0)]);
        assert!(rows[2].1.is_empty());
    }

    #[test]
    fn merge_opens_and_closes_a_side_lane() {
        let rows = layout(&[(4, &[3, 2]), (2, &[1]), (3, &[1]), (1, &[])]);
        let columns: Vec<usize> = rows.iter().map(|(placement, _)| placement.column).collect();
        let colours: Vec<usize> = rows.iter().map(|(placement, _)| placement.colour).collect();
        assert_eq!(columns, vec![0, 1, 0, 0]);
        assert_eq!(colours, vec![0, 1, 0, 0]);
        assert_eq!(
            rows[0].1,
            vec![straight(0, 0), diagonal(0, 1, 1, EdgeKind::MergeIn)]
        );
        assert_eq!(rows[1].1, vec![straight(0, 0), straight(1, 1)]);
        assert_eq!(
            rows[2].1,
            vec![straight(0, 0), diagonal(1, 0, 1, EdgeKind::BranchOut)]
        );
        assert!(rows[3].1.is_empty());
    }

    #[test]
    fn independent_tips_get_their_own_columns() {
        let rows = layout(&[(3, &[1]), (2, &[1]), (1, &[])]);
        assert_eq!(
            rows[0].0,
            Placement {
                column: 0,
                colour: 0
            }
        );
        assert_eq!(
            rows[1].0,
            Placement {
                column: 1,
                colour: 1
            }
        );
        assert_eq!(rows[0].1, vec![straight(0, 0)]);
        assert_eq!(
            rows[1].1,
            vec![straight(0, 0), diagonal(1, 0, 1, EdgeKind::BranchOut)]
        );
        assert_eq!(
            rows[2].0,
            Placement {
                column: 0,
                colour: 0
            }
        );
    }

    #[test]
    fn merge_parent_already_in_a_lane_joins_it() {
        let rows = layout(&[(5, &[4]), (3, &[2, 4]), (4, &[1]), (2, &[1]), (1, &[])]);
        assert_eq!(
            rows[1].0,
            Placement {
                column: 1,
                colour: 1
            }
        );
        assert_eq!(
            rows[1].1,
            vec![
                straight(0, 0),
                straight(1, 1),
                diagonal(1, 0, 0, EdgeKind::MergeIn)
            ]
        );
    }

    #[test]
    fn already_placed_parents_are_ignored() {
        let mut lanes = LaneLayout::new();
        lanes.place(&1, &[]);
        assert!(!lanes.is_out_of_order());
        lanes.place(&2, &[1]);
        assert!(lanes.is_out_of_order());
        let rows = layout(&[(1, &[]), (2, &[1])]);
        assert!(rows[0].1.is_empty());
        assert!(rows[1].1.is_empty());
    }
}
