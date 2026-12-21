pub fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

pub fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_outside_the_range_are_clamped() {
        assert_eq!(index(3), 3);
        assert_eq!(index(-1), 0);
        assert_eq!(count(3), 3);
        assert_eq!(count(usize::MAX), i32::MAX);
    }
}
