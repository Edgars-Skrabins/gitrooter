use std::cmp::Ordering;

pub fn natural_order(left: &str, right: &str) -> Ordering {
    let (lower_left, lower_right) = (left.to_lowercase(), right.to_lowercase());
    let (mut a, mut b) = (lower_left.as_str(), lower_right.as_str());
    while !a.is_empty() && !b.is_empty() {
        let (part_a, rest_a) = split_part(a);
        let (part_b, rest_b) = split_part(b);
        let order = if is_number(part_a) && is_number(part_b) {
            compare_numbers(part_a, part_b)
        } else {
            part_a.cmp(part_b)
        };
        if order != Ordering::Equal {
            return order;
        }
        (a, b) = (rest_a, rest_b);
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
}

fn is_number(part: &str) -> bool {
    part.starts_with(|character: char| character.is_ascii_digit())
}

fn split_part(text: &str) -> (&str, &str) {
    let number = is_number(text);
    let end = text
        .find(|character: char| character.is_ascii_digit() != number)
        .unwrap_or(text.len());
    text.split_at(end)
}

fn compare_numbers(left: &str, right: &str) -> Ordering {
    let left = left.trim_start_matches('0');
    let right = right.trim_start_matches('0');
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|left, right| natural_order(left, right));
        names
    }

    #[test]
    fn numbers_sort_by_value() {
        assert_eq!(
            sorted(vec!["task-10", "task-2", "task-1", "task-11"]),
            ["task-1", "task-2", "task-10", "task-11"]
        );
        assert_eq!(
            sorted(vec!["v1.10.0", "v1.9.2", "v1.9.10"]),
            ["v1.9.2", "v1.9.10", "v1.10.0"]
        );
    }

    #[test]
    fn letters_sort_without_case_and_shorter_names_first() {
        assert_eq!(
            sorted(vec!["main", "Beta", "feat-1", "feat"]),
            ["Beta", "feat", "feat-1", "main"]
        );
    }

    #[test]
    fn the_order_is_total() {
        assert_eq!(natural_order("a", "a"), Ordering::Equal);
        assert_ne!(natural_order("a01", "a1"), Ordering::Equal);
        assert_ne!(natural_order("Task", "task"), Ordering::Equal);
        assert_eq!(
            natural_order("t99999999999999999999999", "t100000000000000000000000"),
            Ordering::Less
        );
    }
}
