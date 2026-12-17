use std::collections::BTreeMap;
use std::fmt::Write;

use gitrooter_git::GraphEdge;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphScale {
    pub lane_width: f32,
    pub row_height: f32,
}

impl Default for GraphScale {
    fn default() -> GraphScale {
        GraphScale {
            lane_width: 1.0,
            row_height: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanePath {
    pub colour: usize,
    pub commands: String,
}

pub fn lane_paths(above: &[GraphEdge], below: &[GraphEdge], scale: GraphScale) -> Vec<LanePath> {
    let mut paths: BTreeMap<usize, String> = BTreeMap::new();
    for edge in above {
        let commands = paths.entry(edge.colour).or_default();
        upper_half(commands, edge, scale);
    }
    for edge in below {
        let commands = paths.entry(edge.colour).or_default();
        lower_half(commands, edge, scale);
    }
    paths
        .into_iter()
        .map(|(colour, commands)| LanePath { colour, commands })
        .collect()
}

pub fn lane_count(column: usize, above: &[GraphEdge], below: &[GraphEdge]) -> usize {
    above
        .iter()
        .chain(below)
        .flat_map(|edge| [edge.from_column, edge.to_column])
        .chain([column])
        .max()
        .unwrap_or(column)
        + 1
}

fn upper_half(commands: &mut String, edge: &GraphEdge, scale: GraphScale) {
    let from = centre(edge.from_column, scale);
    let to = centre(edge.to_column, scale);
    let y = |fraction: f32| fraction * scale.row_height;
    if edge.from_column == edge.to_column {
        append(commands, format_args!("M {to} 0 L {to} {}", y(0.5)));
    } else {
        let middle = (from + to) / 2.0;
        let control = (from + 3.0 * to) / 4.0;
        append(
            commands,
            format_args!(
                "M {middle} 0 C {control} {} {to} {} {to} {}",
                y(0.125),
                y(0.25),
                y(0.5)
            ),
        );
    }
}

fn lower_half(commands: &mut String, edge: &GraphEdge, scale: GraphScale) {
    let from = centre(edge.from_column, scale);
    let to = centre(edge.to_column, scale);
    let y = |fraction: f32| fraction * scale.row_height;
    if edge.from_column == edge.to_column {
        append(
            commands,
            format_args!("M {from} {} L {from} {}", y(0.5), y(1.0)),
        );
    } else {
        let middle = (from + to) / 2.0;
        let control = (3.0 * from + to) / 4.0;
        append(
            commands,
            format_args!(
                "M {from} {} C {from} {} {control} {} {middle} {}",
                y(0.5),
                y(0.75),
                y(0.875),
                y(1.0)
            ),
        );
    }
}

fn append(commands: &mut String, segment: std::fmt::Arguments<'_>) {
    if !commands.is_empty() {
        commands.push(' ');
    }
    let _ = commands.write_fmt(segment);
}

fn centre(column: usize, scale: GraphScale) -> f32 {
    (column as f32 + 0.5) * scale.lane_width
}
#[cfg(test)]
mod tests {
    use gitrooter_git::EdgeKind;

    use super::*;

    fn edge(from_column: usize, to_column: usize, colour: usize) -> GraphEdge {
        let kind = if from_column == to_column {
            EdgeKind::Straight
        } else {
            EdgeKind::MergeIn
        };
        GraphEdge {
            from_column,
            to_column,
            colour,
            kind,
        }
    }

    #[test]
    fn straight_lanes_run_through_the_row_centre() {
        let paths = lane_paths(&[edge(0, 0, 0)], &[edge(0, 0, 0)], GraphScale::default());
        assert_eq!(
            paths,
            vec![LanePath {
                colour: 0,
                commands: "M 0.5 0 L 0.5 0.5 M 0.5 0.5 L 0.5 1".to_owned(),
            }]
        );
    }

    #[test]
    fn diagonals_split_into_matching_halves() {
        let below = lane_paths(&[], &[edge(0, 2, 3)], GraphScale::default());
        assert_eq!(below[0].commands, "M 0.5 0.5 C 0.5 0.75 1 0.875 1.5 1");
        let above = lane_paths(&[edge(0, 2, 3)], &[], GraphScale::default());
        assert_eq!(above[0].commands, "M 1.5 0 C 2 0.125 2.5 0.25 2.5 0.5");
        let back = lane_paths(&[edge(2, 0, 1)], &[], GraphScale::default());
        assert_eq!(back[0].commands, "M 1.5 0 C 1 0.125 0.5 0.25 0.5 0.5");
    }

    #[test]
    fn edges_are_grouped_by_colour() {
        let paths = lane_paths(
            &[edge(1, 1, 4), edge(0, 0, 2)],
            &[edge(0, 0, 2)],
            GraphScale::default(),
        );
        let colours: Vec<usize> = paths.iter().map(|path| path.colour).collect();
        assert_eq!(colours, [2, 4]);
        assert_eq!(paths[0].commands, "M 0.5 0 L 0.5 0.5 M 0.5 0.5 L 0.5 1");
        assert_eq!(paths[1].commands, "M 1.5 0 L 1.5 0.5");
    }

    #[test]
    fn coordinates_scale_to_lane_width_and_row_height() {
        let scale = GraphScale {
            lane_width: 16.0,
            row_height: 28.0,
        };
        let paths = lane_paths(&[edge(1, 1, 0)], &[edge(0, 1, 0)], scale);
        assert_eq!(
            paths[0].commands,
            "M 24 0 L 24 14 M 8 14 C 8 21 12 24.5 16 28"
        );
    }

    #[test]
    fn lane_count_covers_every_column_used() {
        assert_eq!(lane_count(0, &[], &[]), 1);
        assert_eq!(lane_count(1, &[edge(0, 0, 0)], &[]), 2);
        assert_eq!(lane_count(0, &[], &[edge(0, 3, 1)]), 4);
        assert_eq!(lane_count(0, &[edge(5, 0, 1)], &[]), 6);
    }
}
