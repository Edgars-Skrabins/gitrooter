pub fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

pub fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub fn moved(position: usize, by: i32, length: usize) -> usize {
    let step = usize::try_from(by.unsigned_abs()).unwrap_or_default();
    let next = if by < 0 {
        position.saturating_sub(step)
    } else {
        position.saturating_add(step)
    };
    next.min(length.saturating_sub(1))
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
